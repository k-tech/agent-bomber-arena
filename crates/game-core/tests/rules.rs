use agent_protocol::{Action, ItemKind};
use game_core::*;

const ARENA: [&str; 7] = [
    "#######",
    "#.....#",
    "#.#.#.#",
    "#.....#",
    "#.#.#.#",
    "#.....#",
    "#######",
];

fn cfg() -> RulesConfig {
    let mut c = RulesConfig::for_mode(GameMode::Ffa);
    c.shrink_start_round = None;
    c.item_drop_pct = 0;
    c
}

fn acts(a: &[Action]) -> Vec<TurnInput> {
    a.iter().map(|x| TurnInput::act(*x)).collect()
}

fn has_event(st: &GameState, ty: &str) -> bool {
    st.last_round_events().iter().any(|e| e.kind.type_name() == ty)
}

fn two(a: [i32; 2], b: [i32; 2]) -> GameState {
    GameState::sandbox(&ARENA, cfg(), &[("a", a, None), ("b", b, None)])
}

#[test]
fn moves_and_walls() {
    let mut st = two([1, 1], [5, 5]);
    st.step(&acts(&[Action::Right, Action::Up])).unwrap();
    assert_eq!(st.players[0].position, [2, 1]);
    assert_eq!(st.players[1].position, [5, 4]);
    // [2,1] DOWN is the pillar at [2,2].
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    assert_eq!(st.players[0].position, [2, 1]);
    assert!(has_event(&st, "action_failed"));
    assert_eq!(st.players[0].stats.blocked_moves, 1);
    // Border.
    st.step(&acts(&[Action::Up, Action::Stay])).unwrap();
    assert_eq!(st.players[0].position, [2, 1]);
}

#[test]
fn contested_cell_blocks_everyone() {
    let mut st = two([1, 1], [3, 1]);
    st.step(&acts(&[Action::Right, Action::Left])).unwrap();
    assert_eq!(st.players[0].position, [1, 1]);
    assert_eq!(st.players[1].position, [3, 1]);
}

#[test]
fn swap_is_blocked_but_follow_works() {
    let mut st = two([1, 1], [2, 1]);
    st.step(&acts(&[Action::Right, Action::Left])).unwrap();
    assert_eq!(st.players[0].position, [1, 1]);
    assert_eq!(st.players[1].position, [2, 1]);
    st.step(&acts(&[Action::Right, Action::Right])).unwrap();
    assert_eq!(st.players[0].position, [2, 1]);
    assert_eq!(st.players[1].position, [3, 1]);
    // Cannot walk into a player who stays.
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    assert_eq!(st.players[0].position, [2, 1]);
}

#[test]
fn movement_is_order_independent() {
    // Same scenario with players listed in the opposite order gives mirrored results.
    let mut a = two([1, 1], [2, 1]);
    let mut b = two([2, 1], [1, 1]);
    a.step(&acts(&[Action::Right, Action::Right])).unwrap();
    b.step(&acts(&[Action::Right, Action::Right])).unwrap();
    assert_eq!(a.players[0].position, b.players[1].position);
    assert_eq!(a.players[1].position, b.players[0].position);
}

#[test]
fn bomb_fuse_timing_and_range() {
    // a bombs at [1,1]; b stands at [3,1] (distance 2, range 2) and dies when it blows.
    let mut st = two([1, 1], [3, 1]);
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    assert_eq!(st.bombs.len(), 1);
    assert_eq!(st.bombs[0].fuse, 3);
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap(); // a -> [1,2]
    assert_eq!(st.bombs[0].fuse, 2);
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap(); // a -> [1,3]
    assert_eq!(st.bombs[0].fuse, 1);
    assert!(st.players[1].alive);
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap(); // a -> [2,3], boom
    assert!(st.bombs.is_empty());
    assert!(st.players[0].alive);
    assert!(!st.players[1].alive);
    assert_eq!(st.players[1].death_cause, Some(DeathCause::Bomb));
    assert_eq!(st.players[0].kills, 1);
    assert_eq!(st.players[0].active_bombs, 0);
    assert!(st.is_finished());
    let r = st.result().unwrap();
    assert_eq!(r.winner.as_deref(), Some("a"));
    assert_eq!(r.reason, "last_survivor");
    assert_eq!(r.final_round, 4);
    // Kill +30, survive +100.
    assert_eq!(st.players[0].score, 130);
}

#[test]
fn walls_block_blast() {
    // Bomb at [1,1]; b at [1,3] behind nothing (column x=1 has no pillar) -> range 2 reaches.
    // c-style check: [3,3] is not in line. Pillar [2,2] protects diagonal anyway.
    let mut st = two([2, 1], [2, 3]);
    // [2,1] -> [2,3] passes through the pillar [2,2]: blast must stop.
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    assert!(st.bombs.is_empty());
    assert!(st.players[1].alive, "pillar must stop the blast");
    assert!(st.players[0].alive);
}

