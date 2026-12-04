"""Random Agent: random legal action. Run: python examples/random_agent.py --port 9001"""
import argparse
import random
import sys, os
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from arena_sdk import Board, DIRS, run


def decide(obs, request):
    b = Board(obs)
    legal = ["STAY"] + [a for a, (dx, dy) in DIRS.items() if b.passable((b.me[0] + dx, b.me[1] + dy))]
    if b.can_bomb():
        legal.append("BOMB")
    return {"action": random.choice(legal), "reasoning": "random legal action", "metadata": {"strategy": "random"}}


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=9001)
    run(decide, port=ap.parse_args().port)
