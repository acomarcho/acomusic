#!/usr/bin/env python3
"""Asks an https server on this machine with a list of certificates that the app would hold. Needs openssl.

  scripts/test_certs.py

The list must work like the system's: a server it doesn't know is refused, and so is one the user has blocked.
"""
import http.server, os, ssl, subprocess, tempfile, threading

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BLOOD = os.environ.get("BLOOD", os.path.expanduser("~/.blood/toolchains/v0.0.21/blood"))


def openssl(*args):
    subprocess.run(["openssl", *args], check=True, capture_output=True)


class Hello(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", "5")
        self.end_headers()
        self.wfile.write(b"hello")

    def log_message(self, *_): pass


def authority(at, name):
    openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-days", "2", "-subj", f"/CN={name}",
            "-addext", "keyUsage=critical,keyCertSign", "-keyout", f"{at}/{name}.key", "-out", f"{at}/{name}.pem")
    openssl("x509", "-in", f"{at}/{name}.pem", "-outform", "der", "-out", f"{at}/{name}.der")


with tempfile.TemporaryDirectory(dir=os.path.expanduser("~")) as at:
    authority(at, "known")
    authority(at, "stranger")
    open(f"{at}/ext", "w").write("subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\nbasicConstraints=critical,CA:false\n")
    openssl("req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-subj", "/CN=localhost", "-keyout", f"{at}/site.key", "-out", f"{at}/site.csr")
    openssl("x509", "-req", "-in", f"{at}/site.csr", "-CA", f"{at}/known.pem", "-CAkey", f"{at}/known.key", "-CAcreateserial", "-days", "2",
            "-extfile", f"{at}/ext", "-out", f"{at}/site.pem")
    openssl("x509", "-in", f"{at}/site.pem", "-outform", "der", "-out", f"{at}/site.der")

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Hello)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(f"{at}/site.pem", f"{at}/site.key")
    server.socket = tls.wrap_socket(server.socket, server_side=True)
    server.handle_error = lambda *_: None
    threading.Thread(target=server.serve_forever, daemon=True).start()

    tool = f"{at}/ask"
    subprocess.run([BLOOD, "build", "acomusic.certs.cli.main", "-o", tool], cwd=f"{ROOT}/core", check=True, capture_output=True)
    bad = 0
    for what, files, want in [
        ("a server the list knows", ["known"], "hello"),
        ("a server it doesn't know", ["stranger"], "refused"),
        ("a server whose own certificate is blocked", ["known", "site"], "refused"),
        ("a server whose authority is blocked", ["known", "known"], "refused"),
    ]:
        got = subprocess.run([tool, f"https://localhost:{server.server_port}/", *[f"{at}/{f}.der" for f in files]], capture_output=True, text=True, timeout=30)
        said = (got.stdout + got.stderr).strip()
        bad += said != want
        print(("ok  " if said == want else "BAD ") + f"{what}: {said}")
    server.shutdown()
raise SystemExit(bad > 0)