#[test]
fn brick_stops_blast_and_breaks() {
    let rows = ["#######", "#..+..#", "#.#.#.#", "#.....#", "#.#.#.#", "#.....#", "#######"];
    let mut st = GameState::sandbox(&rows, cfg(), &[("a", [2, 1], None), ("b", [4, 1], None)]);
    st.players[0].bomb_range = 3;
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Left, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    assert_eq!(st.map.get([3, 1]), Tile::Floor);
    assert!(st.players[1].alive, "brick must absorb the blast");
    assert_eq!(st.players[0].stats.bricks_destroyed, 1);
    assert_eq!(st.players[0].score, 2);
    assert!(has_event(&st, "brick_destroyed"));
}

#[test]
fn chain_reaction() {
    let mut st = two([1, 1], [5, 5]);
    st.players[0].bomb_capacity = 2;
    // Bomb 1 at [1,1] (round 1), bomb 2 at [1,3] (round 3) -> bomb 1 explodes at end of
    // round 4 and chains bomb 2 (which would otherwise explode at end of round 6).
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap(); // at [1,3]
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap(); // placed round 4, blast of bomb 1 reaches [1,3]
    // player 'a' stood on [1,3] during the explosion -> dead by own bomb.
    assert!(st.bombs.is_empty(), "second bomb must be chained");
    let chained = st
        .last_round_events()
        .iter()
        .filter(|e| matches!(&e.kind, EventKind::BombExploded { chained_by: Some(1), .. }))
        .count();
    assert_eq!(chained, 1);
    assert!(!st.players[0].alive);
    assert_eq!(st.players[0].death_cause, Some(DeathCause::SelfBomb));
    assert_eq!(st.players[0].score, -15);
}

#[test]
fn shield_absorbs_one_hit() {
    let mut st = two([1, 1], [3, 1]);
    st.players[1].shield = 1;
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    assert!(st.players[1].alive);
    assert_eq!(st.players[1].shield, 0);
    assert!(has_event(&st, "player_damaged"));
}

#[test]
fn simultaneous_death_is_a_draw() {
    let mut st = two([1, 1], [3, 1]);
    st.step(&acts(&[Action::Bomb, Action::Bomb])).unwrap();
    for _ in 0..3 {
        st.step(&acts(&[Action::Stay, Action::Stay])).unwrap();
    }
    assert!(st.is_finished());
    let r = st.result().unwrap();
    assert!(r.draw);
    assert_eq!(r.winner, None);
    assert!(r.ranking.iter().all(|e| e.rank == 1));
}

#[test]
fn near_miss_recorded() {
    let mut st = two([1, 1], [3, 1]);
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Right])).unwrap(); // b leaves the blast on the last round
    assert!(st.players[1].alive);
    assert_eq!(st.players[1].stats.near_misses, 1);
}

#[test]
fn bombs_block_movement() {
    let mut st = two([1, 1], [3, 1]);
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap(); // a leaves its bomb
    assert_eq!(st.players[0].position, [2, 1]);
    st.step(&acts(&[Action::Left, Action::Stay])).unwrap(); // back onto the bomb: blocked
    assert_eq!(st.players[0].position, [2, 1]);
}

#[test]
fn bomb_capacity_enforced() {
    let mut st = two([1, 1], [5, 5]);
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    assert_eq!(st.bombs.len(), 1);
    assert_eq!(st.players[0].stats.failed_bombs, 1);
}

#[test]
fn items_pickup_and_caps() {
    let mut st = two([1, 1], [5, 5]);
    st.items.push(Item { position: [2, 1], kind: ItemKind::FireUp });
    st.items.push(Item { position: [3, 1], kind: ItemKind::SpeedUp });
    st.items.push(Item { position: [4, 1], kind: ItemKind::SpeedUp });
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    assert_eq!(st.players[0].bomb_range, 3);
    assert_eq!(st.players[0].score, 5);
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    assert_eq!(st.players[0].speed, 1);
    // Speed 1: next move covers two cells and picks up the item on the way (capped).
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    assert_eq!(st.players[0].position, [5, 1]);
    assert_eq!(st.players[0].speed, 1);
    assert_eq!(st.players[0].stats.items_collected, 3);
    assert!(st.items.is_empty());
}

#[test]
fn items_burn_in_blasts() {
    let mut st = two([1, 1], [5, 5]);
    st.items.push(Item { position: [1, 3], kind: ItemKind::Shield });
    st.step(&acts(&[Action::Bomb, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay])).unwrap();
    assert!(st.items.is_empty());
    assert!(has_event(&st, "item_destroyed"));
}

