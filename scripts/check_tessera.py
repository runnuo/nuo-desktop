"""Run Desktop's native client against a private Tessera Wayland counter on Linux."""

import argparse
import base64
from contextlib import contextmanager, nullcontext
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import tomllib

from tessera_model import counter_model

DESKTOP = Path(__file__).resolve().parents[1]
SERVER = DESKTOP.with_name("nuo-server-local" if DESKTOP.name == "nuo-desktop-local" else "nuo-server")
ORG = DESKTOP.parent.parent if DESKTOP.parent.name in {"workspace", "main"} else DESKTOP.parent
DEFAULT_TESSERA = ORG.parent / "tessera-desktop/workspace/tessera-local"
GOAT = DESKTOP.parent / "nuo-ext-commandcode-goat/dist/commandcode-goat"
ROLE = DESKTOP / "examples/tessera-window"
PEER = "mcp_scopes::mcp_external_window_peer"
TEST = "backend::computer_use::tessera_counter"


def executable(root, *args):
    output = subprocess.check_output(
        ["cargo", *args, "--locked", "--message-format=json-render-diagnostics"], cwd=root,
    )
    binary, = (msg["executable"] for msg in map(json.loads, output.splitlines())
               if msg.get("executable") and msg["target"]["name"] in args)
    return Path(binary)


@contextmanager
def process(command, cwd, env):
    with subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as child:
        try:
            yield child
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=6)
                except subprocess.TimeoutExpired:
                    child.kill()


def wait_record(child, path):
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline and child.poll() is None:
        if path.exists():
            return json.loads(path.read_bytes())
        time.sleep(0.05)
    raise RuntimeError(f"{path.name} missing, process status {child.poll()}")


def configure(home, peer, bridge, model, url):
    config = home / "nuo-server/config"
    state = home / "nuo-server/state"
    provider = "counter" if url else "commandcode-goat"
    key_env = "COUNTER_API_KEY" if url else "COMMANDCODE_API_KEY"
    if url:
        (config / "model_providers.toml").write_text(f"""
version = 1
[providers.counter]
root_url = "{url}"
default_protocol = "openai-chat-completions"
catalog = {{source = "none"}}
[[model_providers.counter.inject]]
id = "{model}"
vision = true
""")
    (state / "connections.toml").write_text(f"""
[[connections]]
name = "trial"
provider = "{provider}"
api_key_env = "{key_env}"
""")
    (config / "client.toml").write_text(f"""
[connection]
default_connection = "trial"
default_model = {json.dumps(model)}
""")
    # Strip the daemon's credentials and any ambient display before exec.
    command = ["/usr/bin/env", "-i", f"XDG_RUNTIME_DIR={peer['runtime_dir']}",
               f"TESSERA_MCP_SOCKET={peer['socket']}", f"TESSERA_MCP_DATA_DIR={peer['data_dir']}",
               f"TESSERA_MCP_MODE=window:{peer['window_id']}", "TESSERA_MCP_INSTANCE_ID=counter",
               "TESSERA_MCP_LABEL=Nuo test", str(bridge), "serve"]
    role = tomllib.loads((ROLE / "agent.toml").read_text())
    tools = [name.removeprefix("mcp__tessera__") for name in role["capabilities"]["tools"]]
    (config / "agent.toml").write_text(f"""
[mcp.tessera]
command = {json.dumps(command)}
read_only = false
enable_resources = false
defer_tools = false
allow_tools = {json.dumps(tools)}
""")


