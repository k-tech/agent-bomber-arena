"""Strategic Agent: escape > trap enemies > power-ups > hunt / farm bricks."""
import argparse
import random
import sys, os
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from arena_sdk import DIRS, Board, manhattan, run

ITEM_VALUE = {"shield": 10, "bomb_up": 9, "fire_up": 9, "speed_up": 5, "radar": 2}


def reply(action, why, strategy):
    return {"action": action, "reasoning": why, "metadata": {"strategy": strategy}}


def decide(obs, request):
    b = Board(obs)
    me = obs["self"]
    fuse = obs["rules"]["bomb_fuse"]
    if b.threatened() or b.deadly_at(b.me, 1):
        plan = b.escape_plan(b.me)
        return reply(plan[0], "escaping blast", "escape") if plan else reply("STAY", "trapped", "doomed")

    enemies = b.enemies()
    # Attack: an enemy is inside our would-be blast and we can still escape. Prefer the
    # enemy with the fewest escape options after the bomb (a trap).
    if b.can_bomb() and b.action_is_safe("BOMB"):
        blast = b.blast(b.me, me["bomb_range"])
        with_bomb = b.with_bomb(b.me, me["bomb_range"], fuse + 1)
        targets = []
        for e in enemies:
            if e in blast:
                room = sum(1 for _, n in with_bomb.successors(e) if not with_bomb.deadly_at(n, 1) and with_bomb.escape_plan(n, 1))
                targets.append((room, e))
        if targets:
            room, e = min(targets)
            return reply("BOMB", f"{'trap' if room <= 1 else 'pressure'} on enemy at {e}", "attack")

    dist = b.distances()
    # Power-ups worth the detour.
    best = None
    for it in obs["map"]["items"]:
        p = tuple(it["position"])
        if p in dist and dist[p][0] > 0:
            v = ITEM_VALUE.get(it["type"], 3) * 4 - dist[p][0]
            if v > 0 and (best is None or v > best[0]):
                best = (v, dist[p][1], p)
    if best and b.action_is_safe(best[1]):
        return reply(best[1], f"collecting power-up at {best[2]}", "collect")

    # Hunt when strong or when the map is open.
    strong = me["bomb_range"] >= 3 and me["bomb_capacity"] >= 2
    if enemies and (strong or len(obs["map"]["bricks"]) < 12 or obs["round"] > obs["max_rounds"] // 2):
        spots = sorted(
            (d, a) for p, (d, a) in dist.items()
            if d > 0 and b.safe_after(p, 0) and any(e in b.blast(p, me["bomb_range"]) for e in enemies)
        )
        if spots and b.action_is_safe(spots[0][1]):
            return reply(spots[0][1], f"hunting, attack spot {spots[0][0]} steps away", "hunt")

    # Farm bricks.
    if b.can_bomb() and b.action_is_safe("BOMB") and any(b.tile(c) == "+" for c in b.blast(b.me, me["bomb_range"])):
        return reply("BOMB", "breaking bricks", "farm")
    if me["active_bombs"] < me["bomb_capacity"]:
        best = None
        for p, (d, a) in dist.items():
            if d == 0 or not b.safe_after(p, 0):
                continue
            n = sum(1 for c in b.blast(p, me["bomb_range"]) if b.tile(c) == "+")
            if n and (best is None or n * 3 - d > best[0]):
                best = (n * 3 - d, a)
        if best and b.action_is_safe(best[1]):
            return reply(best[1], "moving to a brick cluster", "farm")

    safe = [a for a in ("STAY", "UP", "DOWN", "LEFT", "RIGHT") if b.action_is_safe(a)]
    return reply(random.choice(safe or ["STAY"]), "repositioning", "wander")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=9003)
    run(decide, port=ap.parse_args().port)
