//! Post-match statistics, highlights and the battle report. Everything is derived from the
//! recorded events and decisions; nothing is invented.

use crate::db::DbResult;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeMap;

struct Ev {
    round: i64,
    kind: String,
    player: Option<String>,
    data: Value,
}

fn load_events(c: &Connection, id: &str) -> DbResult<Vec<Ev>> {
    let mut st = c.prepare(
        "SELECT round, event_type, player_id, payload FROM match_events WHERE match_id = ?1
         AND event_type IN ('player_killed','near_miss','player_damaged','item_collected','player_forfeited','player_quit','zone_shrunk','match_finished','bomb_exploded')
         ORDER BY round, lane, event_id",
    )?;
    let rows = st
        .query_map(params![id], |r| {
            let payload: String = r.get(3)?;
            let v: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
            Ok(Ev { round: r.get(0)?, kind: r.get(1)?, player: r.get(2)?, data: v.get("data").cloned().unwrap_or(Value::Null) })
        })?
        .collect::<DbResult<Vec<_>>>()?;
    Ok(rows)
}

fn latencies(c: &Connection, id: &str) -> DbResult<BTreeMap<String, Vec<u64>>> {
    let mut st = c.prepare("SELECT player_id, latency_ms FROM agent_decisions WHERE match_id = ?1")?;
    let mut out: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for row in st.query_map(params![id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (p, l) = row?;
        out.entry(p).or_default().push(l.max(0) as u64);
    }
    for v in out.values_mut() {
        v.sort();
    }
    Ok(out)
}

pub fn statistics(c: &Connection, id: &str, summary: &Value) -> DbResult<Value> {
    let events = load_events(c, id)?;
    let lats = latencies(c, id)?;
    let parts = summary["participants"].as_array().cloned().unwrap_or_default();
    let name_of = |pid: &str| -> String {
        parts
            .iter()
            .find(|p| p["player_id"] == pid)
            .and_then(|p| p["name"].as_str())
            .unwrap_or(pid)
            .to_string()
    };

    // Per-player table.
    let mut players = Vec::new();
    for p in &parts {
        let pid = p["player_id"].as_str().unwrap_or_default();
        let decisions = p["decisions"].as_i64().unwrap_or(0);
        let valid = p["valid_decisions"].as_i64().unwrap_or(0);
        let lat = lats.get(pid).cloned().unwrap_or_default();
        let stats = &p["stats"];
        players.push(json!({
            "player_id": pid,
            "agent_id": p["agent_id"],
            "name": p["name"],
            "rank": p["rank"],
            "team": p["team"],
            "kills": p["kills"],
            "survival_rounds": p["survival_rounds"],
            "score": p["score"],
            "alive": p["alive"],
            "death_cause": p["death_cause"],
            "items_collected": stats["items_collected"],
            "bricks_destroyed": stats["bricks_destroyed"],
            "bombs_placed": stats["bombs_placed"],
            "near_misses": stats["near_misses"],
            "valid_action_rate": if decisions > 0 { (valid as f64 / decisions as f64 * 1000.0).round() / 10.0 } else { 0.0 },
            "avg_latency_ms": p["avg_latency_ms"],
            "p95_latency_ms": scoring::percentile(&lat, 95.0),
            "timeouts": p["timeouts"],
            "errors": p["errors"],
            "invalid": p["invalid"],
            "tokens": p["tokens"],
            "cost_usd": p["cost_usd"],
        }));
    }

    // Highlights.
    let mut highlights: Vec<Value> = Vec::new();
    let kills: Vec<&Ev> = events.iter().filter(|e| e.kind == "player_killed").collect();
    let mut kills_by_round: BTreeMap<(i64, String), u32> = BTreeMap::new();
    for k in &kills {
        if let Some(killer) = k.data["killer"].as_str() {
            *kills_by_round.entry((k.round, killer.to_string())).or_default() += 1;
        }
    }
    for ((round, killer), n) in &kills_by_round {
        if *n >= 2 {
            highlights.push(json!({"round": round, "type": "multi_kill", "player_id": killer,
                "text": format!("{} 一次爆炸击倒 {} 名对手！", name_of(killer), n)}));
        }
    }
    // Killing streak: 2+ kills by the same player within 15 rounds (different rounds).
    let mut by_killer: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for k in &kills {
        if let Some(killer) = k.data["killer"].as_str() {
            by_killer.entry(killer.to_string()).or_default().push(k.round);
        }
    }
    for (killer, rounds) in &by_killer {
        for w in rounds.windows(2) {
            if w[0] != w[1] && w[1] - w[0] <= 15 {
                highlights.push(json!({"round": w[1], "type": "streak", "player_id": killer,
                    "text": format!("{} 在 {} 回合内连续击杀！", name_of(killer), w[1] - w[0])}));
                break;
            }
        }
    }
    // Escapes from an opponent's blast (escaping one's own bomb is routine).
    let hostile = |e: &&Ev| {
        let me = e.player.clone().unwrap_or_default();
        e.data["owners"].as_array().map(|o| o.iter().any(|x| x.as_str() != Some(me.as_str()))).unwrap_or(false)
    };
    for e in events.iter().filter(|e| e.kind == "near_miss").filter(hostile).take(4) {
        let p = e.player.clone().unwrap_or_default();
        highlights.push(json!({"round": e.round, "type": "close_escape", "player_id": p,
            "text": format!("{} 在爆炸前一刻极限逃生。", name_of(&p))}));
    }
    for e in events.iter().filter(|e| e.kind == "player_damaged").take(3) {
        let p = e.player.clone().unwrap_or_default();
        highlights.push(json!({"round": e.round, "type": "shield_save", "player_id": p,
            "text": format!("{} 的护盾挡下了致命一击。", name_of(&p))}));
    }
    for k in &kills {
        let victim = k.player.clone().unwrap_or_default();
        let text = match (k.data["cause"].as_str(), k.data["killer"].as_str()) {
            (Some("bomb"), Some(killer)) => format!("{} 击败了 {}。", name_of(killer), name_of(&victim)),
            (Some("self_bomb"), _) => format!("{} 被自己的炸弹炸飞。", name_of(&victim)),
            (Some("team_bomb"), Some(killer)) => format!("{} 误伤了队友 {}。", name_of(killer), name_of(&victim)),
            (Some("zone"), _) => format!("{} 被缩圈吞没。", name_of(&victim)),
            _ => format!("{} 出局。", name_of(&victim)),
        };
        highlights.push(json!({"round": k.round, "type": "elimination", "player_id": victim, "text": text}));
    }
    for e in events.iter().filter(|e| e.kind == "player_forfeited" || e.kind == "player_quit") {
        let p = e.player.clone().unwrap_or_default();
        let text = if e.kind == "player_quit" {
            format!("{} 主动退赛。", name_of(&p))
        } else {
            format!("{} 连续超时/异常，判定弃权。", name_of(&p))
        };
        highlights.push(json!({"round": e.round, "type": "forfeit", "player_id": p, "text": text}));
    }
    if let Some(last) = kills.iter().rev().find(|k| k.data["killer"].is_string()) {
        let killer = last.data["killer"].as_str().unwrap_or_default();
        highlights.push(json!({"round": last.round, "type": "final_kill", "player_id": killer,
            "text": format!("终结一击：{} 击败 {}。", name_of(killer), name_of(last.player.as_deref().unwrap_or("")))}));
    }
    if let Some(best) = parts.iter().max_by_key(|p| p["survival_rounds"].as_i64().unwrap_or(0)) {
        highlights.push(json!({"round": best["survival_rounds"], "type": "longest_survival", "player_id": best["player_id"],
            "text": format!("最长生存：{}（{} 回合）。", best["name"].as_str().unwrap_or(""), best["survival_rounds"])}));
    }
    let riskiest = parts.iter().max_by_key(|p| {
        p["stats"]["near_misses"].as_i64().unwrap_or(0) + p["stats"]["shield_saves"].as_i64().unwrap_or(0)
    });
    if let Some(r) = riskiest {
        let n = r["stats"]["near_misses"].as_i64().unwrap_or(0) + r["stats"]["shield_saves"].as_i64().unwrap_or(0);
        if n > 0 {
            highlights.push(json!({"round": null, "type": "riskiest", "player_id": r["player_id"],
                "text": format!("最敢冒险：{}（{} 次险些被炸）。", r["name"].as_str().unwrap_or(""), n)}));
        }
    }
    highlights.sort_by_key(|h| h["round"].as_i64().unwrap_or(i64::MAX));

    let report = battle_report(summary, &players, &highlights);
    Ok(json!({ "players": players, "highlights": highlights, "report": report }))
}

fn mode_name(m: &str) -> &'static str {
    match m {
        "team" => "团队对抗",
        "survival" => "生存挑战",
        _ => "自由混战",
    }
}

