//! Match orchestration: gathers decisions from all agents concurrently inside one decision
//! window, converts them into engine inputs, resolves the round and emits frames.
//! Transport-agnostic: anything implementing [`AgentAdapter`] can play.

use agent_protocol::{Action, DecideRequest, DecideResponse, Usage, PROTOCOL_VERSION};
use async_trait::async_trait;
use game_core::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod replay;

#[derive(Debug, Clone, PartialEq)]
pub enum AdapterError {
    Timeout,
    Http(u16),
    InvalidJson(String),
    Transport(String),
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdapterError::Timeout => write!(f, "timeout"),
            AdapterError::Http(c) => write!(f, "http status {c}"),
            AdapterError::InvalidJson(e) => write!(f, "invalid json: {e}"),
            AdapterError::Transport(e) => write!(f, "transport error: {e}"),
        }
    }
}

#[async_trait]
pub trait AgentAdapter: Send + Sync {
    /// Must return within `req.deadline_ms` or it will be cut off by the runner.
    async fn decide(&self, req: DecideRequest) -> Result<DecideResponse, AdapterError>;
}

/// Wraps an official in-process agent. It still only receives the `DecideRequest`.
pub struct BuiltinAdapter {
    brain: Mutex<Box<dyn builtin_agents::Brain>>,
}

impl BuiltinAdapter {
    pub fn new(kind: &str, seed: u64) -> Option<Self> {
        builtin_agents::create(kind, seed).map(|b| Self { brain: Mutex::new(b) })
    }
}

#[async_trait]
impl AgentAdapter for BuiltinAdapter {
    async fn decide(&self, req: DecideRequest) -> Result<DecideResponse, AdapterError> {
        let mut brain = self.brain.lock().unwrap();
        Ok(brain.decide(&req.observation))
    }
}

pub struct Participant {
    pub player_id: String,
    pub name: String,
    pub team: Option<u8>,
    pub adapter: Arc<dyn AgentAdapter>,
}

pub struct MatchSetup {
    pub match_id: String,
    pub seed: u64,
    pub config: RulesConfig,
    pub participants: Vec<Participant>,
    /// Minimum wall-clock duration of a round (pacing for live viewing). 0 = as fast as possible.
    pub min_round_ms: u64,
}

/// One agent's decision record for statistics (`agent_decisions`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DecisionRecord {
    pub round: u32,
    pub lane: usize,
    pub player_id: String,
    pub latency_ms: u64,
    /// Action applied by the engine.
    pub action: String,
    pub raw_action: Option<String>,
    /// `ok`, `timeout`, `invalid` or `error`.
    pub status: String,
    pub error: Option<String>,
    pub reasoning: Option<String>,
    pub strategy: Option<String>,
    pub usage: Option<Usage>,
}

