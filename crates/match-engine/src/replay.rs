//! Deterministic replay: re-simulates a match from its seed, config and input log.
//! No agent is called. The final state hashes must match the ones recorded live.

use crate::{build_lanes, combine_results, lane_frame, DecisionRecord, Frame, ReplayLog};
use game_core::MatchResult;

#[derive(Debug, PartialEq)]
pub enum ReplayError {
    Config(String),
    Step { round: usize, error: String },
    HashMismatch { lane: usize, expected: String, got: String },
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

pub struct Replay {
    pub frames: Vec<Frame>,
    pub result: MatchResult,
    pub hashes: Vec<String>,
    pub verified: bool,
}

/// Rebuilds all frames. `decisions` (optional) are re-attached to their rounds so a replay
/// shows the same latency / reasoning panels as the live broadcast.
pub fn replay(log: &ReplayLog, decisions: &[DecisionRecord]) -> Result<Replay, ReplayError> {
    let mut lanes = build_lanes(&log.match_id, log.seed, &log.config, &log.players)
        .map_err(|e| ReplayError::Config(e.to_string()))?;
    let frame = |lanes: &crate::Lanes, round: u32, finished: bool| Frame {
        match_id: log.match_id.clone(),
        round,
        max_rounds: log.config.max_rounds,
        mode: log.config.mode.as_str().to_string(),
        lanes: lanes.states.iter().map(|s| lane_frame(s, round)).collect(),
        decisions: decisions.iter().filter(|d| d.round == round && round > 0).cloned().collect(),
        finished,
    };
    let mut frames = vec![frame(&lanes, 0, false)];
    for (r, round_inputs) in log.inputs.iter().enumerate() {
        for (lane_idx, st) in lanes.states.iter_mut().enumerate() {
            if st.is_finished() {
                continue;
            }
            let inputs = round_inputs.get(lane_idx).cloned().unwrap_or_default();
            st.step(&inputs).map_err(|e| ReplayError::Step { round: r + 1, error: e.to_string() })?;
        }
        let finished = lanes.states.iter().all(|s| s.is_finished());
        frames.push(frame(&lanes, r as u32 + 1, finished));
    }
    let hashes: Vec<String> = lanes.states.iter().map(|s| s.state_hash()).collect();
    let verified = hashes == log.final_hashes;
    Ok(Replay { frames, result: combine_results(&log.config, &lanes), hashes, verified })
}

/// Like [`replay`] but fails if the re-simulation diverges from the recorded match.
pub fn verify(log: &ReplayLog) -> Result<(), ReplayError> {
    let r = replay(log, &[])?;
    for (i, (a, b)) in log.final_hashes.iter().zip(r.hashes.iter()).enumerate() {
        if a != b {
            return Err(ReplayError::HashMismatch { lane: i, expected: a.clone(), got: b.clone() });
        }
    }
    Ok(())
}
