#!/usr/bin/env python3
"""Serves acomusic to a browser: the page, the Blood core behind `POST /call`, and songs under `/song/ID`.

  web/serve.py PAGE CORE DATA [PORT]    folder of the page, libacomusic_core.so, folder for the library

One library for everyone who has the link. The link holds a key, new on every start unless ACOMUSIC_KEY is set.
Listens on this machine only, so put a tunnel in front.
"""
import ctypes, gzip, hmac, json, mimetypes, os, re, secrets, sys, threading
from http.cookies import SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

PAGE, CORE, DATA = (os.path.realpath(p) for p in sys.argv[1:4])
PORT = int(sys.argv[4]) if len(sys.argv) > 4 else 18790
KEY = os.environ.get("ACOMUSIC_KEY") or secrets.token_urlsafe(18)
REPLY_MAX, ASK_MAX = 8 << 20, 5 << 20
# These wait for YouTube. The rest changes the library, one at a time.
ONLINE = {"search", "more", "fetch", "save", "lyrics"}

core = ctypes.CDLL(CORE)
core.acomusic_call.restype = ctypes.c_int64
core.acomusic_call.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t]
library = threading.Lock()
# YouTube turns away an address that asks too much at once.
youtube = threading.Semaphore(6)

def call(request):
    """One request to the core and its reply, both JSON as bytes."""
    try: op = json.loads(request)["op"]
    except (ValueError, KeyError, TypeError): return b'{"err":"bad request"}'
    out, folder = ctypes.create_string_buffer(REPLY_MAX), DATA.encode()
    with youtube if op in ONLINE else library:
        n = core.acomusic_call(folder, len(folder), request, len(request), out, REPLY_MAX)
    return out.raw[:n] if n > 0 else b'{"err":"something broke"}'

def files():
    """Everything the page is made of, read once and squeezed."""
    found = {}
    for folder, _, names in os.walk(PAGE):
        for name in names:
            path = os.path.join(folder, name)
            body = open(path, "rb").read()
            kind = "application/wasm" if name.endswith(".wasm") else mimetypes.guess_type(name)[0] or "application/octet-stream"
            found["/" + os.path.relpath(path, PAGE)] = (kind, body, gzip.compress(body, 9))
    found["/"] = found["/index.html"]
    return found

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    timeout = 60

    def log_message(self, form, *args):
        # The key is in the first request.
        sys.stderr.write(re.sub(r"key=[^ &]*", "key=...", form % args) + "\n")

    def reply(self, status, body=b"", kind="text/plain; charset=utf-8", **headers):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("X-Robots-Tag", "noindex")
        self.send_header("Referrer-Policy", "no-referrer")
        for name, value in headers.items(): self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body)

    def known(self):
        try: cookie = SimpleCookie(self.headers.get("Cookie", "")).get("acomusic")
        except Exception: return False
        return bool(cookie) and hmac.compare_digest(cookie.value.encode(), KEY.encode())

    def do_GET(self):
        at = urlsplit(self.path)
        key = parse_qs(at.query).get("key", [""])[0]
        if at.path == "/" and key:
            if not hmac.compare_digest(key.encode(), KEY.encode()): return self.reply(403, b"wrong key")
            return self.reply(303, Location="/", Set_Cookie=f"acomusic={KEY}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=604800")
        if not self.known(): return self.reply(403, b"open the link with the key")
        if at.path.startswith("/song/"): return self.song(at.path[6:])
        if at.path not in self.server.files: return self.reply(404)
        kind, body, small = self.server.files[at.path]
        # The build puts a hash into every link but the page itself.
        keep = "public, max-age=604800" if at.query else "no-cache"
        if "gzip" in self.headers.get("Accept-Encoding", ""): return self.reply(200, small, kind, Content_Encoding="gzip", Cache_Control=keep)
        self.reply(200, body, kind, Cache_Control=keep)

    def do_POST(self):
        size = int(self.headers.get("Content-Length") or 0)
        if not self.known() or self.path != "/call" or size > ASK_MAX:
            self.close_connection = True
            return self.reply(403)
        self.reply(200, call(self.rfile.read(size)), "application/json")

    def song(self, id):
        """The part asked for, or as much of it as is here. The browser asks for the rest when it needs it."""
        asked = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", "bytes=0-"))
        if not asked: return self.reply(416)
        start = int(asked[1])
        while True:
            got = json.loads(call(json.dumps({"op": "fetch", "id": id}).encode())).get("ok")
            if not got: return self.reply(502)
            if start >= got["bytes"]: return self.reply(416, Content_Range=f"bytes */{got['bytes']}")
            if got["have"] <= start: continue
            end = min(got["have"], int(asked[2]) + 1 if asked[2] else got["bytes"])
            try:
                with open(got["file"], "rb") as f:
                    f.seek(start)
                    body = f.read(end - start)
                break
            except FileNotFoundError: pass  # It just got its final name.
        self.reply(206, body, "audio/mp4", Accept_Ranges="bytes", Content_Range=f"bytes {start}-{start + len(body) - 1}/{got['bytes']}",
                   Cache_Control="private, max-age=3600")

class Server(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, *who):
        # A browser hangs up when it has enough of a song.
        if not isinstance(sys.exc_info()[1], ConnectionError): super().handle_error(*who)

if __name__ == "__main__":
    os.makedirs(DATA, exist_ok=True)
    server = Server(("127.0.0.1", PORT), Handler)
    server.files = files()
    print(f"http://127.0.0.1:{PORT}/?key={KEY}", flush=True)
    server.serve_forever()
