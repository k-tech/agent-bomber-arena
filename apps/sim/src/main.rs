//! Command-line simulator: runs matches between built-in agents, prints an ASCII board or
//! aggregate statistics, and can dump a replay log.
//!
//! arena-sim --agents strategic,survival,random,bomber --seed 1 --matches 20 [--mode ffa]
//!           [--ascii] [--replay-out replay.json] [--config '{"max_rounds":80}']

use async_trait::async_trait;
use game_core::{GameMode, RulesConfig};
use match_engine::*;
use std::collections::BTreeMap;
use std::sync::Arc;

struct Printer {
    ascii: bool,
}

#[async_trait]
impl FrameSink for Printer {
    async fn on_frame(&self, f: &Frame) {
        if !self.ascii {
            return;
        }
        for (li, lane) in f.lanes.iter().enumerate() {
            println!("--- round {} lane {} ---", f.round, li);
            let mut grid: Vec<Vec<char>> = lane.tiles.iter().map(|r| r.chars().collect()).collect();
            for it in &lane.items {
                grid[it.position[1] as usize][it.position[0] as usize] = '*';
            }
            for b in &lane.bombs {
                grid[b.position[1] as usize][b.position[0] as usize] = char::from_digit(b.fuse as u32 % 10, 10).unwrap();
            }
            for p in &lane.flames {
                grid[p[1] as usize][p[0] as usize] = 'x';
            }
            for (i, p) in lane.players.iter().enumerate() {
                if p.alive {
                    grid[p.position[1] as usize][p.position[0] as usize] = (b'A' + i as u8) as char;
                }
            }
            for row in grid {
                println!("{}", row.into_iter().collect::<String>());
            }
            for e in &lane.events {
                if !matches!(e.kind.type_name(), "player_moved" | "action_failed") {
                    println!("  [{}] {} {}", e.kind.type_name(), e.player_id.clone().unwrap_or_default(), serde_json::to_string(&e.kind).unwrap_or_default().chars().take(140).collect::<String>());
                }
            }
        }
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("arena-sim --agents a,b,c,d [--seed N] [--matches N] [--mode ffa|team|survival] [--ascii] [--replay-out FILE] [--config JSON]");
        println!("built-in agents: random survival strategic idle straight bomber glitch");
        return;
    }
    let agents: Vec<String> = arg(&args, "--agents")
        .unwrap_or_else(|| "strategic,survival,random,bomber".into())
        .split(',')
        .map(|s| s.trim().to_string())
        .collect();
    let seed: u64 = arg(&args, "--seed").and_then(|s| s.parse().ok()).unwrap_or(1);
    let matches: u64 = arg(&args, "--matches").and_then(|s| s.parse().ok()).unwrap_or(1);
    let mode = GameMode::parse(&arg(&args, "--mode").unwrap_or_else(|| "ffa".into())).expect("mode");
    let overrides: serde_json::Value = arg(&args, "--config").map(|s| serde_json::from_str(&s).expect("config json")).unwrap_or(serde_json::Value::Null);
    let config = RulesConfig::from_overrides(mode, &overrides).expect("config");
    let ascii = args.iter().any(|a| a == "--ascii");

    #[derive(Default)]
    struct Agg {
        wins: u32,
        draws: u32,
        kills: u32,
        suicides: u32,
        rank_sum: u32,
        survival: u32,
        items: u32,
    }
    let mut agg: BTreeMap<String, Agg> = BTreeMap::new();
    let mut rounds = 0;
    for m in 0..matches {
        let s = seed + m;
        let participants: Vec<Participant> = agents
            .iter()
            .enumerate()
            .map(|(i, kind)| {
                let id = format!("{}#{}", kind, i + 1);
                Participant {
                    player_id: id.clone(),
                    name: id.clone(),
                    team: if mode == GameMode::Team { Some((i % 2) as u8) } else { None },
                    adapter: Arc::new(BuiltinAdapter::new(kind, agent_seed(s, &id)).unwrap_or_else(|| panic!("unknown agent {kind}"))),
                }
            })
            .collect();
        let setup = MatchSetup { match_id: format!("sim-{s}"), seed: s, config: config.clone(), participants, min_round_ms: 0 };
        let out = MatchRunner::new(setup).expect("setup").run(&Printer { ascii }).await;
        replay::verify(&out.replay).expect("replay must be deterministic");
        rounds += out.result.final_round;
        if matches == 1 || ascii {
            println!("seed {s}: winner={:?} team={:?} draw={} reason={} round={}", out.result.winner, out.result.winning_team, out.result.draw, out.result.reason, out.result.final_round);
            for r in &out.result.ranking {
                println!("  #{} {:<14} kills={} score={} survived={} cause={:?}", r.rank, r.player_id, r.kills, r.score, r.survival_rounds, r.death_cause);
            }
        }
        if let Some(path) = arg(&args, "--replay-out") {
            std::fs::write(&path, serde_json::to_string_pretty(&out.replay).unwrap()).unwrap();
        }
        for r in &out.result.ranking {
            let a = agg.entry(r.player_id.clone()).or_default();
            a.rank_sum += r.rank;
            a.kills += r.kills;
            a.survival += r.survival_rounds;
            if r.rank == 1 {
                if out.result.draw { a.draws += 1 } else { a.wins += 1 }
            }
        }
        for p in &out.players {
            let a = agg.entry(p.id.clone()).or_default();
            a.suicides += p.stats.suicides;
            a.items += p.stats.items_collected;
        }
    }
    println!("\n{} match(es), avg {:.1} rounds, all replays verified", matches, rounds as f64 / matches as f64);
    println!("{:<16} {:>5} {:>5} {:>8} {:>6} {:>8} {:>9} {:>6}", "agent", "wins", "draws", "avgRank", "kills", "suicides", "avgSurv", "items");
    for (id, a) in &agg {
        println!(
            "{:<16} {:>5} {:>5} {:>8.2} {:>6} {:>8} {:>9.1} {:>6}",
            id, a.wins, a.draws, a.rank_sum as f64 / matches as f64, a.kills, a.suicides, a.survival as f64 / matches as f64, a.items
        );
    }
}
