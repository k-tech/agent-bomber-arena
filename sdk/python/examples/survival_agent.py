"""Survival Agent: escapes danger first, keeps distance from enemies, opens bricks safely."""
import argparse
import random
import sys, os
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from arena_sdk import Board, manhattan, run


def reply(action, why, strategy):
    return {"action": action, "reasoning": why, "metadata": {"strategy": strategy}}


def decide(obs, request):
    b = Board(obs)
    # 1. Danger: follow the shortest survivable plan.
    if b.threatened() or b.deadly_at(b.me, 1):
        plan = b.escape_plan(b.me)
        if plan:
            return reply(plan[0], f"escaping, safe in {plan[1]} step(s)", "escape")
        return reply("STAY", "no escape found", "doomed")
    safe = [a for a in ("STAY", "UP", "DOWN", "LEFT", "RIGHT") if b.action_is_safe(a)]
    # 2. Keep distance from enemies.
    enemies = b.enemies()
    if enemies and min(manhattan(e, b.me) for e in enemies) <= 2 and safe:
        def dist_after(a):
            from arena_sdk import DIRS
            n = b.slide(b.me, DIRS[a]) if a in DIRS else b.me
            return min(manhattan(e, n) for e in enemies)
        return reply(max(safe, key=dist_after), "keeping distance", "evade")
    # 3. Items nearby.
    items = {tuple(i["position"]) for i in obs["map"]["items"]}
    dist = b.distances()
    near = sorted((d, p, a) for p, (d, a) in dist.items() if p in items and d > 0)
    if near and near[0][0] <= 6 and b.action_is_safe(near[0][2]):
        return reply(near[0][2], f"collecting item at {near[0][1]}", "collect")
    # 4. Bomb an adjacent brick if we can escape.
    adjacent_brick = any(b.tile((b.me[0] + dx, b.me[1] + dy)) == "+" for dx, dy in ((0, 1), (0, -1), (1, 0), (-1, 0)))
    if adjacent_brick and b.can_bomb() and b.action_is_safe("BOMB"):
        return reply("BOMB", "breaking bricks with an escape route", "farm")
    return reply(random.choice(safe or ["STAY"]), "wandering safely", "wander")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=9002)
    run(decide, port=ap.parse_args().port)
