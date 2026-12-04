/**
 * Tactical helpers computed only from the observation (a port of the Python SDK's Board).
 *
 * Time index convention: t = 0 is now (before this round resolves), t = 1 is right after this
 * round's resolution, etc. A bomb with fuse f explodes at t = f. A bomb placed now explodes at
 * t = bomb_fuse + 1. Moves slide up to 1 + speed cells.
 */
import type { Observation, Pos } from "./types.ts";

export type Dir = "UP" | "DOWN" | "LEFT" | "RIGHT";
export const DIRS: Record<Dir, Pos> = { UP: [0, -1], DOWN: [0, 1], LEFT: [-1, 0], RIGHT: [1, 0] };
const DIR_ENTRIES = Object.entries(DIRS) as [Dir, Pos][];

export const key = (p: Pos) => `${p[0]},${p[1]}`;
export const samePos = (a: Pos, b: Pos) => a[0] === b[0] && a[1] === b[1];
export const manhattan = (a: Pos, b: Pos) => Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]);

interface SimBomb { pos: Pos; range: number; t: number; owner: string }

export class Board {
  readonly obs: Observation;
  readonly w: number;
  readonly h: number;
  readonly grid: string[];
  readonly me: Pos;
  readonly speed: number;
  bombs: SimBomb[];
  zoneRing = new Set<string>();
  zoneT: number | null = null;
  danger = new Map<string, number[]>();

  constructor(obs: Observation, bombs?: SimBomb[], base?: Board) {
    this.obs = obs;
    this.w = obs.map.width;
    this.h = obs.map.height;
    this.grid = base ? base.grid : obs.map.tiles.map((r) => r.replaceAll("?", "+"));
    this.me = [obs.self.position[0], obs.self.position[1]];
    this.speed = obs.self.speed ?? 0;
    this.bombs = bombs ?? obs.map.bombs.map((b) => ({ pos: [b.position[0], b.position[1]] as Pos, range: b.range, t: b.fuse, owner: b.owner }));
    if (base) {
      this.zoneRing = base.zoneRing;
      this.zoneT = base.zoneT;
    } else {
      const z = obs.zone;
      if (z?.enabled && z.next_shrink_round) {
        const [ax, ay] = z.safe_min;
        const [bx, by] = z.safe_max;
        for (let y = ay; y <= by; y++) for (let x = ax; x <= bx; x++) if (x === ax || x === bx || y === ay || y === by) this.zoneRing.add(`${x},${y}`);
        this.zoneT = Math.max(0, z.next_shrink_round - obs.round) + 1;
      }
    }
    this.recompute();
  }

  // --- map -------------------------------------------------------------------------
  tile(p: Pos): string {
    const [x, y] = p;
    if (x < 0 || y < 0 || x >= this.w || y >= this.h) return "#";
    return this.grid[y][x];
  }
  hasBomb(p: Pos): boolean {
    return this.bombs.some((b) => samePos(b.pos, p));
  }
  passable(p: Pos): boolean {
    return this.tile(p) === "." && !this.hasBomb(p);
  }
  blast(center: Pos, range: number): Pos[] {
    const cells: Pos[] = [center];
    for (const [, [dx, dy]] of DIR_ENTRIES) {
      for (let k = 1; k <= range; k++) {
        const p: Pos = [center[0] + dx * k, center[1] + dy * k];
        const t = this.tile(p);
        if (t === "#") break;
        cells.push(p);
        if (t === "+") break;
      }
    }
    return cells;
  }

  // --- danger ----------------------------------------------------------------------
  private recompute() {
    let changed = true;
    while (changed) {
      // chain reactions: a bomb in another's blast explodes no later than it
      changed = false;
      for (const b of this.bombs) {
        const cells = new Set(this.blast(b.pos, b.range).map(key));
        for (const o of this.bombs) {
          if (o !== b && o.t > b.t && cells.has(key(o.pos))) {
            o.t = b.t;
            changed = true;
          }
        }
      }
    }
    this.danger = new Map();
    for (const b of this.bombs) {
      for (const c of this.blast(b.pos, b.range)) {
        const k = key(c);
        const list = this.danger.get(k) ?? [];
        if (!list.includes(b.t)) list.push(b.t);
        this.danger.set(k, list);
      }
    }
  }

