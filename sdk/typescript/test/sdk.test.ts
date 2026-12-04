import assert from "node:assert/strict";
import { test } from "node:test";
import { Board, createAgentServer, normalize, sign, verifySignature, type Observation } from "../src/index.ts";
import { decide as strategic } from "../examples/strategic.ts";
import { decide as survival } from "../examples/survival.ts";

function obs(tiles: string[], extra: Partial<Observation> & { me?: Partial<Observation["self"]> } = {}): Observation {
  const { me, ...rest } = extra;
  return {
    mode: "ffa",
    round: 5,
    max_rounds: 120,
    remaining_rounds: 116,
    self: { id: "player_01", position: [1, 1], alive: true, team: null, bomb_capacity: 1, active_bombs: 0, bomb_range: 2, speed: 0, shield: 0, vision: null, kills: 0, score: 0, ...me },
    map: { width: tiles[0].length, height: tiles.length, tiles, walls: [], bricks: [], bombs: [], items: [] },
    players: [],
    visible_events: [],
    team_messages: [],
    zone: { enabled: false, safe_min: [1, 1], safe_max: [tiles[0].length - 2, tiles.length - 2], next_shrink_round: null },
    rules: { rules_version: "1.0", bomb_fuse: 3, max_bomb_capacity: 8, max_bomb_range: 8, max_speed: 1, max_shield: 1, friendly_fire: false, vision_radius: null, decision_timeout_ms: 5000 },
    ...rest,
  };
}

const CORRIDOR = ["#######", "#.....#", "#.#####", "#######"];

test("normalize accepts strings and repairs bad output", () => {
  assert.deepEqual(normalize(" bomb "), { action: "BOMB" });
  assert.equal(normalize(null).action, "STAY");
  assert.equal(normalize({ action: "up", reasoning: "x".repeat(900) }).reasoning!.length, 500);
});

test("signature round-trip", () => {
  const sig = sign("s3cret", "123", '{"a":1}');
  assert.ok(verifySignature("s3cret", "123", '{"a":1}', sig));
  assert.ok(!verifySignature("s3cret", "124", '{"a":1}', sig));
  assert.ok(!verifySignature("other", "123", '{"a":1}', sig));
});

test("danger includes chain reactions", () => {
  const o = obs(CORRIDOR, { me: { position: [5, 1] } });
  o.map.bombs = [
    { id: 1, position: [1, 1], owner: "p2", fuse: 1, range: 2 },
    { id: 2, position: [3, 1], owner: "p2", fuse: 3, range: 2 },
  ];
  const b = new Board(o);
  assert.ok(b.deadlyAt([5, 1], 1), "bomb 2 is chained to t=1 and reaches x=5");
  assert.ok(b.threatened());
});

test("escape plan leaves the blast line", () => {
  const o = obs(CORRIDOR, { me: { position: [1, 1] } });
  o.map.bombs = [{ id: 1, position: [3, 1], owner: "p2", fuse: 3, range: 3 }];
  const b = new Board(o);
  assert.deepEqual(b.escapePlan(b.me), ["DOWN", 1]);
  assert.equal(survival(o).action, "DOWN");
  assert.equal(strategic(o).action, "DOWN");
});

test("bombing in a dead end is unsafe", () => {
  const o = obs(["#####", "#..##", "#####"], { me: { position: [1, 1] } });
  assert.ok(!new Board(o).actionIsSafe("BOMB"));
});

test("strategic agent traps an enemy it can escape from", () => {
  const o = obs(["#######", "#.....#", "#.#####", "#######"], { me: { position: [2, 1] } });
  o.players = [{ id: "player_02", name: "B", position: [4, 1], alive: true, team: null, is_teammate: false, bomb_range: 1, speed: 0, shield: 0, kills: 0 }];
  assert.equal(strategic(o).action, "BOMB");
});

test("server verifies signatures and caches by request_id", async () => {
  let calls = 0;
  const srv = createAgentServer(() => (calls++, "LEFT"), { port: 0, host: "127.0.0.1", secret: "k" });
  await srv.listen();
  const port = (srv.server.address() as { port: number }).port;
  const body = JSON.stringify({ protocol_version: "1.0", request_id: "m:p:1", match_id: "m", round: 1, player_id: "p", deadline_ms: 5000, observation: obs(CORRIDOR) });
  const post = (ts: string, sig: string) =>
    fetch(`http://127.0.0.1:${port}/agent/decide`, { method: "POST", body, headers: { "content-type": "application/json", "x-arena-timestamp": ts, "x-arena-signature": sig } });
  try {
    const ts = String(Date.now());
    assert.equal((await post(ts, "sha256=bad")).status, 401);
    const ok = await post(ts, sign("k", ts, body));
    assert.equal(ok.status, 200);
    assert.deepEqual(await ok.json(), { action: "LEFT" });
    await post(ts, sign("k", ts, body));
    assert.equal(calls, 1, "retry served from cache");
    assert.equal((await fetch(`http://127.0.0.1:${port}/agent/health`)).status, 200);
  } finally {
    await srv.close();
  }
});