#[test]
fn timeouts_lead_to_forfeit() {
    let mut st = two([1, 1], [5, 5]);
    let timeout = TurnInput { action: None, outcome: DecisionOutcome::Timeout, team_message: None };
    for r in 1..=5 {
        st.step(&[timeout.clone(), TurnInput::act(Action::Stay)]).unwrap();
        if r == 3 {
            assert!(has_event(&st, "agent_unstable"));
        }
    }
    assert!(!st.players[0].alive);
    assert_eq!(st.players[0].death_cause, Some(DeathCause::Forfeit));
    assert_eq!(st.result().unwrap().winner.as_deref(), Some("b"));
}

#[test]
fn success_resets_failure_streak() {
    let mut st = two([1, 1], [5, 5]);
    let timeout = TurnInput { action: None, outcome: DecisionOutcome::Timeout, team_message: None };
    for _ in 0..4 {
        st.step(&[timeout.clone(), TurnInput::act(Action::Stay)]).unwrap();
    }
    st.step(&acts(&[Action::Stay, Action::Stay])).unwrap();
    for _ in 0..4 {
        st.step(&[timeout.clone(), TurnInput::act(Action::Stay)]).unwrap();
    }
    assert!(st.players[0].alive);
}

#[test]
fn invalid_action_penalty_and_default() {
    let mut st = two([1, 1], [5, 5]);
    let bad = TurnInput {
        action: None,
        outcome: DecisionOutcome::Invalid { raw: "JUMP".into(), reason: "unknown action".into() },
        team_message: None,
    };
    st.step(&[bad, TurnInput::act(Action::Stay)]).unwrap();
    assert_eq!(st.players[0].position, [1, 1]);
    assert_eq!(st.players[0].score, -2);
    assert_eq!(st.players[0].stats.invalid_actions, 1);
}

#[test]
fn surrender_eliminates() {
    let mut st = two([1, 1], [5, 5]);
    st.step(&acts(&[Action::Surrender, Action::Stay])).unwrap();
    assert!(!st.players[0].alive);
    assert_eq!(st.players[0].death_cause, Some(DeathCause::Quit));
    assert!(st.is_finished());
}

#[test]
fn max_rounds_ranking() {
    let mut c = cfg();
    c.max_rounds = 3;
    let mut st = GameState::sandbox(&ARENA, c, &[("a", [1, 1], None), ("b", [5, 5], None)]);
    st.items.push(Item { position: [2, 1], kind: ItemKind::BombUp });
    for _ in 0..3 {
        st.step(&acts(&[Action::Right, Action::Stay])).unwrap();
    }
    let r = st.result().unwrap();
    assert_eq!(r.reason, "max_rounds");
    // Both alive, same kills; a has more score from the item.
    assert_eq!(r.winner.as_deref(), Some("a"));
    assert_eq!(r.ranking[0].player_id, "a");
    assert_eq!(st.players[0].score, 105);
    assert_eq!(st.players[1].score, 100);
}

#[test]
fn zone_shrinks_and_kills() {
    let mut c = cfg();
    c.shrink_start_round = Some(2);
    c.shrink_interval = 1;
    c.min_zone_size = 1;
    let mut st = GameState::sandbox(&ARENA, c, &[("a", [1, 1], None), ("b", [3, 3], None)]);
    st.step(&acts(&[Action::Stay, Action::Stay])).unwrap();
    assert!(st.players[0].alive);
    st.step(&acts(&[Action::Stay, Action::Stay])).unwrap();
    assert!(!st.players[0].alive);
    assert_eq!(st.players[0].death_cause, Some(DeathCause::Zone));
    assert_eq!(st.map.get([1, 1]), Tile::Wall);
    assert_eq!(st.zone.safe_min, [2, 2]);
    assert!(st.is_finished());
}

#[test]
fn team_mode_and_friendly_fire() {
    let mut c = RulesConfig::for_mode(GameMode::Team);
    c.shrink_start_round = None;
    c.friendly_fire = false;
    let mut st = GameState::sandbox(
        &ARENA,
        c,
        &[("a1", [1, 1], Some(0)), ("a2", [3, 1], Some(0)), ("b1", [5, 5], Some(1)), ("b2", [1, 5], Some(1))],
    );
    st.step(&acts(&[Action::Bomb, Action::Stay, Action::Stay, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay, Action::Stay, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Down, Action::Stay, Action::Stay, Action::Stay])).unwrap();
    st.step(&acts(&[Action::Right, Action::Stay, Action::Stay, Action::Stay])).unwrap();
    assert!(st.players[1].alive, "friendly fire disabled");
    let obs = st.observe(0);
    let mate = obs.players.iter().find(|p| p.id == "a2").unwrap();
    assert!(mate.is_teammate);
}

