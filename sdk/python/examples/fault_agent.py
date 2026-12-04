"""Fault-injection agent for fairness tests.

  python examples/fault_agent.py --mode slow      # sleeps past the deadline
  python examples/fault_agent.py --mode bad_json  # returns malformed JSON
  python examples/fault_agent.py --mode invalid   # returns an unknown action
  python examples/fault_agent.py --mode error     # HTTP 500
  python examples/fault_agent.py --mode flaky     # mixes all of the above with valid moves
  python examples/fault_agent.py --mode fast      # answers immediately (STAY)
"""
import argparse
import random
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--mode", default="flaky", choices=["slow", "bad_json", "invalid", "error", "flaky", "fast"])
    ap.add_argument("--port", type=int, default=9009)
    ap.add_argument("--delay", type=float, default=8.0)
    args = ap.parse_args()

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            self.rfile.read(int(self.headers.get("Content-Length") or 0))
            mode = args.mode
            if mode == "flaky":
                mode = random.choice(["slow", "bad_json", "invalid", "error", "ok", "ok", "ok"])
            code, body = 200, b'{"action": "STAY", "reasoning": "fault agent ok"}'
            if mode == "slow":
                time.sleep(args.delay)
            elif mode == "bad_json":
                body = b'{"action": "UP",'
            elif mode == "invalid":
                body = b'{"action": "TELEPORT"}'
            elif mode == "error":
                code, body = 500, b'{"error": "boom"}'
            elif mode == "ok":
                body = ('{"action": "%s"}' % random.choice(["UP", "DOWN", "LEFT", "RIGHT", "STAY"])).encode()
            try:
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            except BrokenPipeError:
                pass

    print(f"fault agent ({args.mode}) on :{args.port}")
    ThreadingHTTPServer(("0.0.0.0", args.port), H).serve_forever()


if __name__ == "__main__":
    main()
