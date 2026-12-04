use builtin_agents::create;
use game_core::*;

fn zone_state(rows: &[&str], me: [i32; 2], round: u32, next: u32, min: [i32; 2], max: [i32; 2]) -> GameState {
    let mut c = RulesConfig::for_mode(GameMode::Survival);
    c.shrink_start_round = Some(next);
    let mut st = GameState::sandbox(rows, c, &[("me", me, None)]);
    st.round = round;
    st.zone.safe_min = min;
    st.zone.safe_max = max;
    st.zone.next_shrink_round = Some(next);
    st
}

#[test]
fn moves_inward_before_zone_closes() {
    let rows = [
        "###############",
        "###############",
        "###############",
        "###############",
        "###############",
        "#####.....#####",
        "#####.#.#.#####",
        "#####.+.+.#####",
        "#####.#.#.#####",
        "#####.++..#####",
        "###############",
        "###############",
        "###############",
        "###############",
        "###############",
    ];
    for kind in ["survival", "strategic"] {
        let mut st = zone_state(&rows, [5, 5], 59, 62, [5, 5], [9, 9]);
        let mut brain = create(kind, 1).unwrap();
        for _ in 0..3 {
            let obs = st.observe(0);
            let r = brain.decide(&obs);
            eprintln!("{kind} round {} at {:?}: {} ({:?})", obs.round, obs.me.position, r.action, r.reasoning);
            let a = agent_protocol::Action::parse(&r.action).unwrap();
            st.step(&[TurnInput::act(a)]).unwrap();
        }
        assert!(st.players[0].alive, "{kind} died in the zone");
    }
}
