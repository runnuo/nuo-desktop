"""Loopback Chat Completions peer for Tessera's disposable Wayland counter."""

import base64
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
import json
from threading import Thread
import time


PREFIX = "mcp__tessera__interaction_domain_"
STEPS = ("ensure", "preview_transfer", "transfer_window", "capture", "act", "capture", "reset")


def _button(messages, capture):
    """Find the green +1 button in the image actually delivered to the model."""
    from PIL import Image, ImageChops

    (url,) = (
        part["image_url"]["url"]
        for message in messages
        if message["role"] == "user" and isinstance(message["content"], list)
        for part in message["content"]
        if part["type"] == "image_url"
    )
    if not url.startswith("data:image/png;base64,"):
        raise ValueError
    png = base64.b64decode(url.split(",", 1)[1], validate=True)
    with Image.open(BytesIO(png), formats=["PNG"]) as image:
        width, height = capture["width"], capture["height"]
        print(f"Model image {image.width}x{image.height}, capture {width}x{height}")
        if max(image.size) > 2048 or abs(image.width * height - image.height * width) > width:
            raise ValueError
        red, green, blue = image.convert("RGB").split()
        mask = green.point(lambda v: 255 if v > 170 else 0)
        mask = ImageChops.darker(mask, red.point(lambda v: 255 if v < 80 else 0))
        mask = ImageChops.darker(mask, blue.point(lambda v: 255 if v < 90 else 0))
        if mask.histogram()[255] < 100:
            raise ValueError
        left, top, right, bottom = mask.getbbox()
        # Vision adapters may downsample the PNG before delivery.
        return ((left + right) * width // (2 * image.width),
                (top + bottom) * height // (2 * image.height))


def _reply(request, window_id):
    messages = request["messages"]
    results = [(i, m) for i, m in enumerate(messages) if m["role"] == "tool"]
    step = len(results)
    if step > len(STEPS) or any(
        m["tool_call_id"] != f"counter-{i}" for i, (_, m) in enumerate(results)
    ):
        raise ValueError
    args = {}
    if step:
        index, message = results[-1]
        # Tessera emits one line of JSON inside Nuo's untrusted MCP envelope.
        lines = message["content"].splitlines()
        value = json.loads(next(line for line in lines if line.startswith("{")))
        previous = STEPS[step - 1]
        if previous == "ensure":
            if value["interaction_domain_id"] <= 0:
                raise ValueError
            args = {"window_id": window_id}
        elif previous == "preview_transfer":
            args = value["transfer"]
            if (
                args["window_id"] != window_id or args["expected_members"] != [window_id]
                or args["target"] != "agent" or not args["retain_source_as_observer"]
            ):
                raise ValueError
        elif previous == "transfer_window":
            if value["status"] != "committed":
                raise ValueError
        elif previous == "capture":
            x, y = _button(messages[index + 1:], value)
            if STEPS[step] == "act":
                args = {
                    "observation_token": value["observation_token"],
                    "target_window_id": window_id,
                    "coordinate_space": "capture_pixel",
                    "actions": [{"type": "click", "button": "left", "x": x, "y": y}],
                }
        elif previous == "act":
            if value["disposition"] != "dispatched" or value["receipt"]["actions_applied"] != 1:
                raise ValueError
            # Dispatch precedes the Wayland client repaint. The fixture checks
            # the actual counter and button events separately after release.
            time.sleep(0.15)
        elif previous == "reset":
            if value["status"] != "revoked":
                raise ValueError
            return {"role": "assistant", "content": "Counter clicked once and control released."}

    name = PREFIX + STEPS[step]
    if not any(tool["function"]["name"] == name for tool in request["tools"]):
        raise ValueError
    call = {
        "index": 0, "type": "function", "id": f"counter-{step}",
        "function": {"name": name, "arguments": json.dumps(args)},
    }
    return {"role": "assistant", "tool_calls": [call]}


class _Counter(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            return self.send_error(404)
        if self.headers.get("Authorization") != "Bearer test-key":
            return self.send_error(401)
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 4 * 1024 * 1024:
                return self.send_error(413)
            request = json.loads(self.rfile.read(size))
            if request.get("stream"):
                delta = _reply(request, self.server.window_id)
        except (ValueError, KeyError, TypeError, AttributeError, StopIteration, OSError, RecursionError):
            return self.send_error(422, "Unexpected counter model input")
        self.send_response(200)
        if not request.get("stream"):
            # Title generation must not advance the tool sequence.
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            title = {"role": "assistant", "content": "Tessera counter"}
            frame = {
                "id": "title", "object": "chat.completion",
                "choices": [{"index": 0, "message": title, "finish_reason": "stop"}],
            }
            self.wfile.write(json.dumps(frame).encode())
            return
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        reason = "tool_calls" if "tool_calls" in delta else "stop"
        for content, finish in ((delta, None), ({}, reason)):
            frame = {
                "id": "counter", "object": "chat.completion.chunk",
                "choices": [{"index": 0, "delta": content, "finish_reason": finish}],
            }
            self.wfile.write(f"data: {json.dumps(frame)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


@contextmanager
def counter_model(window_id):
    """Serve only the synthetic test-key connection on an ephemeral port."""
    from importlib.util import find_spec

    if find_spec("PIL") is None:
        raise RuntimeError("The offline counter model requires Python Pillow")
    with ThreadingHTTPServer(("127.0.0.1", 0), _Counter) as server:
        server.window_id = window_id
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/v1"
        finally:
            server.shutdown()
            thread.join()
