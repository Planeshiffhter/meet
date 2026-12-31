"""Exercise the real Linux webview, Tauri commands and SQLite in a temporary profile."""
import functools
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import queue
import sqlite3
import ssl
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "frontend/out"
SCRIPT = Path(__file__).with_name("desktop.js").read_bytes()
RESULT = queue.Queue()
SENT = []


def seed(db):
    with sqlite3.connect(db) as connection:
        connection.executescript("""
        INSERT INTO meetings (id,title,created_at,updated_at) VALUES
          ('m-1','Planning','2026-01-01T12:00:00Z','2026-01-01T12:00:00Z'), ('m-2','Review','2026-01-02T12:00:00Z','2026-01-02T12:00:00Z');
        INSERT INTO transcript_chunks(meeting_id,transcript_text,model,model_name,created_at)
          VALUES ('m-1','Synthetic','test','test','2026-01-01T12:00:00Z');
        INSERT INTO transcripts (id,meeting_id,transcript,timestamp,audio_start_time)
          VALUES ('test-1','m-1','Welcome','2026-01-01T12:00:00Z',0.0);
        INSERT INTO summary_processes (meeting_id,status,created_at,updated_at,result)
          VALUES ('m-1','completed','2026-01-02T12:00:00Z','2026-01-02T12:00:00Z','{"markdown":"Tuesday launch"}');
        """)
        connection.executemany("INSERT INTO transcripts(id,meeting_id,transcript,timestamp,audio_start_time) "
                               "VALUES (?,'m-2',?,'2026-01-02T12:00:00Z',?)",
                               [(str(i), "Other text", i) for i in range(120)] +
                               [("late", "Launch red kite", 3599)])


class Web(SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path != "/":
            return super().do_GET()
        html = (OUT / "index.html").read_bytes().replace(
            b"</body>", b"<script>" + SCRIPT + b"</script></body>")
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(html)

    def do_POST(self):
        if self.path == "/seed":
            seed(self.server.db)
        elif self.path == "/result":
            RESULT.put(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        else:
            return self.send_error(404)
        self.send_response(204)
        self.end_headers()


class Receiver(Web):
    def do_GET(self):
        self.send_error(405)

    def do_POST(self):
        SENT.append((self.path, json.loads(self.rfile.read(int(self.headers["Content-Length"])))))
        self.send_response({"/redirect": 307, "/reject": 500}.get(self.path, 204))
        if self.path == "/redirect":
            self.send_header("Location", "https://127.0.0.1:19445/unexpected")
        self.end_headers()


def exercise(dest):
    target = Path(os.getenv("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    data = dest / "data/io.github.planeshiffhter.meet"
    data.mkdir(parents=True)
    db = data / "meeting_minutes.sqlite"
    db.touch()
    (data / "onboarding-status.json").write_text(json.dumps({"status": {
        "version": "1.0", "completed": True, "current_step": 3,
        "model_status": {"parakeet": "not_downloaded", "summary": "downloaded"},
        "last_updated": "2026-01-01T00:00:00Z"}}))
    cert, key = dest / "cert.pem", dest / "key.pem"
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                    "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
                    "-keyout", key, "-out", cert], check=True, stderr=subprocess.DEVNULL)
    trust = dest / "trust.pem"
    trust.write_bytes(Path("/etc/ssl/certs/ca-certificates.crt").read_bytes() + cert.read_bytes())
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    env = dict(os.environ, HOME=str(dest), XDG_CONFIG_HOME=str(dest / "config"),
               XDG_CACHE_HOME=str(dest / "cache"), XDG_DATA_HOME=str(dest / "data"),
               SSL_CERT_FILE=str(trust), GSETTINGS_BACKEND="memory", NO_AT_BRIDGE="1",
               WEBKIT_DISABLE_DMABUF_RENDERER="1", LIBGL_ALWAYS_SOFTWARE="1")
    if os.geteuid() == 0:
        env["WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"] = "1"
    with ThreadingHTTPServer(("127.0.0.1", 3118), functools.partial(Web, directory=OUT)) as web, \
         ThreadingHTTPServer(("127.0.0.1", 19445), Receiver) as hook:
        web.db = db
        hook.socket = context.wrap_socket(hook.socket, server_side=True)
        for server in (web, hook):
            threading.Thread(target=server.serve_forever, daemon=True).start()
        with (dest / "app.log").open("w") as logs:
            app = subprocess.Popen([target / "debug/meetily"], cwd=dest, env=env,
                                   stdout=logs, stderr=logs)
            try:
                cutoff = time.monotonic() + 100
                while RESULT.empty():
                    if app.poll() is not None or time.monotonic() > cutoff:
                        raise RuntimeError(f"Desktop did not complete, exit {app.poll()}")
                    time.sleep(0.1)
                result = RESULT.get()
                if result != "pass":
                    raise RuntimeError(result)
                payload = {"meetingTitle": "Edited title", "summaryMarkdown": "## Reviewed"}
                if SENT != [(path, payload) for path in ("/test", "/reject", "/redirect")]:
                    raise RuntimeError("Unexpected webhook data, delivery count or redirect")
                print("Tauri passed: templates, retrieval, exact link, summary, HTTPS and rejection paths")
            finally:
                app.terminate()
                try:
                    app.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    app.kill()
                    app.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp))
