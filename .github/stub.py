#!/usr/bin/env python3
"""A stand-in for the Claude API: every question gets one fixed reply."""
import http.server, json, sys
TEXT = "Hello from the stand-in. This reply has a few plain words to read aloud."
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def send(self, body, kind="application/json"):
        self.send_response(200); self.send_header("content-type", kind); self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_HEAD(self): self.send(b"")
    def do_GET(self): self.send(b"{}")
    def do_POST(self):
        n = int(self.headers.get("content-length", 0)); raw = self.rfile.read(n)
        if "messages" not in self.path: return self.send(b"{}")
        if "count_tokens" in self.path: return self.send(b'{"input_tokens":1}')
        q = json.loads(raw); msg = {"id": "msg_1", "type": "message", "role": "assistant", "model": q.get("model", "m"), "content": [], "stop_reason": None, "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1}}
        if not q.get("stream"):
            msg["content"] = [{"type": "text", "text": TEXT}]; msg["stop_reason"] = "end_turn"; return self.send(json.dumps(msg).encode())
        ev = [("message_start", {"message": msg}), ("content_block_start", {"index": 0, "content_block": {"type": "text", "text": ""}}), ("content_block_delta", {"index": 0, "delta": {"type": "text_delta", "text": TEXT}}), ("content_block_stop", {"index": 0}), ("message_delta", {"delta": {"stop_reason": "end_turn", "stop_sequence": None}, "usage": {"output_tokens": 12}}), ("message_stop", {})]
        self.send("".join(f"event: {k}\ndata: {json.dumps({'type': k, **v})}\n\n" for k, v in ev).encode(), "text/event-stream")
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