impl DecisionRecord {
    pub fn valid(&self) -> bool {
        self.status == "ok"
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Frame {
    pub match_id: String,
    pub round: u32,
    pub max_rounds: u32,
    pub mode: String,
    pub lanes: Vec<BoardFrame>,
    pub decisions: Vec<DecisionRecord>,
    pub finished: bool,
}

/// Everything needed to replay a match without calling any agent.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReplayLog {
    pub protocol_version: String,
    pub match_id: String,
    pub seed: u64,
    pub config: RulesConfig,
    pub players: Vec<PlayerSpec>,
    /// `inputs[round - 1][lane][player_in_lane]`
    pub inputs: Vec<Vec<Vec<TurnInput>>>,
    pub final_hashes: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MatchOutcome {
    pub cancelled: bool,
    pub result: MatchResult,
    pub players: Vec<PlayerFrame>,
    pub replay: ReplayLog,
}

#[async_trait]
pub trait FrameSink: Send + Sync {
    async fn on_frame(&self, frame: &Frame);
}

pub struct Lanes {
    pub states: Vec<GameState>,
    /// lane -> participant indices
    pub members: Vec<Vec<usize>>,
}

/// Builds the lanes for a setup: survival runs one identical board per player.
pub fn build_lanes(match_id: &str, seed: u64, config: &RulesConfig, specs: &[PlayerSpec]) -> Result<Lanes, ConfigError> {
    if specs.len() < 2 && config.mode != GameMode::Survival {
        return Err(ConfigError::Invalid("at least 2 players are required".into()));
    }
    if specs.is_empty() || specs.len() > config.max_players() {
        return Err(ConfigError::Invalid(format!("player count must be within 1..={}", config.max_players())));
    }
    if config.mode == GameMode::Survival {
        let mut states = Vec::new();
        let mut members = Vec::new();
        for (i, s) in specs.iter().enumerate() {
            states.push(GameState::new(match_id, config.clone(), seed, std::slice::from_ref(s))?);
            members.push(vec![i]);
        }
        Ok(Lanes { states, members })
    } else {
        Ok(Lanes {
            states: vec![GameState::new(match_id, config.clone(), seed, specs)?],
            members: vec![(0..specs.len()).collect()],
        })
    }
}

/// Combined result over all lanes (identity for single-lane modes).
pub fn combine_results(config: &RulesConfig, lanes: &Lanes) -> MatchResult {
    if config.mode != GameMode::Survival {
        return lanes.states[0].result.clone().unwrap_or_else(|| MatchResult {
            winner: None,
            winning_team: None,
            draw: false,
            reason: "cancelled".into(),
            final_round: lanes.states[0].round,
            ranking: lanes.states[0].compute_ranking(),
        });
    }
    let mut entries: Vec<RankEntry> = lanes
        .states
        .iter()
        .map(|st| {
            let mut e = st.rank_entry(0, 0);
            e.rank = 0;
            e
        })
        .collect();
    let key = |e: &RankEntry| (e.survival_rounds, e.alive, e.score);
    let keys: Vec<_> = entries.iter().map(key).collect();
    for e in entries.iter_mut() {
        let k = key(e);
        e.rank = 1 + keys.iter().filter(|o| **o > k).count() as u32;
    }
    entries.sort_by_key(|e| e.rank);
    let rank1: Vec<&RankEntry> = entries.iter().filter(|e| e.rank == 1).collect();
    let final_round = lanes.states.iter().map(|s| s.round).max().unwrap_or(0);
    MatchResult {
        winner: if rank1.len() == 1 { Some(rank1[0].player_id.clone()) } else { None },
        winning_team: None,
        draw: rank1.len() > 1,
        reason: "longest_survival".into(),
        final_round,
        ranking: entries,
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n).collect();
        t.push('…');
        t
    }
}

/// Converts an adapter reply into an engine input plus a decision record.
pub fn interpret(
    reply: Result<DecideResponse, AdapterError>,
    config: &RulesConfig,
) -> (TurnInput, String, Option<String>, String, Option<String>, Option<DecideResponse>) {
    let default = config.default_action;
    match reply {
        Ok(resp) => match Action::parse(&resp.action) {
            Some(a) => (
                TurnInput { action: Some(a), outcome: DecisionOutcome::Ok, team_message: resp.team_message.clone() },
                a.as_str().to_string(),
                Some(resp.action.clone()),
                "ok".into(),
                None,
                Some(resp),
            ),
            None => {
                let raw = truncate(&resp.action, 60);
                (
                    TurnInput {
                        action: None,
                        outcome: DecisionOutcome::Invalid { raw: raw.clone(), reason: "unknown action".into() },
                        team_message: None,
                    },
                    default.as_str().to_string(),
                    Some(raw),
                    "invalid".into(),
                    Some("unknown action".into()),
                    Some(resp),
                )
            }
        },
        Err(AdapterError::Timeout) => (
            TurnInput { action: None, outcome: DecisionOutcome::Timeout, team_message: None },
            default.as_str().to_string(),
            None,
            "timeout".into(),
            Some("timeout".into()),
            None,
        ),
        Err(AdapterError::InvalidJson(e)) => {
            let e = truncate(&e, 120);
            (
                TurnInput {
                    action: None,
                    outcome: DecisionOutcome::Invalid { raw: String::new(), reason: format!("invalid json: {e}") },
                    team_message: None,
                },
                default.as_str().to_string(),
                None,
                "invalid".into(),
                Some(format!("invalid json: {e}")),
                None,
            )
        }
        Err(other) => {
            let e = truncate(&other.to_string(), 200);
            (
                TurnInput { action: None, outcome: DecisionOutcome::Error { error: e.clone() }, team_message: None },
                default.as_str().to_string(),
                None,
                "error".into(),
                Some(e),
                None,
            )
        }
    }
}

pub struct MatchRunner {
    setup: MatchSetup,
    lanes: Lanes,
    specs: Vec<PlayerSpec>,
    cancel: Arc<AtomicBool>,
}

impl MatchRunner {
    pub fn new(setup: MatchSetup) -> Result<Self, ConfigError> {
        let specs: Vec<PlayerSpec> = setup
            .participants
            .iter()
            .map(|p| PlayerSpec { id: p.player_id.clone(), name: p.name.clone(), team: p.team })
            .collect();
        let lanes = build_lanes(&setup.match_id, setup.seed, &setup.config, &specs)?;
        Ok(Self { setup, lanes, specs, cancel: Arc::new(AtomicBool::new(false)) })
    }

