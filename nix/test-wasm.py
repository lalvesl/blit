"""loads web/dist in headless chromium over the devtools protocol and checks the canvas

usage: test-wasm.py <dist dir> <artefact dir> <check-colors> <chromium>
"""

import base64
import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from websockets.sync.client import connect

dist, out, check_colors, chromium = sys.argv[1:5]
out = Path(out)
TIMEOUT = 90


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
        else:
            super().do_GET()


class Page:
    def __init__(self, url):
        self.ws = connect(url, max_size=None, open_timeout=30)
        self.next_id = 0
        self.problems = []

    def call(self, method, **params):
        self.next_id += 1
        want = self.next_id
        self.ws.send(json.dumps({"id": want, "method": method, "params": params}))
        while True:
            message = json.loads(self.ws.recv(timeout=TIMEOUT))
            if message.get("id") == want:
                if "error" in message:
                    raise RuntimeError(f"{method}: {message['error']}")
                return message["result"]
            self.note(message)

    def note(self, message):
        method = message.get("method")
        params = message.get("params", {})
        if method == "Runtime.exceptionThrown":
            self.problems.append(params["exceptionDetails"].get("exception", {}).get("description", "exception"))
        elif method == "Runtime.consoleAPICalled" and params["type"] in ("error", "assert"):
            self.problems.append(" ".join(str(a.get("value", a.get("description", ""))) for a in params["args"]))
        elif method == "Log.entryAdded" and params["entry"]["level"] == "error":
            self.problems.append(params["entry"]["text"])

    def screenshot(self, path):
        data = self.call("Page.captureScreenshot", format="png")["data"]
        path.write_bytes(base64.b64decode(data))
        return hashlib.sha256(path.read_bytes()).hexdigest()

    def click(self, x, y):
        for kind in ("mouseMoved", "mousePressed", "mouseReleased"):
            self.call("Input.dispatchMouseEvent", type=kind, x=x, y=y, button="left", buttons=1 if kind == "mousePressed" else 0, clickCount=1)
        time.sleep(0.5)


def colors(path):
    result = subprocess.run([check_colors, str(path)], capture_output=True, text=True)
    print(result.stdout.strip() or result.stderr.strip())
    return result.returncode == 0


def main():
    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=dist))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/"
    print(f"serving {dist} at {url}")

    profile = tempfile.mkdtemp(prefix="chromium-")
    browser = subprocess.Popen(
        [
            chromium, "--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage",
            "--no-first-run", "--window-size=1120,800", f"--user-data-dir={profile}",
            "--remote-debugging-port=0", "about:blank",
        ],
        stdout=subprocess.DEVNULL, stderr=(out / "chromium.log").open("w"),
    )
    try:
        port_file = Path(profile) / "DevToolsActivePort"
        deadline = time.time() + 30
        while not port_file.exists():
            if browser.poll() is not None or time.time() > deadline:
                raise SystemExit("error: chromium did not start, see chromium.log")
            time.sleep(0.1)
        port = port_file.read_text().split()[0]
        request = urllib.request.Request(f"http://127.0.0.1:{port}/json/new?about:blank", method="PUT")
        page = Page(json.load(urllib.request.urlopen(request))["webSocketDebuggerUrl"])
        for domain in ("Page", "Runtime", "Log"):
            page.call(f"{domain}.enable")
        page.call("Emulation.setDeviceMetricsOverride", width=1120, height=800, deviceScaleFactor=1, mobile=False)
        page.call("Page.navigate", url=url)

        # the first frame: the canvas gets pixels shortly after the module starts
        shot = out / "first-frame.png"
        deadline = time.time() + TIMEOUT
        while True:
            time.sleep(0.5)
            first = page.screenshot(shot)
            if colors(shot):
                break
            if time.time() > deadline:
                print("\n".join(page.problems), file=sys.stderr)
                raise SystemExit("error: the canvas stayed blank, no first frame")
        print(f"first frame ok, screenshot {shot}")

        # one input: press the button, the counter text and the button colour change
        previous = first
        for y in (110, 100, 120, 130):
            page.click(60, y)
            changed = page.screenshot(out / "after-click.png")
            if changed != previous:
                break
        else:
            print("\n".join(page.problems), file=sys.stderr)
            raise SystemExit("error: clicking the button did not change the canvas")
        if not colors(out / "after-click.png"):
            raise SystemExit("error: the canvas went blank after the click")
        print(f"click changed the canvas, screenshot {out / 'after-click.png'}")
        if page.problems:
            print("page errors:\n" + "\n".join(page.problems), file=sys.stderr)
            raise SystemExit("error: the page logged errors")
    finally:
        browser.terminate()
        try:
            browser.wait(10)
        except subprocess.TimeoutExpired:
            browser.kill()
        server.shutdown()
        shutil.rmtree(profile, ignore_errors=True)


main()
