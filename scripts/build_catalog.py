#!/usr/bin/env python3
"""Package reviewed, already built Nuo plugins into a static Desktop catalog."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import tempfile
import time
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SERVER = "nuo-server-local" if ROOT.name == "nuo-desktop-local" else "nuo-server"
DEFAULT_SERVER = ROOT.parent / SERVER / "target/debug/nuo-server"
MAX_PACKAGE = 64 * 1024 * 1024
# Release input is explicit. Do not publish unrelated packages found in a checkout.
REVIEWED = """
antigravity chatgpt-plan commandcode-goat deepseek-api github-copilot
glm-coding-plan-cn kimi-code opencode-go opendesign-go openrouter-api qianwen-token-plan
filesystem shell web canvas philosophy-corpus developer designer operator philosophist
""".split()


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def target():
    os_name = {"Darwin": "macos"}.get(platform.system(), platform.system().lower())
    machine = {"arm64": "aarch64", "AMD64": "x86_64"}.get(platform.machine(), platform.machine())
    return f"{os_name}-{machine}"


def regular(path, limit):
    require(not path.is_symlink() and path.is_file(), f"Expected a regular file: {path}")
    require(0 < path.stat().st_size <= limit, f"Invalid file size: {path}")
    with path.open("rb") as f:
        data = f.read(limit + 1)
    require(0 < len(data) <= limit, f"Invalid file size: {path}")
    return data


def permissions(spec):
    labels = {"exec": "Execute commands", "fs_read": "Read files", "fs_write": "Write files",
              "network": "Network access", "config": "Tool configuration"}
    items = []
    for name, value in sorted(spec.get("permissions", {}).items()):
        if name == "confined":
            items.append("Workspace confined" if value else "Outside workspace allowed")
        elif name == "allow_domains":
            items += [f"Network: {domain}" for domain in value]
        elif value:
            items.append(labels.get(name, f"{name}: {value}"))
    if hooks := spec.get("wasm", {}).get("hooks"):
        items.append("WASM: " + ", ".join(hooks))
    if tools := spec.get("capabilities", {}).get("tools"):
        items.append("Tools: " + ", ".join(tools))
    if spec.get("runtime") == "stdio":
        items.append("Native program running as the server user")
    return items


def package(root, name, server, out, scratch):
    directory = root / f"nuo-ext-{name}" / "dist" / name
    for path in (directory.parent.parent, directory.parent, directory):
        require(not path.is_symlink() and path.is_dir(), f"Missing reviewed package directory: {path}")
    manifests = [p for p in ("provider.toml", "agent.toml", "tool.toml") if (directory / p).exists()]
    require(len(manifests) == 1, f"Expected one manifest in {directory}")
    manifest = manifests[0]
    spec = tomllib.loads(regular(directory / manifest, 1024 * 1024).decode())
    require(spec["id"] == name, f"Wrong package ID for {name}")
    paths = [manifest]
    if "wasm" in spec:
        require(spec["wasm"]["module"] == "plugin.wasm", f"Unexpected WASM path in {name}")
        paths.append("plugin.wasm")
    if "prompt_file" in spec:
        require(spec["prompt_file"] == "prompt.md", f"Unexpected prompt path in {name}")
        paths.append("prompt.md")
    if manifest == "tool.toml":
        binary = f"bin/nuo-tool-{name}"
        require(spec["command"] == [binary] and not (directory / "bin").is_symlink(),
                f"Unexpected native program in {name}")
        paths.append(binary)
    if "icon" in spec:
        paths.append("icon.png")
    # Check a private copy of the exact bytes being published, never a live source tree.
    snapshot = scratch / name
    files = []
    total = 0
    for path in paths:
        data = regular(directory / path, MAX_PACKAGE - total)
        total += len(data)
        dest = snapshot / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
        if path.startswith("bin/"):
            dest.chmod(0o755)
        sha = hashlib.sha256(data).hexdigest()
        (out / "objects" / sha).write_bytes(data)
        files.append(dict(path=path, sha256=sha, size=len(data)))
    checked = json.loads(subprocess.check_output(
        [server, "plugin", "check", str(snapshot)], cwd=scratch, timeout=30,
        env={"HOME": str(scratch), "NUO_HOME": str(scratch), "NUO_DEV": "0"}))
    require(checked["id"] == name and re.fullmatch("[0-9a-f]{64}", checked["digest"]),
            f"Server rejected {name}")
    auth = spec.get("auth", {})
    kind = manifest.removesuffix(".toml")
    return dict(id=name, name=spec["name"], description=spec.get("description", ""),
                version=spec["version"], kind=kind, target="any" if kind == "agent" else target(),
                provides={kind + "s": [name]}, exports=spec.get("provides", {}).get("tools", []), digest=checked["digest"],
                publisher="Runnuo", endpoint=spec.get("root_url", ""),
                static_key=manifest == "provider.toml" and "oauth" not in auth,
                permissions=permissions(spec), dependencies=checked["dependencies"].get("tools", []),
                files=files)


def release_review(workspace, out):
    """The offline distribution uses the exact reviewed portable Hub entry."""
    entry = json.loads(regular(ROOT / "scripts/release-review.json", 8192))
    file, = entry["files"]
    skill = workspace / "nuo-lib/examples/skills/release-review/SKILL.md"
    data = regular(skill, 1024 * 1024)
    sha = hashlib.sha256(data).hexdigest()
    require(file == {"path": "SKILL.md", "size": len(data), "sha256": sha}
            and entry["id"] == "release-review" and entry["kind"] == "skill",
            "Review changed skill inputs and update scripts/release-review.json")
    (out / "objects" / sha).write_bytes(data)
    return entry


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--extensions", type=Path, default=ROOT.parent,
                        help="Workspace containing the sibling nuo-ext-* repositories")
    parser.add_argument("--out", type=Path, default=ROOT / "target/discover")
    parser.add_argument("--server", type=Path, default=DEFAULT_SERVER)
    parser.add_argument("--version", type=int, default=1, help="Monotonically increasing catalog version")
    parser.add_argument("--sign-key", type=Path, help="External Ed25519 private key for an online release")
    parser.add_argument("--days", type=int, default=14, help="Signed catalog lifetime")
    parser.add_argument("--require-pin", action="store_true", help="Check the built-in offline digest")
    args = parser.parse_args()
    require(args.server.is_file() and os.access(args.server, os.X_OK),
            f"Missing executable verifier at {args.server}. Build the matching nuo-server "
            "or pass --server /path/to/nuo-server.")
    require(0 < args.version < (1 << 64) and 1 <= args.days <= 90, "Invalid version or expiry")
    require((args.version > 1) == bool(args.sign_key),
            "Use version 1 for the offline bundle and version 2 or higher for a signed update")
    out = args.out.absolute()
    require(not out.is_symlink() and not (out / "objects").is_symlink(), "Unsafe output folder")
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as work:
        stage = Path(work) / "publish"
        (stage / "objects").mkdir(parents=True)
        entries = [package(args.extensions.resolve(), name, args.server.resolve(), stage,
                           Path(work) / "check") for name in REVIEWED]
        entries.append(release_review(args.extensions.resolve(), stage))
        expires = int(time.time()) + args.days * 86400 if args.sign_key else 0
        index = dict(schema=3, version=args.version, target=target(), expires=expires, entries=entries)
        data = (json.dumps(index, sort_keys=True, separators=(",", ":")) + "\n").encode()
        require(len(data) <= 512 * 1024, "Catalog exceeds the Desktop limit")
        digest = hashlib.sha256(data).hexdigest()
        if args.require_pin:
            pin = (ROOT / "src/backend/catalog/bundled.sha256").read_text().strip()
            require(not args.sign_key and digest == pin, "Package set differs from the reviewed offline catalog")
        (stage / "catalog.json").write_bytes(data)
        if args.sign_key:
            key = args.sign_key.resolve(strict=True)
            require(not key.is_relative_to(ROOT.parent) and not key.is_relative_to(out.resolve()),
                    "Keep the signing key outside the workspace and publication folder")
            subprocess.run(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", key,
                            "-in", stage / "catalog.json", "-out", stage / "catalog.sig"], check=True)
            require((stage / "catalog.sig").stat().st_size == 64, "Expected an Ed25519 signature")
        (out / "objects").mkdir(parents=True, exist_ok=True)
        for obj in (stage / "objects").iterdir():
            os.replace(obj, out / "objects" / obj.name)
        if args.sign_key:
            os.replace(stage / "catalog.sig", out / "catalog.sig")
        else:
            (out / "catalog.sig").unlink(missing_ok=True)
        os.replace(stage / "catalog.json", out / "catalog.json")
        print(f"{len(entries)} packages for {target()} in {out}\nCatalog SHA-256 {digest}")


if __name__ == "__main__":
    main()
