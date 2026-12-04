/** Survival Agent: escape danger first, keep distance from enemies, open bricks safely. */
import { Board, DIRS, createAgentServer, manhattan, type Dir, type Observation, type Pos } from "../src/index.ts";
import { pick, portArg, reply } from "./util.ts";

const MOVES = ["STAY", "UP", "DOWN", "LEFT", "RIGHT"];

export function decide(obs: Observation) {
  const b = new Board(obs);
  // 1. Danger: follow the shortest survivable plan.
  if (b.threatened() || b.deadlyAt(b.me, 1)) {
    const plan = b.escapePlan(b.me);
    return plan ? reply(plan[0], `escaping, safe in ${plan[1]} step(s)`, "escape") : reply("STAY", "no escape found", "doomed");
  }
  const safe = MOVES.filter((a) => b.actionIsSafe(a));
  // 2. Keep distance from enemies.
  const enemies = b.enemies();
  if (enemies.length && Math.min(...enemies.map((e) => manhattan(e, b.me))) <= 2 && safe.length) {
    const after = (a: string): number => {
      const n: Pos = a in DIRS ? b.slide(b.me, DIRS[a as Dir]) : b.me;
      return Math.min(...enemies.map((e) => manhattan(e, n)));
    };
    return reply(safe.reduce((best, a) => (after(a) > after(best) ? a : best)), "keeping distance", "evade");
  }
  // 3. Items nearby.
  const items = new Set(obs.map.items.map((i) => `${i.position[0]},${i.position[1]}`));
  const near = [...b.distances()].filter(([k, [d]]) => items.has(k) && d > 0).map(([, v]) => v).sort((x, y) => x[0] - y[0]);
  if (near.length && near[0][0] <= 6 && b.actionIsSafe(near[0][1])) return reply(near[0][1], `collecting item at ${near[0][2]}`, "collect");
  // 4. Bomb an adjacent brick if we can escape.
  const adjacentBrick = Object.values(DIRS).some(([dx, dy]) => b.tile([b.me[0] + dx, b.me[1] + dy]) === "+");
  if (adjacentBrick && b.canBomb() && b.actionIsSafe("BOMB")) return reply("BOMB", "breaking bricks with an escape route", "farm");
  return reply(pick(safe.length ? safe : ["STAY"]), "wandering safely", "wander");
}

if (import.meta.main) createAgentServer(decide, { port: portArg(9012) }).listen();
