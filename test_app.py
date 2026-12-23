import unittest, json, tempfile, threading
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch
import app


class Fake(BaseHTTPRequestHandler):
    installed = False

    def emit(self, *events):
        self.send_response(200)
        self.end_headers()
        for e in events:
            self.wfile.write((json.dumps(e)+"\n").encode())

    def do_GET(self):
        self.emit({"models":[{"name":"test:latest","digest":"abc"}] if self.server.installed else []})

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/api/pull":
            self.server.installed = True
            self.emit({"status":"downloading","completed":10,"total":20},{"status":"success"})
        elif self.path == "/api/generate":
            self.server.prompts.append(data["prompt"])
            if data["prompt"] == "fail":
                self.emit({"response":"partial"})
            else:
                self.emit({"response":"he"},{"response":"llo"},{"done":True,"eval_count":2})
        else:
            self.send_error(404)


class Tests(unittest.TestCase):
    def test_run(self):
        with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(("127.0.0.1",0), Fake) as s:
            s.installed = False
            s.prompts = []
            threading.Thread(target=s.serve_forever,daemon=True).start()
            with patch.object(app,"BASE",f"http://127.0.0.1:{s.server_port}/api/"), patch.object(app,"DATA",Path(tmp)):
                stages = []
                c = dict(mode="ollama",model="test",count=3,limit=12,prompt="Hi")
                r = app.benchmark(c, stages.append)
                self.assertIn("downloading 50%",stages)
                self.assertEqual(s.prompts[1:],["Hi"]*3)
                self.assertEqual(len(r["rows"]),3)
                self.assertEqual(r["rows"][0]["text"],"hello")
                self.assertAlmostEqual(r["throughput"],6000/sum(x["latency_ms"] for x in r["rows"]))
                with self.assertRaisesRegex(ValueError,"Incomplete"):
                    app.benchmark(dict(c,prompt="fail"), stages.append)
                self.assertEqual(len(list(Path(tmp).glob("*.json"))),1)
            s.shutdown()

    def test_invalid(self):
        with self.assertRaises(ValueError):
            app.validate(dict(mode="demo",count=0,limit=10,prompt="Hello"))

    def test_http_demo(self):
        with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(("127.0.0.1",0), app.Handler) as s:
            threading.Thread(target=s.serve_forever,daemon=True).start()
            with patch.object(app,"BASE",f"http://127.0.0.1:{s.server_port}/"), patch.object(app,"DATA",Path(tmp)):
                with app.api("") as page:
                    self.assertIn(b"Run benchmark", page.read())
                c = dict(mode="demo",count=5,limit=64,prompt="Hello")
                events = list(app.stream("run", c))
                result = events[-1]["result"]
                self.assertEqual(result["median_first"],94)
                with app.api("history") as history:
                    self.assertEqual(json.load(history),[result])
            s.shutdown()
