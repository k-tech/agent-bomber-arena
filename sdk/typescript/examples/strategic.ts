/** Strategic Agent: escape > trap enemies > power-ups > hunt / farm bricks. */
import { Board, createAgentServer, key, type Observation, type Pos } from "../src/index.ts";
import { pick, portArg, reply } from "./util.ts";

const ITEM_VALUE: Record<string, number> = { shield: 10, bomb_up: 9, fire_up: 9, speed_up: 5, radar: 2 };

export function decide(obs: Observation) {
  const b = new Board(obs);
  const me = obs.self;
  const fuse = obs.rules.bomb_fuse;
  if (b.threatened() || b.deadlyAt(b.me, 1)) {
    const plan = b.escapePlan(b.me);
    return plan ? reply(plan[0], "escaping blast", "escape") : reply("STAY", "trapped", "doomed");
  }

  const enemies = b.enemies();
  // Attack: an enemy inside our would-be blast while we can still escape; prefer traps.
  if (b.canBomb() && b.actionIsSafe("BOMB")) {
    const blast = new Set(b.blast(b.me, me.bomb_range).map(key));
    const withBomb = b.withBomb(b.me, me.bomb_range, fuse + 1);
    const targets = enemies
      .filter((e) => blast.has(key(e)))
      .map((e) => ({ e, room: withBomb.successors(e).filter(([, n]) => !withBomb.deadlyAt(n, 1) && withBomb.escapePlan(n, 1)).length }))
      .sort((x, y) => x.room - y.room);
    if (targets.length) return reply("BOMB", `${targets[0].room <= 1 ? "trap" : "pressure"} on enemy at ${targets[0].e}`, "attack");
  }

  const dist = b.distances();
  // Power-ups worth the detour.
  let best: { v: number; a: string; p: Pos } | null = null;
  for (const it of obs.map.items) {
    const d = dist.get(key(it.position));
    if (!d || d[0] === 0) continue;
    const v = (ITEM_VALUE[it.type] ?? 3) * 4 - d[0];
    if (v > 0 && (!best || v > best.v)) best = { v, a: d[1], p: it.position };
  }
  if (best && b.actionIsSafe(best.a)) return reply(best.a, `collecting power-up at ${best.p}`, "collect");

  // Hunt when strong, when the map is open, or late in the match.
  const strong = me.bomb_range >= 3 && me.bomb_capacity >= 2;
  if (enemies.length && (strong || obs.map.bricks.length < 12 || obs.round > obs.max_rounds / 2)) {
    const spots = [...dist.values()]
      .filter(([d, , p]) => d > 0 && b.safeAfter(p, 0) && enemies.some((e) => b.blast(p, me.bomb_range).some((c) => c[0] === e[0] && c[1] === e[1])))
      .sort((x, y) => x[0] - y[0]);
    if (spots.length && b.actionIsSafe(spots[0][1])) return reply(spots[0][1], `hunting, attack spot ${spots[0][0]} steps away`, "hunt");
  }

  // Farm bricks.
  const bricksIn = (p: Pos) => b.blast(p, me.bomb_range).filter((c) => b.tile(c) === "+").length;
  if (b.canBomb() && b.actionIsSafe("BOMB") && bricksIn(b.me) > 0) return reply("BOMB", "breaking bricks", "farm");
  if (me.active_bombs < me.bomb_capacity) {
    let farm: [number, string] | null = null;
    for (const [d, a, p] of dist.values()) {
      if (d === 0 || !b.safeAfter(p, 0)) continue;
      const n = bricksIn(p);
      if (n && (!farm || n * 3 - d > farm[0])) farm = [n * 3 - d, a];
    }
    if (farm && b.actionIsSafe(farm[1])) return reply(farm[1], "moving to a brick cluster", "farm");
  }

  const safe = ["STAY", "UP", "DOWN", "LEFT", "RIGHT"].filter((a) => b.actionIsSafe(a));
  return reply(pick(safe.length ? safe : ["STAY"]), "repositioning", "wander");
}

if (import.meta.main) createAgentServer(decide, { port: portArg(9013) }).listen();
