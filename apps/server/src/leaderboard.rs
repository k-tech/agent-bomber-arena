//! Leaderboards and ability profiles, recomputed from the full match history.

use crate::db::DbResult;
use rusqlite::{params_from_iter, Connection};
use scoring::{compute_metrics, Metrics, ParticipationRecord};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub struct Filter {
    pub season: Option<i64>,
    pub mode: Option<String>,
    pub version_id: Option<String>,
    pub agent_id: Option<String>,
}

fn where_clause(f: &Filter) -> (String, Vec<String>) {
    let mut w = vec!["m.status = 'finished'".to_string()];
    let mut args = Vec::new();
    if let Some(s) = f.season {
        args.push(s.to_string());
        w.push(format!("m.season_id = ?{}", args.len()));
    }
    if let Some(m) = &f.mode {
        args.push(m.clone());
        w.push(format!("m.mode = ?{}", args.len()));
    }
    if let Some(v) = &f.version_id {
        args.push(v.clone());
        w.push(format!("p.agent_version_id = ?{}", args.len()));
    }
    if let Some(a) = &f.agent_id {
        args.push(a.clone());
        w.push(format!("p.agent_id = ?{}", args.len()));
    }
    (w.join(" AND "), args)
}

pub struct VersionStats {
    pub agent_id: String,
    pub records: Vec<ParticipationRecord>,
    pub latencies: Vec<u64>,
    pub timeout_ms: u64,
    pub last_match_at: i64,
    pub rules_version: String,
}

pub fn collect(c: &Connection, f: &Filter) -> DbResult<BTreeMap<String, VersionStats>> {
    let (w, args) = where_clause(f);
    let sql = format!(
        "SELECT p.agent_version_id, p.agent_id, m.id, m.mode, m.final_round, m.draw, m.config, m.finished_at, m.rules_version,
                (SELECT COUNT(*) FROM match_participants q WHERE q.match_id = m.id),
                p.final_rank, p.alive, p.kills, p.score, p.survival_rounds, p.stats, p.decisions, p.valid_decisions,
                p.timeouts, p.errors, p.invalid, p.latency_sum_ms, p.cost_usd, p.tokens, p.death_cause
         FROM match_participants p JOIN matches m ON m.id = p.match_id WHERE {w} ORDER BY m.finished_at"
    );
    let mut st = c.prepare(&sql)?;
    let mut out: BTreeMap<String, VersionStats> = BTreeMap::new();
    let mut rows = st.query(params_from_iter(args.iter()))?;
    while let Some(r) = rows.next()? {
        let vid: String = r.get(0)?;
        let cfg: Value = serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or(Value::Null);
        let stats: Value = r.get::<_, Option<String>>(15)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        let g = |k: &str| stats[k].as_u64().unwrap_or(0) as u32;
        let mode: String = r.get(3)?;
        let n_players: i64 = r.get(9)?;
        let rank: Option<i64> = r.get(10)?;
        let draw = r.get::<_, i64>(5)? != 0;
        let rank = rank.unwrap_or(n_players) as u32;
        let death: Option<String> = r.get(24)?;
        let rec = ParticipationRecord {
            match_id: r.get(2)?,
            mode: mode.clone(),
            players: if mode == "survival" { 1 } else { n_players as u32 },
            rank,
            win: rank == 1 && !draw,
            draw: rank == 1 && draw,
            alive: r.get::<_, i64>(11)? != 0,
            kills: r.get::<_, i64>(12)? as u32,
            score: r.get::<_, i64>(13)? as i32,
            survival_rounds: r.get::<_, i64>(14)? as u32,
            match_rounds: r.get::<_, i64>(4)?.max(1) as u32,
            suicides: g("suicides"),
            bombs_placed: g("bombs_placed"),
            effective_bombs: g("effective_bombs"),
            items_collected: g("items_collected"),
            bricks_destroyed: g("bricks_destroyed"),
            near_misses: g("near_misses"),
            blocked_moves: g("blocked_moves"),
            failed_bombs: g("failed_bombs"),
            moves: g("moves"),
            bomb_deaths: matches!(death.as_deref(), Some("bomb") | Some("self_bomb") | Some("team_bomb")) as u32,
            decisions: r.get::<_, i64>(16)? as u32,
            valid_decisions: r.get::<_, i64>(17)? as u32,
            timeouts: r.get::<_, i64>(18)? as u32,
            errors: r.get::<_, i64>(19)? as u32,
            invalid: r.get::<_, i64>(20)? as u32,
            latency_sum_ms: r.get::<_, i64>(21)?.max(0) as u64,
            cost_usd: r.get(22)?,
            tokens: r.get::<_, i64>(23)?.max(0) as u64,
        };
        // Survival lanes: placement among lanes is the rank; players=1 is used only for the
        // placement score fallback when there was a single lane.
        let rec = if mode == "survival" && n_players > 1 { ParticipationRecord { players: n_players as u32, ..rec } } else { rec };
        let e = out.entry(vid).or_insert_with(|| VersionStats {
            agent_id: r.get(1).unwrap_or_default(),
            records: Vec::new(),
            latencies: Vec::new(),
            timeout_ms: 5000,
            last_match_at: 0,
            rules_version: String::new(),
        });
        e.timeout_ms = cfg["decision_timeout_ms"].as_u64().unwrap_or(5000);
        e.last_match_at = r.get::<_, Option<i64>>(7)?.unwrap_or(0);
        e.rules_version = r.get(8)?;
        e.records.push(rec);
    }
    drop(rows);
    // Individual latencies for P95.
    let sql = format!(
        "SELECT d.agent_version_id, d.latency_ms FROM agent_decisions d
         JOIN matches m ON m.id = d.match_id JOIN match_participants p ON p.match_id = d.match_id AND p.player_id = d.player_id
         WHERE {w}"
    );
    let mut st = c.prepare(&sql)?;
    let mut rows = st.query(params_from_iter(args.iter()))?;
    while let Some(r) = rows.next()? {
        let vid: String = r.get(0)?;
        if let Some(e) = out.get_mut(&vid) {
            e.latencies.push(r.get::<_, i64>(1)?.max(0) as u64);
        }
    }
    Ok(out)
}