def run(home, server, desktop, tessera, harness, key, model, evidence_dir):
    peer_dir = home / "peer"
    for name in ("peer", "project", "nuo-server/state", "nuo-server/config"):
        (home / name).mkdir(mode=0o700, parents=True)
    env = dict(PATH=os.environ["PATH"], HOME=str(home), NUO_HOME=str(home))
    record = home / "nuo-server/instance/server.json"
    path = subprocess.check_output([server, "--print-discovery-path"], cwd=home, env=env, text=True)
    if Path(path.strip()) != record:
        raise RuntimeError("daemon escaped test instance")
    daemon = [server, "run", "--zero-tcp", "--grace", "1"]

    def plugin(*args):
        subprocess.run([server, "plugin", *args], env=env, cwd=home, check=True,
                       stdout=subprocess.DEVNULL, timeout=20)

    # Stage plugins before the real session so the daemon sees them at boot.
    with process(daemon, home, env) as bootstrap:
        wait_record(bootstrap, record)
        plugin("install", ROLE)
        if key:
            plugin("install", GOAT)
            plugin("approve", "provider", "commandcode-goat")
    record.unlink(missing_ok=True)
    test_env = dict(env, TESSERA_AUTOMATION_BACKEND="headless", TESSERA_MCP_PEER_DIR=str(peer_dir))
    with process([harness, "--ignored", "--exact", PEER], tessera, test_env) as compositor:
        peer = wait_record(compositor, peer_dir / "ready.json")
        try:
            with nullcontext() if key else counter_model(peer["window_id"]) as url:
                configure(home, peer, harness.parents[1] / "tessera-mcp", model, url)
                auth = {"COMMANDCODE_API_KEY": key} if key else {"COUNTER_API_KEY": "test-key"}
                with process(daemon, home, dict(env, **auth)) as child:
                    info = wait_record(child, record)
                    if info["pid"] != child.pid or info["port"] or not info["local_endpoint"]:
                        raise RuntimeError("expected a private native daemon")
                    client_env = dict(env, NUO_TEST_WINDOW=str(peer["window_id"]),
                                      NUO_TEST_MODEL=model, NUO_TEST_SERVER_PID=str(child.pid))
                    if evidence_dir:
                        client_env["NUO_TEST_KEEP_CAPTURES"] = "1"
                    # Filter all test diagnostics before printing them.
                    result = subprocess.run([desktop, "--ignored", "--exact", TEST, "--nocapture"],
                                            env=client_env, cwd=home, timeout=190, text=True,
                                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
                    print(result.stdout.replace(key, "[redacted]") if key else result.stdout)
                    if result.returncode or "1 passed" not in result.stdout:
                        raise RuntimeError("Desktop counter test failed")
        finally:
            (peer_dir / "done").touch()
            status = compositor.wait(timeout=12)
        evidence = json.loads((peer_dir / "result.json").read_bytes())
        print("Wayland events", evidence)
        if status or evidence["save_clicks"] != 1:
            raise RuntimeError("Wayland counter did not confirm exactly one click")

        if evidence_dir:
            from PIL import Image
            evidence_dir.mkdir(parents=True, mode=0o700)
            for name in ("desktop", "review", "release", "comparison", "detail"):
                pixels = (home / f"{name}.rgba").read_bytes()
                Image.frombytes("RGBA", (1120, 740), pixels).save(evidence_dir / f"{name}.png")
            for i, label in enumerate(("before", "after")):
                data = (home / f"capture-{i}.b64").read_bytes()
                (evidence_dir / f"{label}.png").write_bytes(base64.b64decode(data, validate=True))
            report = json.loads((home / "trial.json").read_bytes())
            report.update(model=model, wayland=evidence)
            (evidence_dir / "result.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", metavar="MODEL", help="billable Command Code GOAT vision model")
    parser.add_argument("--evidence", type=Path, help="new directory for Desktop review, comparison, captures and event counts")
    parser.add_argument("--tessera", type=Path, default=DEFAULT_TESSERA,
                        help="Path to the Tessera checkout for the private compositor")
    args = parser.parse_args()
    tessera = args.tessera.resolve()
    if not (tessera / "Cargo.toml").is_file():
        parser.error(f"missing Tessera checkout at {tessera}, pass --tessera PATH")
    secret = os.environ.pop("COMMANDCODE_API_KEY", None)
    if args.live and not secret:
        parser.error("--live requires COMMANDCODE_API_KEY")
    if args.evidence and args.evidence.exists():
        parser.error("--evidence needs a new directory")
    if args.evidence or not args.live:
        import PIL  # Require the image reader before starting any processes.
    if args.live:
        package = tomllib.loads((GOAT / "provider.toml").read_text())
        if (package["id"] != "commandcode-goat"
                or package["root_url"] != "https://api.commandcode.ai/provider/v1"
                or package["permissions"]["allow_domains"] != ["api.commandcode.ai"]):
            parser.error("unexpected Command Code GOAT package")
    subprocess.run(["cargo", "build", "--locked", "--bins"], cwd=tessera, check=True)
    server = executable(SERVER, "build", "--bin", "nuo-server")
    desktop = executable(DESKTOP, "test", "--bin", "nuo-desktop", "--no-run")
    harness = executable(tessera, "test", "-p", "tessera-tests", "--test", "e2e", "--no-run")
    with tempfile.TemporaryDirectory(prefix="nuo-counter-") as tmp:
        run(Path(tmp).resolve(), server, desktop, tessera, harness,
            secret if args.live else None, args.live or "counter-1", args.evidence)
