"""Run the live Desktop test against the private Wire fixture."""
from pathlib import Path
import subprocess

test = "backend::wire::tests::desktop_live_ipc_then_authenticated_websocket"
result = subprocess.run(
    ["cargo", "test", "--locked", test, "--", "--ignored", "--exact"],
    cwd=Path(__file__).resolve().parents[1], check=True, stdout=subprocess.PIPE,
    text=True, timeout=300,
)
print(result.stdout, end="")
if f"test {test} ... ok" not in result.stdout:
    raise RuntimeError("Desktop live test did not execute")
