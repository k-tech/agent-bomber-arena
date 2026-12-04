use agent_protocol::{DecideRequest, DecideResponse};
use async_trait::async_trait;
use game_core::{GameMode, RulesConfig};
use match_engine::*;
use std::sync::{Arc, Mutex};

struct Collect(Mutex<Vec<Frame>>);
#[async_trait]
impl FrameSink for Collect {
    async fn on_frame(&self, f: &Frame) {
        self.0.lock().unwrap().push(f.clone());
    }
}

struct Slow;
#[async_trait]
impl AgentAdapter for Slow {
    async fn decide(&self, _: DecideRequest) -> Result<DecideResponse, AdapterError> {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        Ok(DecideResponse { action: "UP".into(), ..Default::default() })
    }
}

struct Broken;
#[async_trait]
impl AgentAdapter for Broken {
    async fn decide(&self, _: DecideRequest) -> Result<DecideResponse, AdapterError> {
        Err(AdapterError::Http(500))
    }
}

struct BadJson;
#[async_trait]
impl AgentAdapter for BadJson {
    async fn decide(&self, _: DecideRequest) -> Result<DecideResponse, AdapterError> {
        Err(AdapterError::InvalidJson("expected value at line 1".into()))
    }
}

fn builtin(kind: &str, id: &str, seed: u64) -> Participant {
    Participant {
        player_id: id.into(),
        name: id.into(),
        team: None,
        adapter: Arc::new(BuiltinAdapter::new(kind, agent_seed(seed, id)).unwrap()),
    }
}

async fn run(setup: MatchSetup) -> (MatchOutcome, Vec<Frame>) {
    let sink = Collect(Mutex::new(Vec::new()));
    let runner = MatchRunner::new(setup).unwrap();
    let out = runner.run(&sink).await;
    (out, sink.0.into_inner().unwrap())
}

#[tokio::test]
async fn four_builtins_finish_and_replay_identically() {
    for seed in [1u64, 2, 3] {
        let setup = MatchSetup {
            match_id: format!("m{seed}"),
            seed,
            config: RulesConfig::for_mode(GameMode::Ffa),
            participants: vec![
                builtin("strategic", "p1", seed),
                builtin("survival", "p2", seed),
                builtin("random", "p3", seed),
                builtin("bomber", "p4", seed),
            ],
            min_round_ms: 0,
        };
        let (out, frames) = run(setup).await;
        assert!(!out.cancelled);
        assert_eq!(frames.len(), out.replay.inputs.len() + 1);
        assert!(frames.last().unwrap().finished);
        assert_eq!(out.result.ranking.len(), 4);
        // Replay re-creates exactly the same frames.
        let r = replay::replay(&out.replay, &[]).unwrap();
        assert!(r.verified);
        assert_eq!(r.result, out.result);
        for (a, b) in r.frames.iter().zip(frames.iter()) {
            assert_eq!(a.lanes, b.lanes);
        }
        // The log survives a JSON round trip (that is how it is stored).
        let json = serde_json::to_string(&out.replay).unwrap();
        let back: ReplayLog = serde_json::from_str(&json).unwrap();
        replay::verify(&back).unwrap();
    }
}

#[tokio::test]
async fn faulty_agents_do_not_break_the_match() {
    let mut cfg = RulesConfig::for_mode(GameMode::Ffa);
    cfg.decision_timeout_ms = 150;
    let setup = MatchSetup {
        match_id: "faults".into(),
        seed: 9,
        config: cfg,
        participants: vec![
            builtin("survival", "good", 9),
            Participant { player_id: "slow".into(), name: "slow".into(), team: None, adapter: Arc::new(Slow) },
            Participant { player_id: "broken".into(), name: "broken".into(), team: None, adapter: Arc::new(Broken) },
            Participant { player_id: "badjson".into(), name: "badjson".into(), team: None, adapter: Arc::new(BadJson) },
            builtin("glitch", "glitch", 9),
        ],
        min_round_ms: 0,
    };
    let started = std::time::Instant::now();
    let (out, frames) = run(setup).await;
    // Slow and broken forfeit after 5 consecutive failures; a slow agent never stalls a
    // round beyond the decision window.
    let slow = out.players.iter().find(|p| p.id == "slow").unwrap();
    assert_eq!(slow.death_cause.as_deref(), Some("forfeit"));
    let broken = out.players.iter().find(|p| p.id == "broken").unwrap();
    assert_eq!(broken.death_cause.as_deref(), Some("forfeit"));
    let bad = out.players.iter().find(|p| p.id == "badjson").unwrap();
    assert!(bad.stats.invalid_actions > 0);
    assert!(started.elapsed().as_secs() < 30);
    let first = &frames[1];
    let d = first.decisions.iter().find(|d| d.player_id == "slow").unwrap();
    assert_eq!(d.status, "timeout");
    assert!(d.latency_ms >= 150);
    let good = first.decisions.iter().find(|d| d.player_id == "good").unwrap();
    assert_eq!(good.status, "ok");
    assert!(good.latency_ms < 150);
    replay::verify(&out.replay).unwrap();
}

#[tokio::test]
async fn survival_mode_runs_one_lane_per_agent() {
    let mut cfg = RulesConfig::for_mode(GameMode::Survival);
    cfg.max_rounds = 80;
    let setup = MatchSetup {
        match_id: "surv".into(),
        seed: 5,
        config: cfg,
        participants: vec![builtin("survival", "a", 5), builtin("idle", "b", 5), builtin("bomber", "c", 5)],
        min_round_ms: 0,
    };
    let (out, frames) = run(setup).await;
    assert_eq!(frames[0].lanes.len(), 3);
    // Identical boards at start.
    assert_eq!(frames[0].lanes[0].tiles, frames[0].lanes[1].tiles);
    assert_eq!(out.result.reason, "longest_survival");
    let bomber = out.result.ranking.iter().find(|r| r.player_id == "c").unwrap();
    let surv = out.result.ranking.iter().find(|r| r.player_id == "a").unwrap();
    assert!(surv.rank <= bomber.rank);
    replay::verify(&out.replay).unwrap();
}

#[tokio::test]
async fn team_mode_runs() {
    let mut ps = vec![
        builtin("strategic", "a1", 4),
        builtin("survival", "a2", 4),
        builtin("strategic", "b1", 4),
        builtin("survival", "b2", 4),
    ];
    ps[0].team = Some(0);
    ps[1].team = Some(0);
    ps[2].team = Some(1);
    ps[3].team = Some(1);
    let setup = MatchSetup {
        match_id: "team".into(),
        seed: 4,
        config: RulesConfig::for_mode(GameMode::Team),
        participants: ps,
        min_round_ms: 0,
    };
    let (out, _) = run(setup).await;
    assert!(out.result.winning_team.is_some() || out.result.draw);
    replay::verify(&out.replay).unwrap();
}

#[tokio::test]
async fn cancel_stops_match() {
    let setup = MatchSetup {
        match_id: "c".into(),
        seed: 1,
        config: RulesConfig::for_mode(GameMode::Ffa),
        participants: vec![builtin("idle", "a", 1), builtin("idle", "b", 1)],
        min_round_ms: 20,
    };
    let runner = MatchRunner::new(setup).unwrap();
    let h = runner.cancel_handle();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        h.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let sink = Collect(Mutex::new(Vec::new()));
    let out = runner.run(&sink).await;
    assert!(out.cancelled);
    assert_eq!(out.result.reason, "cancelled");
}