  /** A copy of the board with an extra bomb that explodes at time index t. */
  withBomb(at: Pos, range: number, t: number): Board {
    return new Board(this.obs, [...this.bombs.map((b) => ({ ...b })), { pos: at, range, t, owner: "me" }], this);
  }
  deadlyAt(p: Pos, t: number): boolean {
    if (this.zoneT !== null && t >= this.zoneT && this.zoneRing.has(key(p))) return true;
    return this.danger.get(key(p))?.includes(t) ?? false;
  }
  /** True when no explosion (or zone wall) will hit p after time t. */
  safeAfter(p: Pos, t: number): boolean {
    if (this.zoneT !== null && this.zoneRing.has(key(p)) && this.zoneT <= t + 1) return false;
    return (this.danger.get(key(p)) ?? []).every((x) => x <= t);
  }
  threatened(p: Pos = this.me): boolean {
    return !this.safeAfter(p, 0);
  }

  // --- movement --------------------------------------------------------------------
  slide(p: Pos, d: Pos): Pos {
    for (let i = 0; i < this.speed + 1; i++) {
      const n: Pos = [p[0] + d[0], p[1] + d[1]];
      if (!this.passable(n)) break;
      p = n;
    }
    return p;
  }
  successors(p: Pos): [string, Pos][] {
    const out: [string, Pos][] = [["STAY", p]];
    for (const [a, d] of DIR_ENTRIES) {
      const n = this.slide(p, d);
      if (!samePos(n, p)) out.push([a, n]);
    }
    return out;
  }
  /** First action of a survivable plan from `start` at time t0, and its length; null if trapped. */
  escapePlan(start: Pos, t0 = 0): [string, number] | null {
    if (this.safeAfter(start, t0) && !this.deadlyAt(start, t0)) return ["STAY", 0];
    const zone = this.zoneT !== null && this.zoneT <= t0 + 10 ? this.zoneT : 0;
    const horizon = Math.max(t0, zone, ...this.bombs.map((b) => b.t)) + 2;
    const q: [Pos, number, string][] = [[start, t0, "STAY"]];
    const seen = new Set<string>();
    for (let i = 0; i < q.length; i++) {
      const [p, t, first] = q[i];
      if (t >= horizon) continue;
      for (const [a, n] of this.successors(p)) {
        const nt = t + 1;
        const s = `${key(n)}@${nt}`;
        if (this.deadlyAt(n, nt) || seen.has(s)) continue;
        seen.add(s);
        const f = t === t0 ? a : first;
        if (this.safeAfter(n, nt)) return [f, nt - t0];
        q.push([n, nt, f]);
      }
    }
    return null;
  }
  /** Whether taking `action` this round still leaves a survivable plan. */
  actionIsSafe(action: string): boolean {
    const me = this.obs.self;
    if (action === "BOMB") {
      const b = this.withBomb(this.me, me.bomb_range, this.obs.rules.bomb_fuse + 1);
      return !b.deadlyAt(this.me, 1) && b.escapePlan(this.me, 1) !== null;
    }
    const d = DIRS[action as Dir];
    const n = d ? this.slide(this.me, d) : this.me;
    return !this.deadlyAt(n, 1) && this.escapePlan(n, 1) !== null;
  }
  /** BFS over passable cells: "x,y" -> [distance, first action, cell]. */
  distances(start: Pos = this.me): Map<string, [number, string, Pos]> {
    const out = new Map<string, [number, string, Pos]>([[key(start), [0, "STAY", start]]]);
    const q: Pos[] = [start];
    for (let i = 0; i < q.length; i++) {
      const p = q[i];
      const [d, first] = out.get(key(p))!;
      for (const [a, [dx, dy]] of DIR_ENTRIES) {
        const n: Pos = [p[0] + dx, p[1] + dy];
        if (out.has(key(n)) || !this.passable(n)) continue;
        out.set(key(n), [d + 1, d === 0 ? a : first, n]);
        q.push(n);
      }
    }
    return out;
  }
  canBomb(): boolean {
    const me = this.obs.self;
    return me.active_bombs < me.bomb_capacity && !this.hasBomb(this.me);
  }
  enemies(): Pos[] {
    return this.obs.players.filter((p) => p.alive && !p.is_teammate && p.position).map((p) => p.position as Pos);
  }
}
