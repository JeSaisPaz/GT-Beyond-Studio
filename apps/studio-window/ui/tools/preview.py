#!/usr/bin/env python3
"""The window's page in a browser of its own (WebKitGTK, as the window on Linux), for looking and for tests.

  preview.py <gtstudio> serve [port]                      serve the page and answer its commands
  preview.py <gtstudio> run <steps.py> <out folder>       open the page, run the steps, save pictures

`gtstudio mcp` answers the commands, so a test here also shows that an assistant gets the same answers. The steps are
Python: `js(code)` runs JavaScript (await allowed) and gives its value, `shot(name)` saves a picture, `wait(code)` waits
until the code is true, `click(selector)`, `type(selector, text)`, `size(w, h)`. Needs a display: Xvfb is enough.
"""
import json
import os
import subprocess
import sys
import threading
import time
from concurrent.futures import Future
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote

DIST = Path(__file__).resolve().parent.parent / "dist"
TYPES = {".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".json": "application/json", ".svg": "image/svg+xml",
         ".ttf": "font/ttf", ".otf": "font/otf"}


class Studio:
    def __init__(self, program):
        self.child = subprocess.Popen([program, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.lock = threading.Lock()
        self.number = 0
        self.asked = {}
        threading.Thread(target=self.read, daemon=True).start()
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "preview", "version": "0"}})
        with self.lock:
            self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, message):
        self.child.stdin.write(json.dumps(message) + "\n")
        self.child.stdin.flush()

    def read(self):
        for line in self.child.stdout:
            said = json.loads(line)
            if said.get("id") in self.asked:
                self.asked.pop(said["id"]).set_result(said)

    def ask(self, method, params):
        """Several at once, as in the window: one asks how far another is."""
        answer = Future()
        with self.lock:
            self.number += 1
            self.asked[self.number] = answer
            self.send({"jsonrpc": "2.0", "id": self.number, "method": method, "params": params})
        return answer.result()

    def call(self, name, fields):
        result = self.ask("tools/call", {"name": name, "arguments": fields})["result"]
        reply = result["structuredContent"]
        for part in result["content"]:
            if part["type"] == "image":
                reply["value"]["data"] = part["data"]
        return reply


def serve(studio, port):
    class Page(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_):
            pass

        def answer(self, body, kind="application/json", status=200):
            self.send_response(status)
            self.send_header("content-type", kind)
            self.send_header("content-length", str(len(body)))
            self.send_header("cache-control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            fields = json.loads(self.rfile.read(int(self.headers["content-length"])) or b"{}")
            self.answer(json.dumps(studio.call(self.path.removeprefix("/call/"), fields)).encode())

        def do_GET(self):
            path = unquote(self.path.split("?")[0])
            if path.startswith("/file/"):
                info = studio.call("project_info", {})
                return self.answer((Path(info["value"]["folder"]) / path[6:]).read_bytes(), "application/octet-stream")
            file = DIST / (path.lstrip("/") or "index.html")
            if not file.is_file():
                return self.answer(b"not found", "text/plain", 404)
            self.answer(file.read_bytes(), TYPES.get(file.suffix, "application/octet-stream"))

    server = ThreadingHTTPServer(("127.0.0.1", port), Page)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1]


def run(address, steps, out):
    # Under WSL a Wayland window would open on the desktop of Windows.
    os.environ.pop("WAYLAND_DISPLAY", None)
    os.environ["GDK_BACKEND"] = "x11"
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("WebKit2", "4.1")
    from gi.repository import GLib, Gtk, WebKit2

    window = Gtk.Window()
    window.set_default_size(1440, 900)
    view = WebKit2.WebView()
    settings = view.get_settings()
    settings.set_enable_webgl(True)
    settings.set_enable_write_console_messages_to_stdout(True)
    settings.set_hardware_acceleration_policy(WebKit2.HardwareAccelerationPolicy.ALWAYS)
    window.add(view)
    window.show_all()
    view.load_uri(f"http://127.0.0.1:{address}/")
    out.mkdir(parents=True, exist_ok=True)

    def on_main(start):
        """Runs `start(done)` on GTK's thread and waits for `done(value)`."""
        ready, box = threading.Event(), []

        def done(value):
            box.append(value)
            ready.set()
        GLib.idle_add(lambda: start(done) and False)
        assert ready.wait(120), "the page did not answer"
        if isinstance(box[0], Exception):
            raise box[0]
        return box[0]

    def js(code):
        body = f"const value = await (async () => {{ {code if 'return' in code else 'return (' + code + ')'} }})(); return JSON.stringify(value ?? null);"

        def start(done):
            def finished(source, result):
                try:
                    done(json.loads(source.call_async_javascript_function_finish(result).to_string()))
                except Exception as error:  # noqa: BLE001 - shown by the test
                    done(error)
            view.call_async_javascript_function(body, -1, None, None, None, None, finished)
        return on_main(start)

    def wait(code, seconds=30):
        until = time.time() + seconds
        while time.time() < until:
            if js(f"try {{ return !!({code}) }} catch {{ return false }}"):
                return
            time.sleep(0.1)
        raise AssertionError(f"never true: {code}")

    def shot(name):
        js("await new Promise((next) => requestAnimationFrame(() => requestAnimationFrame(next))); return 1")
        time.sleep(0.4)
        subprocess.run(["import", "-window", "root", str(out / f"{name}.png")], check=True)
        print("picture", out / f"{name}.png", flush=True)

    def size(width, height):
        on_main(lambda done: (window.resize(width, height), done(None)))
        time.sleep(0.5)

    def click(selector):
        js(f"const e = document.querySelector({json.dumps(selector)}); if (!e) throw new Error('nothing at ' + {json.dumps(selector)}); e.click(); return 1")

    def type_(selector, text):
        js(f"const e = document.querySelector({json.dumps(selector)}); if (!e) throw new Error('nothing at ' + {json.dumps(selector)});"
           f" e.value = {json.dumps(text)}; e.dispatchEvent(new Event('input')); e.dispatchEvent(new Event('change')); return 1")

    status = []

    def work():
        try:
            wait("document.querySelector('.start, .workbench')")
            exec(compile(steps.read_text(), str(steps), "exec"), {  # noqa: S102 - our own test
                "js": js, "wait": wait, "shot": shot, "click": click, "type": type_, "size": size, "studio": studio, "out": out, "time": time})
            status.append(0)
        except BaseException as error:  # noqa: BLE001
            print("FAILED", type(error).__name__, error, flush=True)
            subprocess.run(["import", "-window", "root", str(out / "failed.png")], check=False)
            status.append(1)
        GLib.idle_add(Gtk.main_quit)
    threading.Thread(target=work, daemon=True).start()
    Gtk.main()
    return status[0]


if __name__ == "__main__":
    studio = Studio(sys.argv[1])
    if sys.argv[2] == "serve":
        print(f"http://127.0.0.1:{serve(studio, int(sys.argv[3]) if len(sys.argv) > 3 else 8377)}/", flush=True)
        studio.child.wait()
    else:
        code = run(serve(studio, 0), Path(sys.argv[3]), Path(sys.argv[4]))
        studio.child.kill()
        sys.exit(code)
