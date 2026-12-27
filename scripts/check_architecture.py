"""Enforce nuo-desktop boundaries using this workspace's own Cargo graph."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ALLOWED = {
    "nuo-desktop": ["nuo-context", "nuo-tool-execution", "nuo-agent", "nuo-authorization", "nuo-host", "nuo-model-wire", "nuo-protocol", "nuo-ui-view", "nuo-workspace"],
}
SIBLINGS = {
    "nuo-context": "nuo-agent",
    "nuo-tool-execution": "nuo-agent",
    "nuo-agent": "nuo-agent",
    "nuo-authorization": "nuo-agent",
    "nuo-host": "nuo-lib",
    "nuo-model-wire": "nuo-lib",
    "nuo-protocol": "nuo-lib",
    "nuo-ui-view": "nuo-lib",
    "nuo-workspace": "nuo-agent",
}


def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, text=True)


packages = json.loads(cargo("metadata", "--locked", "--no-deps", "--format-version", "1"))["packages"]
names = {p["name"] for p in packages}
if names != ALLOWED.keys():
    raise SystemExit(f"unreviewed workspace membership change: {names ^ ALLOWED.keys()}")
for package in packages:
    name = package["name"]
    expected_root = ROOT if name == "nuo-desktop" else ROOT / "crates" / name
    if Path(package["manifest_path"]).parent != expected_root:
        raise SystemExit(f"unexpected package location for {name}: {package['manifest_path']}")
    deps = package["dependencies"]
    optics = [d for d in deps if d["name"].startswith("optics-")]
    if {(d["name"], d["kind"]) for d in optics} != {("optics-app", None), ("optics-build", "build")}:
        raise SystemExit(f"{name} must use optics-app at runtime and optics-build at build time")
    sources = {d["source"] or "" for d in optics}
    if len(sources) != 1 or not sources.pop().startswith("git+https://github.com/ming2k/optics?tag=v"):
        raise SystemExit("optics-app and optics-build must use the same release tag")
    if name in ["nuo-desktop"] and not any(
        d["name"] == "nuo-protocol" and d["kind"] is None and "wire" in d["features"]
        for d in deps
    ):
        raise SystemExit(f"{name} must enable Wire directly")
    for dep in deps:
        target = dep["name"]
        if not target.startswith("nuo-"):
            continue
        if target not in ALLOWED[name]:
            raise SystemExit(f"forbidden dependency: {name} -> {target}")
        expected = f"git+https://github.com/runnuo/{SIBLINGS[target]}.git?tag="
        if not (dep.get("source") or "").startswith(expected):
            raise SystemExit(f"{name} must declare a release tag for {target}")

tree = cargo("tree", "--locked", "-p", "nuo-desktop", "-e", "normal", "--prefix", "none")
resolved = {line.split()[0] for line in tree.splitlines() if line.strip()}
forbidden = resolved.intersection(["nuo-model-routing", "nuo-plugin-host", "nuo-wire-server", "nuo-sessions", "nuo-persistence", "nuo-server"])
if forbidden:
    raise SystemExit(f"forbidden runtime dependencies: {sorted(forbidden)}")
print(f"{len(names)} nuo-desktop workspace packages passed dependency checks")
