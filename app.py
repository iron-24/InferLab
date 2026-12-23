"""Single-user, local inference benchmark."""
import json, math, platform, re, statistics, threading, time, uuid, webbrowser
from datetime import datetime, timezone
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.request import Request, build_opener, ProxyHandler
from urllib.error import HTTPError, URLError

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "runs"
BASE = "http://127.0.0.1:11434/api/"
LOCK = threading.Lock()
clock = time.perf_counter


def api(path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    req = Request(BASE + path, data, {"Content-Type": "application/json"})
    try:
        return build_opener(ProxyHandler({})).open(req, timeout=180)
    except HTTPError as e:
        raise ValueError(e.read(1000).decode(errors="replace")) from e
    except URLError as e:
        raise ValueError("Cannot reach Ollama. Open the Ollama app or run ollama serve, then retry.") from e


def stream(path, body):
    with api(path, body) as response:
        for line in response:
            if line.strip():
                event = json.loads(line)
                if event.get("error"):
                    raise ValueError(event["error"])
                yield event


def models():
    with api("tags") as response:
        return {m["name"]: m for m in json.load(response)["models"]}


def prepare(name, send):
    installed = models()
    if name not in installed:
        last = None
        for e in stream("pull", {"model": name, "stream": True}):
            status = e["status"]
            if e.get("total"):
                status += " %d%%" % (100 * e.get("completed", 0) / e["total"])
            if status != last:
                send(status)
                last = status
        installed = models()
    if name not in installed:
        raise ValueError("Model missing after pull. Choose the exact installed tag.")
    if installed[name].get("remote_host"):
        raise ValueError("Select a local model.")
    return installed[name]


def generate(c, prompt):
    start = clock()
    first = None
    parts = []
    for event in stream("generate", dict(model=c["model"], prompt=prompt, stream=True,
            options=dict(num_predict=c["limit"], temperature=0, seed=42))):
        if event.get("response"):
            first = first or clock()
            parts.append(event["response"])
        if event.get("done"):
            end = clock()
            count = event.get("eval_count", 0)
            if not first or count < 1:
                raise ValueError("No visible output or token count. Try a larger token limit or a non-thinking model.")
            return dict(first_ms=(first-start)*1000, latency_ms=(end-start)*1000,
                        tokens=count, text="".join(parts), reason=event.get("done_reason"),
                        input_tokens=event.get("prompt_eval_count"))
    raise ValueError("Incomplete response from Ollama.")


def validate(c):
    if not isinstance(c, dict) or c.get("mode") not in ("demo", "ollama"):
        raise ValueError("Choose a runtime.")
    if c["mode"] == "demo":
        c["model"] = "Simulator"
    else:
        name = c.get("model","")
        if not re.fullmatch(r"[a-zA-Z0-9][\w.-]{0,90}(:[\w.-]{1,60})?", name) or "cloud" in name.lower():
            raise ValueError("Enter a local Ollama library tag such as qwen2.5:0.5b.")
        if ":" not in name:
            c["model"] += ":latest"
    for key, low, high in [("count",1,50),("limit",8,512)]:
        if type(c.get(key)) is not int or not low <= c[key] <= high:
            raise ValueError("Invalid " + key)
    if not isinstance(c.get("prompt"),str) or not 1 <= len(c["prompt"].strip()) <= 4000:
        raise ValueError("Provide a prompt up to 4,000 characters.")


def benchmark(c, send):
    validate(c)
    demo = c["mode"] == "demo"
    info = {} if demo else prepare(c["model"], send)
    send("Warming up")
    if demo:
        time.sleep(.3)
    else:
        generate(c, "Write a short greeting.")
    rows = []
    for i in range(c["count"]):
        send("Request %d of %d" % (i+1, c["count"]))
        if demo:
            time.sleep(.16)
            first = [94,86,109,91,98][i%5]
            n = min(c["limit"], 40+i%8)
            row = dict(first_ms=first, latency_ms=first+n*(18+i%4), tokens=n,
                       text="Simulated output. No model was called.")
        else:
            row = generate(c, c["prompt"])
        rows.append(row)
    latencies = sorted(x["latency_ms"] for x in rows)
    result = dict(id=uuid.uuid4().hex, date=datetime.now(timezone.utc).isoformat(),
                  config=c, digest=info.get("digest"), host=platform.platform(),
                  rows=rows, median_first=statistics.median(x["first_ms"] for x in rows),
                  median_latency=statistics.median(latencies),
                  p95_latency=latencies[math.ceil(.95*len(rows))-1],
                  throughput=sum(x["tokens"] for x in rows)*1000/sum(latencies))
    DATA.mkdir(exist_ok=True)
    path = DATA / (result["id"]+".json")
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(result, indent=2))
    tmp.replace(path)
    return result


class Handler(BaseHTTPRequestHandler):
    def reply(self, mime):
        self.send_response(200)
        self.send_header("Content-Type", mime+"; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()

    def write(self, obj):
        self.wfile.write((json.dumps(obj)+"\n").encode())

    def allowed(self):
        host = "127.0.0.1:%d" % self.server.server_port
        return self.headers.get("Host") == host and self.headers.get("Origin", "http://"+host) == "http://"+host

    def do_GET(self):
        if not self.allowed():
            return self.send_error(403)
        if self.path == "/":
            self.reply("text/html")
            self.wfile.write((ROOT/"index.html").read_bytes())
        elif self.path == "/history":
            self.reply("application/json")
            paths = sorted(DATA.glob("*.json"), key=lambda p:p.stat().st_mtime, reverse=True)
            self.write([json.loads(p.read_text()) for p in paths[:30]])
        elif self.path == "/models":
            self.reply("application/json")
            try:
                self.write(list(models()))
            except Exception as e:
                self.write({"error":str(e)})
        else:
            self.send_error(404)

    def do_POST(self):
        if not self.allowed() or self.path != "/run" or self.headers.get("Content-Type") != "application/json":
            return self.send_error(403)
        self.reply("application/x-ndjson")
        if not LOCK.acquire(False):
            return self.write({"error":"Another benchmark is running."})
        try:
            size = int(self.headers.get("Content-Length",0))
            if not 0 < size <= 32768:
                raise ValueError("Invalid request size.")
            config = json.loads(self.rfile.read(size))
            result = benchmark(config, lambda s:self.write({"stage":s}))
            self.write({"result":result})
        except Exception as e:
            self.write({"error":str(e)})
        finally:
            LOCK.release()


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 8765), Handler) as server:
        url = "http://127.0.0.1:8765"
        print("InferLab •", url, "• Ctrl+C to stop")
        webbrowser.open(url)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
