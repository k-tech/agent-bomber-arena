"""Tactical helpers computed only from the observation.

Time index convention: t = 0 is now (before this round resolves), t = 1 is right after this
round's resolution, etc. A bomb with fuse f explodes at t = f. A bomb placed now explodes at
t = bomb_fuse + 1. Moves slide up to 1 + speed cells.
"""

from __future__ import annotations

from collections import deque
from typing import Dict, Iterable, List, Optional, Tuple

Pos = Tuple[int, int]
DIRS = {"UP": (0, -1), "DOWN": (0, 1), "LEFT": (-1, 0), "RIGHT": (1, 0)}


class Board:
    def __init__(self, obs: dict):
        self.obs = obs
        m = obs["map"]
        self.w, self.h = m["width"], m["height"]
        self.grid = [row.replace("?", "+") for row in m["tiles"]]
        self.me: Pos = tuple(obs["self"]["position"])
        self.speed: int = obs["self"].get("speed", 0)
        self.bombs = [
            {"pos": tuple(b["position"]), "range": b["range"], "t": b["fuse"], "owner": b["owner"]}
            for b in m["bombs"]
        ]
        self.zone_ring: set = set()
        self.zone_t: Optional[int] = None
        zone = obs.get("zone") or {}
        if zone.get("enabled") and zone.get("next_shrink_round"):
            (ax, ay), (bx, by) = zone["safe_min"], zone["safe_max"]
            for y in range(ay, by + 1):
                for x in range(ax, bx + 1):
                    if x in (ax, bx) or y in (ay, by):
                        self.zone_ring.add((x, y))
            self.zone_t = max(0, zone["next_shrink_round"] - obs["round"]) + 1
        self.danger: Dict[Pos, List[int]] = {}
        self.recompute()

    # --- map -------------------------------------------------------------------------
    def tile(self, p: Pos) -> str:
        x, y = p
        if x < 0 or y < 0 or x >= self.w or y >= self.h:
            return "#"
        return self.grid[y][x]

    def has_bomb(self, p: Pos) -> bool:
        return any(b["pos"] == p for b in self.bombs)

    def passable(self, p: Pos) -> bool:
        return self.tile(p) == "." and not self.has_bomb(p)

    def blast(self, center: Pos, rng: int) -> List[Pos]:
        cells = [center]
        for dx, dy in DIRS.values():
            for k in range(1, rng + 1):
                p = (center[0] + dx * k, center[1] + dy * k)
                t = self.tile(p)
                if t == "#":
                    break
                cells.append(p)
                if t == "+":
                    break
        return cells

    # --- danger ----------------------------------------------------------------------
    def recompute(self) -> None:
        changed = True
        while changed:  # chain reactions
            changed = False
            for b in self.bombs:
                cells = self.blast(b["pos"], b["range"])
                for o in self.bombs:
                    if o is not b and o["t"] > b["t"] and o["pos"] in cells:
                        o["t"] = b["t"]
                        changed = True
        self.danger = {}
        for b in self.bombs:
            for c in self.blast(b["pos"], b["range"]):
                self.danger.setdefault(c, [])
                if b["t"] not in self.danger[c]:
                    self.danger[c].append(b["t"])

    def with_bomb(self, at: Pos, rng: int, t: int) -> "Board":
        b = Board.__new__(Board)
        b.__dict__ = dict(self.__dict__)
        b.bombs = [dict(x) for x in self.bombs] + [{"pos": at, "range": rng, "t": t, "owner": "me"}]
        b.recompute()
        return b

    def deadly_at(self, p: Pos, t: int) -> bool:
        if self.zone_t is not None and t >= self.zone_t and p in self.zone_ring:
            return True
        return t in self.danger.get(p, ())

    def safe_after(self, p: Pos, t: int) -> bool:
        if self.zone_t is not None and p in self.zone_ring and self.zone_t <= t + 1:
            return False
        return all(x <= t for x in self.danger.get(p, ()))

    def threatened(self, p: Optional[Pos] = None) -> bool:
        return not self.safe_after(p or self.me, 0)

    # --- movement --------------------------------------------------------------------
    def slide(self, p: Pos, d: Tuple[int, int]) -> Pos:
        for _ in range(self.speed + 1):
            n = (p[0] + d[0], p[1] + d[1])
            if not self.passable(n):
                break
            p = n
        return p

    def successors(self, p: Pos) -> Iterable[Tuple[str, Pos]]:
        yield "STAY", p
        for a, d in DIRS.items():
            n = self.slide(p, d)
            if n != p:
                yield a, n

    def escape_plan(self, start: Pos, t0: int = 0) -> Optional[Tuple[str, int]]:
        """First action of a survivable plan from `start` at time t0, and its length."""
        if self.safe_after(start, t0) and not self.deadly_at(start, t0):
            return "STAY", 0
        zone = self.zone_t if self.zone_t is not None and self.zone_t <= t0 + 10 else 0
        horizon = max([b["t"] for b in self.bombs] + [t0, zone]) + 2
        q = deque([(start, t0, "STAY")])
        seen = set()
        while q:
            p, t, first = q.popleft()
            if t >= horizon:
                continue
            for a, n in self.successors(p):
                nt = t + 1
                if self.deadly_at(n, nt) or (n, nt) in seen:
                    continue
                seen.add((n, nt))
                f = a if t == t0 else first
                if self.safe_after(n, nt):
                    return f, nt - t0
                q.append((n, nt, f))
        return None

    def action_is_safe(self, action: str) -> bool:
        me = self.obs["self"]
        if action == "BOMB":
            b = self.with_bomb(self.me, me["bomb_range"], self.obs["rules"]["bomb_fuse"] + 1)
            return not b.deadly_at(self.me, 1) and b.escape_plan(self.me, 1) is not None
        n = self.slide(self.me, DIRS[action]) if action in DIRS else self.me
        return not self.deadly_at(n, 1) and self.escape_plan(n, 1) is not None

    def distances(self, start: Optional[Pos] = None) -> Dict[Pos, Tuple[int, str]]:
        """BFS over passable cells: cell -> (distance, first action)."""
        start = start or self.me
        out = {start: (0, "STAY")}
        q = deque([start])
        while q:
            p = q.popleft()
            d, first = out[p]
            for a, (dx, dy) in DIRS.items():
                n = (p[0] + dx, p[1] + dy)
                if n in out or not self.passable(n):
                    continue
                out[n] = (d + 1, a if d == 0 else first)
                q.append(n)
        return out

    def can_bomb(self) -> bool:
        me = self.obs["self"]
        return me["active_bombs"] < me["bomb_capacity"] and not self.has_bomb(self.me)

    def enemies(self) -> List[Pos]:
        return [tuple(p["position"]) for p in self.obs["players"] if p["alive"] and not p["is_teammate"] and p["position"]]


def manhattan(a: Pos, b: Pos) -> int:
    return abs(a[0] - b[0]) + abs(a[1] - b[1])