fn battle_report(summary: &Value, players: &[Value], highlights: &[Value]) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "Agent Arena 比赛 #{:03} · {}\n\n",
        summary["number"].as_i64().unwrap_or(0),
        mode_name(summary["mode"].as_str().unwrap_or("ffa"))
    ));
    let champs: Vec<&Value> = players.iter().filter(|p| p["rank"] == 1).collect();
    if summary["status"] == "cancelled" {
        s.push_str("比赛已取消。\n");
    } else if summary["draw"].as_bool().unwrap_or(false) {
        let names: Vec<&str> = champs.iter().filter_map(|p| p["name"].as_str()).collect();
        s.push_str(&format!("结果：平局（{}）\n", names.join("、")));
    } else if let Some(team) = summary["winning_team"].as_i64() {
        let names: Vec<&str> = champs.iter().filter_map(|p| p["name"].as_str()).collect();
        s.push_str(&format!("冠军：队伍 {}（{}）\n", team + 1, names.join("、")));
    } else if let Some(c) = champs.first() {
        s.push_str(&format!("冠军：{}\n", c["name"].as_str().unwrap_or("")));
    }
    s.push_str("\n精彩时刻：\n");
    // Most important moments first, then shown in chronological order.
    let prio = |t: &str| match t {
        "final_kill" | "multi_kill" => 0,
        "elimination" | "streak" | "forfeit" => 1,
        "shield_save" | "close_escape" => 2,
        _ => 3,
    };
    let mut picked: Vec<&Value> = highlights.iter().filter(|h| h["round"].is_number() && h["type"] != "longest_survival").collect();
    picked.sort_by_key(|h| prio(h["type"].as_str().unwrap_or("")));
    picked.truncate(8);
    picked.sort_by_key(|h| h["round"].as_i64().unwrap_or(0));
    let n = picked.len();
    for h in picked {
        s.push_str(&format!("- 第 {} 回合：{}\n", h["round"], h["text"].as_str().unwrap_or("")));
    }
    if n == 0 {
        s.push_str("- 本场比赛没有击杀，双方稳扎稳打。\n");
    }
    let total_kills: i64 = players.iter().map(|p| p["kills"].as_i64().unwrap_or(0)).sum();
    s.push_str("\n数据：\n");
    s.push_str(&format!("- 总回合：{}\n", summary["final_round"]));
    s.push_str(&format!("- 总击杀：{total_kills}\n"));
    if let Some(c) = champs.first() {
        s.push_str(&format!("- 冠军存活：{} 回合\n", c["survival_rounds"]));
        s.push_str(&format!("- 冠军有效行动率：{}%\n", c["valid_action_rate"]));
        s.push_str(&format!("- 冠军平均决策耗时：{} ms\n", c["avg_latency_ms"]));
    }
    s
}