#[test]
fn team_messages_delivered_to_teammates_only() {
    let mut c = RulesConfig::for_mode(GameMode::Team);
    c.shrink_start_round = None;
    let mut st = GameState::sandbox(
        &ARENA,
        c,
        &[("a1", [1, 1], Some(0)), ("a2", [3, 1], Some(0)), ("b1", [5, 5], Some(1)), ("b2", [1, 5], Some(1))],
    );
    let mut inputs = acts(&[Action::Stay; 4]);
    inputs[0].team_message = Some("go left".into());
    st.step(&inputs).unwrap();
    assert_eq!(st.observe(1).team_messages.len(), 1);
    assert_eq!(st.observe(1).team_messages[0].text, "go left");
    assert!(st.observe(0).team_messages.is_empty());
    assert!(st.observe(2).team_messages.is_empty());
}

#[test]
fn fog_of_war_hides_far_objects() {
    let mut c = cfg();
    c.vision_radius = Some(1);
    let mut st = GameState::sandbox(&ARENA, c, &[("a", [1, 1], None), ("b", [5, 5], None)]);
    st.items.push(Item { position: [5, 1], kind: ItemKind::Shield });
    let obs = st.observe(0);
    assert!(obs.players[0].position.is_none());
    assert!(obs.map.items.is_empty());
    assert_eq!(obs.map.tiles[5].chars().nth(5), Some('?'));
    assert_eq!(obs.map.tiles[0].chars().nth(0), Some('#'));
}

#[test]
fn observation_hides_private_events_of_others() {
    let mut st = two([1, 1], [5, 5]);
    let bad = TurnInput {
        action: None,
        outcome: DecisionOutcome::Invalid { raw: "X".into(), reason: "unknown".into() },
        team_message: None,
    };
    st.step(&[bad, TurnInput::act(Action::Stay)]).unwrap();
    assert!(st.observe(0).visible_events.iter().any(|e| e.kind == "invalid_action"));
    assert!(!st.observe(1).visible_events.iter().any(|e| e.kind == "invalid_action"));
}

#[test]
fn input_count_checked() {
    let mut st = two([1, 1], [5, 5]);
    assert!(st.step(&acts(&[Action::Stay])).is_err());
}

/// Same seed + same action log => identical state, on generated maps with lots of bombs.
#[test]
fn deterministic_simulation() {
    fn run(seed: u64) -> (String, Option<MatchResult>) {
        let specs: Vec<PlayerSpec> = (0..4)
            .map(|i| PlayerSpec { id: format!("p{i}"), name: format!("P{i}"), team: None })
            .collect();
        let mut st = GameState::new("m", RulesConfig::for_mode(GameMode::Ffa), seed, &specs).unwrap();
        let mut x = seed;
        while !st.is_finished() {
            let inputs: Vec<TurnInput> = (0..4)
                .map(|_| {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    TurnInput::act([Action::Up, Action::Down, Action::Left, Action::Right, Action::Bomb, Action::Stay][(x >> 33) as usize % 6])
                })
                .collect();
            st.step(&inputs).unwrap();
        }
        (st.state_hash(), st.result.clone())
    }
    for seed in 0..10 {
        assert_eq!(run(seed), run(seed));
    }
    assert_ne!(run(1).0, run(2).0);
}

/// Invariants over many random matches: nobody walks through walls/bricks/bombs, players
/// never share a cell, active bomb counts match.
#[test]
fn invariants_hold_in_random_matches() {
    for seed in 0..30 {
        let specs: Vec<PlayerSpec> = (0..8)
            .map(|i| PlayerSpec { id: format!("p{i}"), name: format!("P{i}"), team: None })
            .collect();
        let mut c = RulesConfig::for_mode(GameMode::Ffa);
        c.item_drop_pct = 80;
        let mut st = GameState::new("m", c, seed, &specs).unwrap();
        let mut x = seed + 17;
        while !st.is_finished() {
            let inputs: Vec<TurnInput> = (0..8)
                .map(|_| {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    TurnInput::act(Action::ALL[(x >> 33) as usize % 7])
                })
                .collect();
            st.step(&inputs).unwrap();
            let alive: Vec<&Player> = st.players.iter().filter(|p| p.alive).collect();
            for p in &alive {
                assert_eq!(st.map.get(p.position), Tile::Floor, "seed {seed} round {}", st.round);
                assert_eq!(alive.iter().filter(|q| q.position == p.position).count(), 1);
            }
            for p in &st.players {
                let n = st.bombs.iter().filter(|b| b.owner == p.index).count() as u8;
                assert_eq!(n, p.active_bombs);
                assert!(p.active_bombs <= p.bomb_capacity);
            }
            for b in &st.bombs {
                assert!(b.fuse >= 1);
            }
        }
        assert!(st.round <= 120);
    }
}
