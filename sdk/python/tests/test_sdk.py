import json
import os
import sys
import threading
import time
import unittest
import urllib.request

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from arena_sdk import Board, make_server  # noqa: E402
from arena_sdk.server import verify_signature  # noqa: E402

ROWS = ["#######", "#.....#", "#.#.#.#", "#.....#", "#.#.#.#", "#.....#", "#######"]


def obs(me=(1, 1), bombs=(), speed=0):
    return {
        "mode": "ffa", "round": 5, "max_rounds": 120, "remaining_rounds": 116,
        "self": {"id": "p1", "position": list(me), "alive": True, "team": None, "bomb_capacity": 1, "active_bombs": 0,
                 "bomb_range": 2, "speed": speed, "shield": 0, "vision": None, "kills": 0, "score": 0},
        "map": {"width": 7, "height": 7, "tiles": ROWS, "walls": [], "bricks": [], "items": [],
                "bombs": [{"id": i, "position": list(p), "owner": "x", "fuse": f, "range": r} for i, (p, f, r) in enumerate(bombs)]},
        "players": [], "visible_events": [], "team_messages": [],
        "zone": {"enabled": False, "safe_min": [1, 1], "safe_max": [5, 5], "next_shrink_round": None},
        "rules": {"rules_version": "1.0", "bomb_fuse": 3, "max_bomb_capacity": 8, "max_bomb_range": 8, "max_speed": 1,
                  "max_shield": 1, "friendly_fire": True, "vision_radius": None, "decision_timeout_ms": 5000},
    }


class TacticsTest(unittest.TestCase):
    def test_danger_and_escape(self):
        b = Board(obs(me=(1, 1), bombs=[((1, 1), 1, 2)]))
        self.assertTrue(b.deadly_at((1, 1), 1))
        self.assertTrue(b.threatened())
        self.assertIsNone(b.escape_plan((1, 1)))  # fuse 1 and range 2: cannot get out in one step
        b = Board(obs(me=(1, 1), bombs=[((1, 1), 3, 2)]))
        plan = b.escape_plan((1, 1))
        self.assertIsNotNone(plan)
        self.assertIn(plan[0], ("RIGHT", "DOWN"))

    def test_chain_reaction(self):
        b = Board(obs(bombs=[((1, 1), 1, 2), ((3, 1), 3, 2)]))
        self.assertEqual(sorted(x["t"] for x in b.bombs), [1, 1])

    def test_bomb_safety(self):
        b = Board(obs(me=(1, 1)))
        self.assertTrue(b.action_is_safe("BOMB"))

    def test_speed_slides(self):
        b = Board(obs(me=(1, 1), speed=1))
        self.assertEqual(b.slide((1, 1), (1, 0)), (3, 1))


class ServerTest(unittest.TestCase):
    def test_roundtrip_and_errors(self):
        calls = []

        def decide(o, req):
            calls.append(req["request_id"])
            if o.get("explode"):
                raise RuntimeError("boom")
            return "bomb"

        srv = make_server(decide, "127.0.0.1", 0, secret="")
        port = srv.server_address[1]
        threading.Thread(target=srv.serve_forever, daemon=True).start()

        def post(payload):
            req = urllib.request.Request(f"http://127.0.0.1:{port}/agent/decide", data=json.dumps(payload).encode(),
                                         headers={"Content-Type": "application/json"})
            return json.loads(urllib.request.urlopen(req, timeout=5).read())

        self.assertEqual(post({"request_id": "a", "observation": {}})["action"], "BOMB")
        self.assertEqual(post({"request_id": "a", "observation": {}})["action"], "BOMB")
        self.assertEqual(calls, ["a"])  # idempotent retry served from cache
        self.assertEqual(post({"request_id": "b", "observation": {"explode": True}})["action"], "STAY")
        srv.shutdown()

    def test_signature(self):
        import hmac, hashlib
        ts, body = str(int(time.time() * 1000)), b"{}"
        sig = "sha256=" + hmac.new(b"k", ts.encode() + b"." + body, hashlib.sha256).hexdigest()
        self.assertTrue(verify_signature("k", ts, body, sig))
        self.assertFalse(verify_signature("other", ts, body, sig))


if __name__ == "__main__":
    unittest.main()