pub fn metrics_of(v: &VersionStats) -> Metrics {
    compute_metrics(&v.records, &v.latencies, v.timeout_ms)
}

pub fn leaderboard(c: &Connection, season: Option<i64>, mode: Option<String>, sort: &str, all_versions: bool) -> DbResult<Value> {
    let season_id = match season {
        Some(s) => s,
        None => crate::db::active_season(c)?,
    };
    let filter = Filter { season: Some(season_id), mode: mode.clone(), version_id: None, agent_id: None };
    let stats = collect(c, &filter)?;
    let mut rows = Vec::new();
    for (vid, vs) in &stats {
        let info: Option<(String, String, Option<String>, Option<String>, Option<String>, String, Option<String>, String, bool)> = c
            .query_row(
                "SELECT a.name, a.developer, a.avatar, a.color, a.model, COALESCE(v.version, a.current_version), a.current_version_id, a.kind, a.official
                 FROM agents a LEFT JOIN agent_versions v ON v.id = ?1 WHERE a.id = ?2",
                rusqlite::params![vid, vs.agent_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get::<_, i64>(8)? != 0)),
            )
            .ok();
        let Some((name, developer, avatar, color, model, version, current, kind, official)) = info else { continue };
        let is_current = current.as_deref() == Some(vid.as_str());
        if !all_versions && !is_current {
            continue;
        }
        let rating: Option<(f64, i64)> = c
            .query_row(
                "SELECT rating, matches_played FROM agent_ratings WHERE agent_version_id = ?1 AND season_id = ?2",
                rusqlite::params![vid, season_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let m = metrics_of(vs);
        rows.push(json!({
            "agent_id": vs.agent_id,
            "agent_version_id": vid,
            "name": name, "developer": developer, "avatar": avatar, "color": color, "model": model,
            "version": version, "current": is_current, "kind": kind, "official": official,
            "rating": rating.map(|r| (r.0 * 10.0).round() / 10.0).unwrap_or(scoring::DEFAULT_RATING),
            "rated_matches": rating.map(|r| r.1).unwrap_or(0),
            "metrics": m,
            "last_match_at": vs.last_match_at,
            "rules_version": vs.rules_version,
        }));
    }
    let key = |v: &Value| -> f64 {
        let m = &v["metrics"];
        match sort {
            "rating" => v["rating"].as_f64().unwrap_or(0.0),
            "win_rate" | "team" => m["win_rate"].as_f64().unwrap_or(0.0) * 1000.0 + m["matches"].as_f64().unwrap_or(0.0),
            "speed" => m["scores"]["speed"].as_f64().unwrap_or(0.0) * 1e6 - m["avg_latency_ms"].as_f64().unwrap_or(0.0),
            "strategy" => m["scores"]["strategy"].as_f64().unwrap_or(0.0),
            "stability" => m["scores"]["stability"].as_f64().unwrap_or(0.0),
            "cost" => m["scores"]["cost_efficiency"].as_f64().unwrap_or(-1.0),
            _ => m["scores"]["composite"].as_f64().unwrap_or(0.0),
        }
    };
    rows.sort_by(|a, b| key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal));
    for (i, r) in rows.iter_mut().enumerate() {
        r["position"] = json!(i + 1);
    }
    let season_name: String = c
        .query_row("SELECT name FROM seasons WHERE id = ?1", [season_id], |r| r.get(0))
        .unwrap_or_else(|_| format!("Season {season_id}"));
    Ok(json!({
        "season": {"id": season_id, "name": season_name},
        "mode": mode,
        "sort": sort,
        "weights": scoring::WEIGHTS.iter().map(|(k, w)| json!({"key": k, "weight": w})).collect::<Vec<_>>(),
        "rows": rows,
    }))
}