    pub fn cancel_handle(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn frame(&self, decisions: Vec<DecisionRecord>) -> Frame {
        let round = self.lanes.states.iter().map(|s| s.round).max().unwrap_or(0);
        Frame {
            match_id: self.setup.match_id.clone(),
            round,
            max_rounds: self.setup.config.max_rounds,
            mode: self.setup.config.mode.as_str().to_string(),
            lanes: self.lanes.states.iter().map(|s| lane_frame(s, round)).collect(),
            decisions,
            finished: self.lanes.states.iter().all(|s| s.is_finished()),
        }
    }

    pub async fn run(mut self, sink: &dyn FrameSink) -> MatchOutcome {
        let cfg = self.setup.config.clone();
        let timeout = Duration::from_millis(cfg.decision_timeout_ms);
        let mut inputs_log: Vec<Vec<Vec<TurnInput>>> = Vec::new();
        sink.on_frame(&self.frame(Vec::new())).await;
        let mut cancelled = false;

        while !self.lanes.states.iter().all(|s| s.is_finished()) {
            if self.cancel.load(Ordering::SeqCst) {
                cancelled = true;
                break;
            }
            let round_start = Instant::now();
            // Build every request first, then fire them together: same observation moment,
            // same deadline, independent timers.
            let mut calls = Vec::new();
            for (lane_idx, st) in self.lanes.states.iter().enumerate() {
                if st.is_finished() {
                    continue;
                }
                for (slot, &pi) in self.lanes.members[lane_idx].iter().enumerate() {
                    if !st.players[slot].alive {
                        continue;
                    }
                    let p = &self.setup.participants[pi];
                    let req = DecideRequest {
                        protocol_version: PROTOCOL_VERSION.to_string(),
                        request_id: format!("{}:{}:{}", self.setup.match_id, p.player_id, st.round + 1),
                        match_id: self.setup.match_id.clone(),
                        round: st.round + 1,
                        player_id: p.player_id.clone(),
                        deadline_ms: cfg.decision_timeout_ms,
                        observation: st.observe(slot),
                    };
                    let adapter = p.adapter.clone();
                    calls.push(async move {
                        let t0 = Instant::now();
                        let res = match tokio::time::timeout(timeout, adapter.decide(req)).await {
                            Ok(r) => r,
                            Err(_) => Err(AdapterError::Timeout),
                        };
                        (lane_idx, slot, res, t0.elapsed().as_millis() as u64)
                    });
                }
            }
            let replies = futures::future::join_all(calls).await;

            let mut round_inputs: Vec<Vec<TurnInput>> =
                self.lanes.states.iter().map(|s| vec![TurnInput::act(cfg.default_action); s.players.len()]).collect();
            let mut decisions = Vec::new();
            for (lane_idx, slot, res, latency) in replies {
                let st = &self.lanes.states[lane_idx];
                let (input, applied, raw, status, error, resp) = interpret(res, &cfg);
                let latency = if status == "timeout" { cfg.decision_timeout_ms.max(latency) } else { latency };
                decisions.push(DecisionRecord {
                    round: st.round + 1,
                    lane: lane_idx,
                    player_id: st.players[slot].id.clone(),
                    latency_ms: latency,
                    action: applied,
                    raw_action: raw,
                    status,
                    error,
                    reasoning: resp.as_ref().and_then(|r| r.reasoning.as_deref()).map(|r| truncate(r, 200)),
                    strategy: resp
                        .as_ref()
                        .and_then(|r| r.metadata.as_ref())
                        .and_then(|m| m.get("strategy"))
                        .and_then(|s| s.as_str())
                        .map(|s| truncate(s, 40)),
                    usage: resp.and_then(|r| r.usage),
                });
                round_inputs[lane_idx][slot] = input;
            }
            for (lane_idx, st) in self.lanes.states.iter_mut().enumerate() {
                if !st.is_finished() {
                    st.step(&round_inputs[lane_idx]).expect("inputs sized per lane");
                } else {
                    round_inputs[lane_idx].clear();
                }
            }
            inputs_log.push(round_inputs);
            decisions.sort_by(|a, b| (a.lane, &a.player_id).cmp(&(b.lane, &b.player_id)));
            sink.on_frame(&self.frame(decisions)).await;

            let elapsed = round_start.elapsed();
            let min = Duration::from_millis(self.setup.min_round_ms);
            if elapsed < min && !self.lanes.states.iter().all(|s| s.is_finished()) {
                tokio::time::sleep(min - elapsed).await;
            }
        }

        let result = combine_results(&cfg, &self.lanes);
        let mut players: Vec<PlayerFrame> = Vec::new();
        for (lane_idx, st) in self.lanes.states.iter().enumerate() {
            let bf = st.board_frame();
            for (slot, _) in self.lanes.members[lane_idx].iter().enumerate() {
                players.push(bf.players[slot].clone());
            }
        }
        MatchOutcome {
            cancelled,
            result,
            players,
            replay: ReplayLog {
                protocol_version: PROTOCOL_VERSION.to_string(),
                match_id: self.setup.match_id.clone(),
                seed: self.setup.seed,
                config: cfg,
                players: self.specs.clone(),
                inputs: inputs_log,
                final_hashes: self.lanes.states.iter().map(|s| s.state_hash()).collect(),
            },
        }
    }
}

/// Deterministic seed for an agent's private RNG (built-ins only).
pub fn agent_seed(match_seed: u64, player_id: &str) -> u64 {
    let mut h: u64 = match_seed ^ 0xcbf2_9ce4_8422_2325;
    for b in player_id.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// A lane's board for match round `round`. A survival lane that already finished keeps its
/// final board but carries no events or flames, so viewers do not replay them every frame.
pub fn lane_frame(state: &GameState, round: u32) -> BoardFrame {
    let mut bf = state.board_frame();
    if bf.round < round {
        bf.events.clear();
        bf.flames.clear();
    }
    bf
}
