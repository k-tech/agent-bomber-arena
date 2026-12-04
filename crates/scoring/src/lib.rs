//! Ability metrics, composite score and Elo. Pure functions over match records so the same
//! numbers can be recomputed from history at any time. Formulas: docs/SCORING.md.

use serde::{Deserialize, Serialize};

/// One agent's participation in one finished match.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ParticipationRecord {
    pub match_id: String,
    pub mode: String,
    pub players: u32,
    pub rank: u32,
    pub win: bool,
    pub draw: bool,
    pub alive: bool,
    pub kills: u32,
    pub score: i32,
    pub survival_rounds: u32,
    pub match_rounds: u32,
    pub suicides: u32,
    pub bombs_placed: u32,
    pub effective_bombs: u32,
    pub items_collected: u32,
    pub bricks_destroyed: u32,
    pub near_misses: u32,
    pub blocked_moves: u32,
    pub failed_bombs: u32,
    pub moves: u32,
    pub bomb_deaths: u32,
    pub decisions: u32,
    pub valid_decisions: u32,
    pub timeouts: u32,
    pub errors: u32,
    pub invalid: u32,
    pub latency_sum_ms: u64,
    pub cost_usd: f64,
    pub tokens: u64,
}

impl ParticipationRecord {
    /// 0..100 placement score: 100 for first, 0 for last; survival lanes use survival time.
    pub fn placement_score(&self) -> f64 {
        if self.players <= 1 {
            return pct(self.survival_rounds as f64, self.match_rounds.max(1) as f64);
        }
        100.0 * (self.players - self.rank) as f64 / (self.players - 1) as f64
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub matches: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub win_rate: f64,
    pub kill_rate: f64,
    pub survival_rate: f64,
    pub avg_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub valid_action_rate: f64,
    pub timeout_rate: f64,
    pub self_elimination_rate: f64,
    pub item_efficiency: f64,
    pub avg_cost_usd: Option<f64>,
    pub avg_tokens: Option<f64>,
    pub scores: AbilityScores,
    pub confidence: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AbilityScores {
    pub win: f64,
    pub strategy: f64,
    pub spatial: f64,
    pub stability: f64,
    pub speed: f64,
    pub accuracy: f64,
    pub composite: f64,
    /// Composite points per US$ per match (only when cost is reported).
    pub cost_efficiency: Option<f64>,
}

pub const WEIGHTS: [(&str, f64); 6] =
    [("win", 0.35), ("strategy", 0.20), ("spatial", 0.15), ("stability", 0.10), ("speed", 0.10), ("accuracy", 0.10)];

fn pct(a: f64, b: f64) -> f64 {
    if b <= 0.0 {
        0.0
    } else {
        (100.0 * a / b).clamp(0.0, 100.0)
    }
}

fn ratio(a: f64, b: f64) -> f64 {
    if b <= 0.0 {
        0.0
    } else {
        a / b
    }
}

/// Speed score: saturates at 100 below `fast_ms`, 0 at the timeout, log-scaled in between.
pub fn speed_score(latency_ms: f64, fast_ms: f64, timeout_ms: f64) -> f64 {
    if latency_ms <= fast_ms {
        return 100.0;
    }
    if latency_ms >= timeout_ms {
        return 0.0;
    }
    100.0 * (1.0 - (latency_ms / fast_ms).ln() / (timeout_ms / fast_ms).ln())
}

pub fn percentile(sorted: &[u64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((p / 100.0) * (sorted.len() as f64 - 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)] as f64
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Aggregates participation records. `latencies` are all individual decision latencies
/// (for P95); `timeout_ms` is the decision window used for the speed score.
pub fn compute_metrics(records: &[ParticipationRecord], latencies: &[u64], timeout_ms: u64) -> Metrics {
    let n = records.len() as f64;
    if records.is_empty() {
        return Metrics { confidence: "none".into(), ..Default::default() };
    }
    let sum = |f: &dyn Fn(&ParticipationRecord) -> f64| records.iter().map(f).sum::<f64>();
    let wins = records.iter().filter(|r| r.win).count() as u32;
    let draws = records.iter().filter(|r| r.draw).count() as u32;
    let decisions = sum(&|r| r.decisions as f64);
    let valid = sum(&|r| r.valid_decisions as f64);
    let kills = sum(&|r| r.kills as f64);
    let suicides = sum(&|r| r.suicides as f64);
    let survival_rate = ratio(sum(&|r| r.survival_rounds as f64), sum(&|r| r.match_rounds as f64));
    let mut lat = latencies.to_vec();
    lat.sort();
    let avg_latency = ratio(sum(&|r| r.latency_sum_ms as f64), decisions);
    let p95 = percentile(&lat, 95.0);
    let valid_rate = ratio(valid, decisions);
    let failures = sum(&|r| (r.timeouts + r.errors + r.invalid) as f64);
    let items = sum(&|r| r.items_collected as f64);
    let bombs = sum(&|r| r.bombs_placed as f64);
    let effective = sum(&|r| r.effective_bombs as f64);
    let cost = sum(&|r| r.cost_usd);
    let tokens = sum(&|r| r.tokens as f64);

    // Win score: mean placement.
    let placements: Vec<f64> = records.iter().map(|r| r.placement_score()).collect();
    let win = placements.iter().sum::<f64>() / n;

    // Strategy: attack, bomb efficiency, resources, survival.
    let strategy = 0.30 * (kills / n * 50.0).min(100.0)
        + 0.25 * pct(effective, bombs)
        + 0.20 * (items / n * 12.5).min(100.0)
        + 0.25 * survival_rate * 100.0;

    // Spatial reasoning: no self-elimination, few blocked moves, threats survived.
    let blocked = sum(&|r| r.blocked_moves as f64);
    let moves = sum(&|r| r.moves as f64);
    let near = sum(&|r| r.near_misses as f64);
    let bomb_deaths = sum(&|r| r.bomb_deaths as f64);
    let threats = near + bomb_deaths;
    let escape_rate = if threats > 0.0 { near / threats } else { 1.0 };
    let spatial = 60.0 * (1.0 - (suicides / n).min(1.0))
        + 25.0 * (1.0 - ratio(blocked, moves + blocked))
        + 15.0 * escape_rate;

    // Stability: clean connection + consistent placements.
    let clean = 1.0 - ratio(failures, decisions).min(1.0);
    let consistency = if records.len() >= 2 {
        let mean = win;
        let var = placements.iter().map(|p| (p - mean).powi(2)).sum::<f64>() / (n - 1.0);
        100.0 - (var.sqrt() * 1.5).min(100.0)
    } else {
        70.0
    };
    let stability = 0.5 * clean * 100.0 + 0.5 * consistency;

    // Speed: saturating, gated by validity so fast garbage does not score.
    let blended = 0.5 * avg_latency + 0.5 * p95;
    let speed = speed_score(blended, 300.0, timeout_ms as f64) * valid_rate;

    // Accuracy: valid responses and actions that actually did something.
    let failed_bombs = sum(&|r| r.failed_bombs as f64);
    let effective_actions = 1.0 - ratio(blocked + failed_bombs, decisions).min(1.0);
    let accuracy = 70.0 * valid_rate + 30.0 * effective_actions;

    let composite = WEIGHTS[0].1 * win
        + WEIGHTS[1].1 * strategy
        + WEIGHTS[2].1 * spatial
        + WEIGHTS[3].1 * stability
        + WEIGHTS[4].1 * speed
        + WEIGHTS[5].1 * accuracy;
    let avg_cost = if cost > 0.0 { Some(cost / n) } else { None };

    Metrics {
        matches: records.len() as u32,
        wins,
        draws,
        losses: records.len() as u32 - wins - draws,
        win_rate: round1(pct(wins as f64, n)),
        kill_rate: (kills / n * 100.0).round() / 100.0,
        survival_rate: round1(survival_rate * 100.0),
        avg_latency_ms: round1(avg_latency),
        p95_latency_ms: p95,
        valid_action_rate: round1(valid_rate * 100.0),
        timeout_rate: round1(pct(sum(&|r| r.timeouts as f64), decisions)),
        self_elimination_rate: round1(pct(suicides, n)),
        item_efficiency: round1(ratio(items, n)),
        avg_cost_usd: avg_cost,
        avg_tokens: if tokens > 0.0 { Some((tokens / n).round()) } else { None },
        scores: AbilityScores {
            win: round1(win),
            strategy: round1(strategy),
            spatial: round1(spatial),
            stability: round1(stability),
            speed: round1(speed),
            accuracy: round1(accuracy),
            composite: round1(composite),
            cost_efficiency: avg_cost.map(|c| round1(composite / c.max(0.0001))),
        },
        confidence: match records.len() {
            0 => "none",
            1..=4 => "low",
            5..=19 => "medium",
            _ => "high",
        }
        .into(),
    }
}

pub const DEFAULT_RATING: f64 = 1200.0;

/// Multiplayer Elo: every pair of participants is a duel decided by final rank (tie = 0.5).
/// Pairs on the same team are skipped. `K` is spread over the number of opponents.
pub fn elo_update(ratings: &[f64], ranks: &[u32], teams: &[Option<u8>], k: f64) -> Vec<f64> {
    let n = ratings.len();
    let mut out = ratings.to_vec();
    for i in 0..n {
        let mut delta = 0.0;
        let mut opponents = 0;
        for j in 0..n {
            if i == j || (teams[i].is_some() && teams[i] == teams[j]) {
                continue;
            }
            opponents += 1;
            let expected = 1.0 / (1.0 + 10f64.powf((ratings[j] - ratings[i]) / 400.0));
            let actual = if ranks[i] < ranks[j] {
                1.0
            } else if ranks[i] == ranks[j] {
                0.5
            } else {
                0.0
            };
            delta += actual - expected;
        }
        if opponents > 0 {
            out[i] = ratings[i] + k / opponents as f64 * delta;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(rank: u32, players: u32) -> ParticipationRecord {
        ParticipationRecord {
            players,
            rank,
            win: rank == 1,
            decisions: 100,
            valid_decisions: 100,
            match_rounds: 100,
            survival_rounds: 100 - rank * 10,
            ..Default::default()
        }
    }

    #[test]
    fn speed_is_saturating() {
        assert_eq!(speed_score(50.0, 300.0, 5000.0), 100.0);
        assert_eq!(speed_score(5000.0, 300.0, 5000.0), 0.0);
        let mid = speed_score(1200.0, 300.0, 5000.0);
        assert!(mid > 0.0 && mid < 100.0);
    }

    #[test]
    fn fast_garbage_does_not_score() {
        let mut r = rec(4, 4);
        r.valid_decisions = 0;
        r.invalid = 100;
        let m = compute_metrics(&[r], &[1; 100], 5000);
        assert_eq!(m.scores.speed, 0.0);
        assert!(m.scores.accuracy <= 30.0);
    }

    #[test]
    fn winners_score_higher() {
        let a = compute_metrics(&[rec(1, 4), rec(1, 4)], &[100; 200], 5000);
        let b = compute_metrics(&[rec(4, 4), rec(3, 4)], &[100; 200], 5000);
        assert!(a.scores.composite > b.scores.composite);
        assert_eq!(a.win_rate, 100.0);
        assert_eq!(a.confidence, "low");
    }

    #[test]
    fn elo_zero_sum_and_direction() {
        let r = elo_update(&[1200.0, 1200.0, 1200.0, 1200.0], &[1, 2, 3, 4], &[None; 4], 32.0);
        assert!(r[0] > 1200.0 && r[3] < 1200.0);
        let total: f64 = r.iter().sum();
        assert!((total - 4800.0).abs() < 1e-6);
        let t = elo_update(&[1200.0; 4], &[1, 1, 3, 3], &[Some(0), Some(0), Some(1), Some(1)], 32.0);
        assert!((t[0] - t[1]).abs() < 1e-9 && t[0] > 1200.0);
    }

    #[test]
    fn placement() {
        assert_eq!(rec(1, 4).placement_score(), 100.0);
        assert_eq!(rec(4, 4).placement_score(), 0.0);
    }
}
