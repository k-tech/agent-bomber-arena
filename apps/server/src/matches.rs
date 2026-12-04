//! Match lifecycle: creation, scheduling, live broadcast, persistence and rating updates.

use crate::agent_http::{resolve_endpoint, HttpAdapter};
use crate::db::{self, now_ms, Db, DbResult};
use crate::AppState;
use agent_protocol::{DecideRequest, DecideResponse};
use async_trait::async_trait;
use game_core::{GameMode, RulesConfig};
use match_engine::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::broadcast;

pub struct LiveMatch {
    pub id: String,
    /// `(round, serialized {"type":"frame",...})`, in order (for late joiners / resync).
    pub frames: RwLock<Vec<(u32, Arc<str>)>>,
    pub tx: broadcast::Sender<(u32, Arc<str>)>,
    pub cancel: RwLock<Option<Arc<AtomicBool>>>,
    pub finished: AtomicBool,
}

#[derive(Deserialize, Debug, Clone)]
pub struct CreateEntry {
    pub agent_id: String,
    #[serde(default)]
    pub team: Option<u8>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct CreateMatch {
    #[serde(default = "default_mode")]
    pub mode: String,
    pub agents: Vec<CreateEntry>,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub config: Option<Value>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default = "default_true")]
    pub start: bool,
    /// Queue this many matches with consecutive seeds (benchmark series). Max 20.
    #[serde(default)]
    pub repeat: Option<u32>,
}

fn default_mode() -> String {
    "ffa".into()
}
fn default_true() -> bool {
    true
}

#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    NotFound(String),
    Conflict(String),
    Unauthorized,
    TooMany,
    Internal(String),
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        ApiError::Internal(e.to_string())
    }
}

pub fn random_seed() -> u64 {
    let u = uuid::Uuid::new_v4();
    let b = u.as_bytes();
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) & 0x0000_FFFF_FFFF_FFFF
}

/// Validates and stores new match(es). Returns the created match ids.
pub async fn create_matches(state: &Arc<AppState>, req: CreateMatch, idem: Option<String>) -> Result<Vec<String>, ApiError> {
    let mode = GameMode::parse(&req.mode).ok_or_else(|| ApiError::BadRequest("mode must be ffa, team or survival".into()))?;
    let overrides = req.config.clone().unwrap_or(Value::Null);
    let config = RulesConfig::from_overrides(mode, &overrides).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let n = req.agents.len();
    let min = if mode == GameMode::Survival { 1 } else { 2 };
    if n < min || n > config.max_players() {
        return Err(ApiError::BadRequest(format!("{mode:?} needs {min}..={} agents", config.max_players())));
    }
    let mut entries = req.agents.clone();
    if mode == GameMode::Team {
        for (i, e) in entries.iter_mut().enumerate() {
            if e.team.is_none() {
                e.team = Some((i % 2) as u8);
            }
        }
        let mut teams: Vec<u8> = entries.iter().filter_map(|e| e.team).collect();
        teams.sort();
        teams.dedup();
        if teams.len() < 2 {
            return Err(ApiError::BadRequest("team mode needs at least two teams".into()));
        }
    } else {
        for e in entries.iter_mut() {
            e.team = None;
        }
    }
    let repeat = req.repeat.unwrap_or(1).clamp(1, 20);
    let base_seed = req.seed.map(|s| s & 0x7FFF_FFFF_FFFF_FFFF).unwrap_or_else(random_seed);
    let title = req.title.clone().unwrap_or_default().chars().take(80).collect::<String>();
    let cfg_json = serde_json::to_string(&config).unwrap();

    let ids = state
        .db
        .call(move |c| -> DbResult<Result<(Vec<String>, bool), ApiError>> {
            if let Some(key) = &idem {
                let existing: Option<String> =
                    c.query_row("SELECT id FROM matches WHERE idempotency_key = ?1", params![key], |r| r.get(0)).optional()?;
                if let Some(id) = existing {
                    return Ok(Ok((vec![id], true)));
                }
            }
            let tx = c.transaction()?;
            let mut agents = Vec::new();
            for e in &entries {
                match db::get_agent(&tx, &e.agent_id)? {
                    Some(a) => agents.push(a),
                    None => return Ok(Err(ApiError::BadRequest(format!("unknown agent {}", e.agent_id)))),
                }
            }
            let season = db::active_season(&tx)?;
            let mut ids = Vec::new();
            for k in 0..repeat {
                let number: i64 = tx.query_row("SELECT COALESCE(MAX(number), 0) + 1 FROM matches", [], |r| r.get(0))?;
                let id = format!("match_{number:06}");
                let key = if k == 0 { idem.clone() } else { None };
                tx.execute(
                    "INSERT INTO matches (id, number, title, mode, status, seed, rules_version, max_rounds, config, season_id, created_at, idempotency_key)
                     VALUES (?1, ?2, ?3, ?4, 'created', ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        id,
                        number,
                        title,
                        mode.as_str(),
                        (base_seed + k as u64) as i64,
                        config.rules_version,
                        config.max_rounds,
                        cfg_json,
                        season,
                        now_ms(),
                        key
                    ],
                )?;
                for (slot, (e, a)) in entries.iter().zip(agents.iter()).enumerate() {
                    let version_id = db::ensure_version(&tx, a)?;
                    tx.execute(
                        "INSERT INTO match_participants (match_id, player_id, slot, agent_id, agent_version_id, team_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![id, format!("player_{:02}", slot + 1), slot as i64, a.id, version_id, e.team],
                    )?;
                }
                ids.push(id);
            }
            tx.commit()?;
            Ok(Ok((ids, false)))
        })
        .await??;
    let (ids, existed) = ids;
    if req.start && !existed {
        for id in &ids {
            start_match(state.clone(), id.clone()).await?;
        }
    }
    Ok(ids)
}

/// Moves a match to the queue and spawns its runner (bounded by the concurrency semaphore).
pub async fn start_match(state: Arc<AppState>, id: String) -> Result<(), ApiError> {
    let id2 = id.clone();
    let ok = state
        .db
        .call(move |c| {
            let n = c.execute("UPDATE matches SET status = 'queued' WHERE id = ?1 AND status = 'created'", params![id2])?;
            Ok(n == 1)
        })
        .await?;
    if !ok {
        return Err(ApiError::Conflict("match is not in the created state".into()));
    }
    let (tx, _) = broadcast::channel(512);
    let live = Arc::new(LiveMatch {
        id: id.clone(),
        frames: RwLock::new(Vec::new()),
        tx,
        cancel: RwLock::new(None),
        finished: AtomicBool::new(false),
    });
    state.live.write().unwrap().insert(id.clone(), live.clone());
    tokio::spawn(async move {
        let permit = state.slots.clone().acquire_owned().await.expect("semaphore");
        if let Err(e) = run_match(state.clone(), live.clone()).await {
            tracing::error!(match_id = %live.id, "match failed: {e:?}");
            let id = live.id.clone();
            let _ = state
                .db
                .call(move |c| c.execute("UPDATE matches SET status = 'aborted', finished_at = ?1 WHERE id = ?2", params![now_ms(), id]))
                .await;
            live.finished.store(true, Ordering::SeqCst);
            let _ = live.tx.send((u32::MAX, Arc::from(json!({"type": "end", "error": format!("{e:?}")}).to_string())));
        }
        drop(permit);
        // Keep the live entry briefly for late spectators, then serve from the database.
        let st = state.clone();
        let mid = live.id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(120)).await;
            st.live.write().unwrap().remove(&mid);
        });
    });
    Ok(())
}

/// Always-failing adapter for agents whose endpoint could not be validated: the match still
/// runs, the agent accumulates errors and forfeits under the normal rules.
struct Unreachable(String);
#[async_trait]
impl AgentAdapter for Unreachable {
    async fn decide(&self, _: DecideRequest) -> Result<DecideResponse, AdapterError> {
        Err(AdapterError::Transport(self.0.clone()))
    }
}

#[derive(Default, Clone)]
struct Acc {
    decisions: u32,
    valid: u32,
    timeouts: u32,
    errors: u32,
    invalid: u32,
    latency_sum: u64,
    cost: f64,
    tokens: u64,
}

struct PersistSink {
    db: Db,
    live: Arc<LiveMatch>,
    match_id: String,
    /// player_id -> (agent_id, version_id)
    who: HashMap<String, (String, String)>,
    acc: Mutex<HashMap<String, Acc>>,
}

#[async_trait]
impl FrameSink for PersistSink {
    async fn on_frame(&self, f: &Frame) {
        let msg: Arc<str> = Arc::from(json!({"type": "frame", "frame": f}).to_string());
        self.live.frames.write().unwrap().push((f.round, msg.clone()));
        let _ = self.live.tx.send((f.round, msg));
        {
            let mut acc = self.acc.lock().unwrap();
            for d in &f.decisions {
                let a = acc.entry(d.player_id.clone()).or_default();
                a.decisions += 1;
                a.latency_sum += d.latency_ms;
                match d.status.as_str() {
                    "ok" => a.valid += 1,
                    "timeout" => a.timeouts += 1,
                    "invalid" => a.invalid += 1,
                    _ => a.errors += 1,
                }
                if let Some(u) = &d.usage {
                    a.cost += u.cost_usd.unwrap_or(0.0).max(0.0);
                    a.tokens += u.input_tokens.unwrap_or(0) + u.output_tokens.unwrap_or(0);
                }
            }
        }
        let decisions = f.decisions.clone();
        let events: Vec<(usize, game_core::GameEvent)> = f
            .lanes
            .iter()
            .enumerate()
            .flat_map(|(li, l)| l.events.iter().cloned().map(move |e| (li, e)))
            .collect();
        let who = self.who.clone();
        let mid = self.match_id.clone();
        let res = self
            .db
            .call(move |c| {
                let tx = c.transaction()?;
                let now = now_ms();
                for d in &decisions {
                    let (agent, version) = who.get(&d.player_id).cloned().unwrap_or_default();
                    tx.execute(
                        "INSERT INTO agent_decisions (match_id, agent_id, agent_version_id, player_id, round, lane, request_time, response_time, latency_ms, action, raw_action, status, valid, timeout, error, reasoning, strategy, input_tokens, output_tokens, cost_usd)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
                        params![
                            mid, agent, version, d.player_id, d.round, d.lane as i64,
                            now - d.latency_ms as i64, now, d.latency_ms as i64, d.action, d.raw_action, d.status,
                            d.valid() as i64, (d.status == "timeout") as i64, d.error, d.reasoning, d.strategy,
                            d.usage.as_ref().and_then(|u| u.input_tokens).map(|x| x as i64),
                            d.usage.as_ref().and_then(|u| u.output_tokens).map(|x| x as i64),
                            d.usage.as_ref().and_then(|u| u.cost_usd)
                        ],
                    )?;
                }
                for (lane, e) in &events {
                    let payload = serde_json::to_string(e).unwrap();
                    tx.execute(
                        "INSERT INTO match_events (match_id, event_id, round, lane, event_type, player_id, payload, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![mid, e.event_id as i64, e.round, *lane as i64, e.kind.type_name(), e.player_id, payload, now],
                    )?;
                }
                tx.commit()
            })
            .await;
        if let Err(e) = res {
            tracing::error!("persist frame: {e}");
        }
    }
}

struct ParticipantInfo {
    player_id: String,
    agent: db::AgentRow,
    version_id: String,
    team: Option<u8>,
}

async fn run_match(state: Arc<AppState>, live: Arc<LiveMatch>) -> Result<(), ApiError> {
    let id = live.id.clone();
    let id2 = id.clone();
    let (seed, cfg_json, parts) = state
        .db
        .call(move |c| {
            let (seed, cfg): (i64, String) =
                c.query_row("SELECT seed, config FROM matches WHERE id = ?1", params![id2], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let mut st = c.prepare(
                "SELECT player_id, agent_id, agent_version_id, team_id FROM match_participants WHERE match_id = ?1 ORDER BY slot",
            )?;
            let rows: Vec<(String, String, String, Option<i64>)> =
                st.query_map(params![id2], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<DbResult<_>>()?;
            let mut parts = Vec::new();
            for (pid, aid, vid, team) in rows {
                let agent = db::get_agent(c, &aid)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
                parts.push(ParticipantInfo { player_id: pid, agent, version_id: vid, team: team.map(|t| t as u8) });
            }
            c.execute("UPDATE matches SET status = 'running', started_at = ?1 WHERE id = ?2", params![now_ms(), id2])?;
            Ok((seed as u64, cfg, parts))
        })
        .await?;
    let config: RulesConfig = serde_json::from_str(&cfg_json).map_err(|e| ApiError::Internal(e.to_string()))?;

    let mut participants = Vec::new();
    for p in &parts {
        let adapter: Arc<dyn AgentAdapter> = match p.agent.kind.as_str() {
            "builtin" => {
                let kind = p.agent.builtin_kind.clone().unwrap_or_default();
                match BuiltinAdapter::new(&kind, agent_seed(seed, &p.player_id)) {
                    Some(a) => Arc::new(a),
                    None => Arc::new(Unreachable(format!("unknown builtin {kind}"))),
                }
            }
            _ => {
                let ep = p.agent.endpoint.clone().unwrap_or_default();
                match resolve_endpoint(&ep, &state.cfg.policy).await {
                    Ok(r) => match HttpAdapter::new(&r, &p.agent.secret, config.decision_timeout_ms) {
                        Ok(a) => Arc::new(a),
                        Err(e) => Arc::new(Unreachable(e)),
                    },
                    Err(e) => Arc::new(Unreachable(format!("endpoint rejected: {e}"))),
                }
            }
        };
        participants.push(Participant { player_id: p.player_id.clone(), name: p.agent.name.clone(), team: p.team, adapter });
    }
    let setup = MatchSetup { match_id: id.clone(), seed, config: config.clone(), participants, min_round_ms: state.cfg.round_ms };
    let runner = MatchRunner::new(setup).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    *live.cancel.write().unwrap() = Some(runner.cancel_handle());
    let sink = PersistSink {
        db: state.db.clone(),
        live: live.clone(),
        match_id: id.clone(),
        who: parts.iter().map(|p| (p.player_id.clone(), (p.agent.id.clone(), p.version_id.clone()))).collect(),
        acc: Mutex::new(HashMap::new()),
    };
    let outcome = runner.run(&sink).await;
    let acc = sink.acc.lock().unwrap().clone();
    let verified = replay::verify(&outcome.replay).is_ok();
    finalize(&state, &id, &config, &parts, &outcome, &acc, verified).await?;
    live.finished.store(true, Ordering::SeqCst);
    let summary = match_summary(&state.db, &id).await?.unwrap_or(Value::Null);
    let _ = live.tx.send((u32::MAX, Arc::from(json!({"type": "end", "match": summary}).to_string())));
    Ok(())
}

async fn finalize(
    state: &Arc<AppState>,
    id: &str,
    config: &RulesConfig,
    parts: &[ParticipantInfo],
    out: &MatchOutcome,
    acc: &HashMap<String, Acc>,
    verified: bool,
) -> Result<(), ApiError> {
    let id = id.to_string();
    let result = out.result.clone();
    let players = out.players.clone();
    let replay_json = serde_json::to_string(&out.replay).unwrap();
    let result_json = serde_json::to_string(&result).unwrap();
    let cancelled = out.cancelled;
    let acc = acc.clone();
    let who: Vec<(String, String, String, Option<u8>)> =
        parts.iter().map(|p| (p.player_id.clone(), p.agent.id.clone(), p.version_id.clone(), p.team)).collect();
    let mode = config.mode;
    state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let winner_agent = result
                .winner
                .as_ref()
                .and_then(|w| who.iter().find(|x| &x.0 == w))
                .map(|x| x.1.clone());
            tx.execute(
                "UPDATE matches SET status = ?1, finished_at = ?2, winner_id = ?3, winning_team = ?4, draw = ?5, final_round = ?6, result = ?7, replay_log = ?8, replay_verified = ?9 WHERE id = ?10",
                params![
                    if cancelled { "cancelled" } else { "finished" },
                    now_ms(),
                    winner_agent,
                    result.winning_team,
                    result.draw as i64,
                    result.final_round,
                    result_json,
                    replay_json,
                    verified as i64,
                    id
                ],
            )?;
            for (pid, _, _, _) in &who {
                let Some(r) = result.ranking.iter().find(|r| &r.player_id == pid) else { continue };
                let p = players.iter().find(|p| &p.id == pid);
                let a = acc.get(pid).cloned().unwrap_or_default();
                tx.execute(
                    "UPDATE match_participants SET final_rank = ?1, kills = ?2, survival_rounds = ?3, score = ?4, alive = ?5, death_cause = ?6, stats = ?7,
                     decisions = ?8, valid_decisions = ?9, timeouts = ?10, errors = ?11, invalid = ?12, latency_sum_ms = ?13, cost_usd = ?14, tokens = ?15
                     WHERE match_id = ?16 AND player_id = ?17",
                    params![
                        r.rank, r.kills, r.survival_rounds, r.score, r.alive as i64,
                        r.death_cause.map(|d| serde_json::to_value(d).unwrap().as_str().unwrap().to_string()),
                        p.map(|p| serde_json::to_string(&p.stats).unwrap()),
                        a.decisions, a.valid, a.timeouts, a.errors, a.invalid, a.latency_sum as i64, a.cost, a.tokens as i64,
                        id, pid
                    ],
                )?;
            }
            if !cancelled {
                update_ratings(&tx, &id, mode, &result, &who)?;
            }
            tx.commit()
        })
        .await?;
    Ok(())
}

fn update_ratings(
    c: &Connection,
    match_id: &str,
    _mode: GameMode,
    result: &game_core::MatchResult,
    who: &[(String, String, String, Option<u8>)],
) -> DbResult<()> {
    let season: i64 = c.query_row("SELECT COALESCE(season_id, 1) FROM matches WHERE id = ?1", params![match_id], |r| r.get(0))?;
    let mut ratings = Vec::new();
    let mut ranks = Vec::new();
    let mut teams = Vec::new();
    for (pid, _, vid, team) in who {
        let r: Option<f64> = c
            .query_row("SELECT rating FROM agent_ratings WHERE agent_version_id = ?1 AND season_id = ?2", params![vid, season], |r| r.get(0))
            .optional()?;
        ratings.push(r.unwrap_or(scoring::DEFAULT_RATING));
        ranks.push(result.ranking.iter().find(|r| &r.player_id == pid).map(|r| r.rank).unwrap_or(99));
        teams.push(*team);
    }
    let updated = scoring::elo_update(&ratings, &ranks, &teams, 32.0);
    for (i, (_, aid, vid, _)) in who.iter().enumerate() {
        let (w, d) = if ranks[i] == 1 { if result.draw { (0, 1) } else { (1, 0) } } else { (0, 0) };
        let l = if ranks[i] == 1 { 0 } else { 1 };
        // Apply the delta (an agent may appear twice in one match).
        let delta = updated[i] - ratings[i];
        c.execute(
            "INSERT INTO agent_ratings (agent_version_id, agent_id, season_id, rating, wins, losses, draws, matches_played, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)
             ON CONFLICT(agent_version_id, season_id) DO UPDATE SET rating = rating + ?9, wins = wins + ?5, losses = losses + ?6, draws = draws + ?7,
             matches_played = matches_played + 1, updated_at = ?8",
            params![vid, aid, season, scoring::DEFAULT_RATING + delta, w, l, d, now_ms(), delta],
        )?;
    }
    Ok(())
}

pub async fn cancel_match(state: &Arc<AppState>, id: &str) -> Result<(), ApiError> {
    let live = state.live.read().unwrap().get(id).cloned();
    if let Some(l) = live {
        if let Some(c) = l.cancel.read().unwrap().as_ref() {
            c.store(true, Ordering::SeqCst);
            return Ok(());
        }
    }
    let id = id.to_string();
    let n = state
        .db
        .call(move |c| {
            c.execute(
                "UPDATE matches SET status = 'cancelled', finished_at = ?1 WHERE id = ?2 AND status IN ('created', 'queued')",
                params![now_ms(), id],
            )
        })
        .await?;
    if n == 0 {
        return Err(ApiError::Conflict("match cannot be cancelled in its current state".into()));
    }
    Ok(())
}

/// Summary JSON used by lists, detail pages and the WebSocket.
pub fn summary_of(c: &Connection, id: &str, with_config: bool) -> DbResult<Option<Value>> {
    let row = c
        .query_row(
            "SELECT id, number, title, mode, status, seed, rules_version, max_rounds, season_id, created_at, started_at, finished_at,
                    final_round, winner_id, winning_team, draw, replay_verified, config, result
             FROM matches WHERE id = ?1",
            params![id],
            |r| {
                Ok((
                    json!({
                        "id": r.get::<_, String>(0)?,
                        "number": r.get::<_, i64>(1)?,
                        "title": r.get::<_, String>(2)?,
                        "mode": r.get::<_, String>(3)?,
                        "status": r.get::<_, String>(4)?,
                        "seed": r.get::<_, i64>(5)?.to_string(),
                        "rules_version": r.get::<_, String>(6)?,
                        "max_rounds": r.get::<_, i64>(7)?,
                        "season_id": r.get::<_, Option<i64>>(8)?,
                        "created_at": r.get::<_, i64>(9)?,
                        "started_at": r.get::<_, Option<i64>>(10)?,
                        "finished_at": r.get::<_, Option<i64>>(11)?,
                        "final_round": r.get::<_, i64>(12)?,
                        "winner_id": r.get::<_, Option<String>>(13)?,
                        "winning_team": r.get::<_, Option<i64>>(14)?,
                        "draw": r.get::<_, i64>(15)? != 0,
                        "replay_verified": r.get::<_, Option<i64>>(16)?.map(|v| v != 0),
                    }),
                    r.get::<_, String>(17)?,
                    r.get::<_, Option<String>>(18)?,
                ))
            },
        )
        .optional()?;
    let Some((mut v, cfg, result)) = row else { return Ok(None) };
    let mut st = c.prepare(
        "SELECT p.player_id, p.slot, p.agent_id, p.agent_version_id, p.team_id, p.final_rank, p.kills, p.survival_rounds, p.score, p.alive,
                p.death_cause, a.name, a.developer, a.avatar, a.color, a.kind, a.model, v.version, p.decisions, p.valid_decisions, p.latency_sum_ms,
                p.timeouts, p.errors, p.invalid, p.cost_usd, p.tokens, p.stats
         FROM match_participants p JOIN agents a ON a.id = p.agent_id LEFT JOIN agent_versions v ON v.id = p.agent_version_id
         WHERE p.match_id = ?1 ORDER BY p.slot",
    )?;
    let parts: Vec<Value> = st
        .query_map(params![id], |r| {
            let decisions: i64 = r.get(18)?;
            let lat: i64 = r.get(20)?;
            Ok(json!({
                "player_id": r.get::<_, String>(0)?,
                "slot": r.get::<_, i64>(1)?,
                "agent_id": r.get::<_, String>(2)?,
                "agent_version_id": r.get::<_, String>(3)?,
                "team": r.get::<_, Option<i64>>(4)?,
                "rank": r.get::<_, Option<i64>>(5)?,
                "kills": r.get::<_, i64>(6)?,
                "survival_rounds": r.get::<_, i64>(7)?,
                "score": r.get::<_, i64>(8)?,
                "alive": r.get::<_, i64>(9)? != 0,
                "death_cause": r.get::<_, Option<String>>(10)?,
                "name": r.get::<_, String>(11)?,
                "developer": r.get::<_, String>(12)?,
                "avatar": r.get::<_, Option<String>>(13)?,
                "color": r.get::<_, Option<String>>(14)?,
                "kind": r.get::<_, String>(15)?,
                "model": r.get::<_, Option<String>>(16)?,
                "version": r.get::<_, Option<String>>(17)?,
                "decisions": decisions,
                "valid_decisions": r.get::<_, i64>(19)?,
                "avg_latency_ms": if decisions > 0 { (lat as f64 / decisions as f64 * 10.0).round() / 10.0 } else { 0.0 },
                "timeouts": r.get::<_, i64>(21)?,
                "errors": r.get::<_, i64>(22)?,
                "invalid": r.get::<_, i64>(23)?,
                "cost_usd": r.get::<_, f64>(24)?,
                "tokens": r.get::<_, i64>(25)?,
                "stats": r.get::<_, Option<String>>(26)?.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
            }))
        })?
        .collect::<DbResult<_>>()?;
    v["participants"] = Value::Array(parts);
    if with_config {
        v["config"] = serde_json::from_str(&cfg).unwrap_or(Value::Null);
        v["result"] = result.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or(Value::Null);
    }
    Ok(Some(v))
}

pub async fn match_summary(db: &Db, id: &str) -> Result<Option<Value>, ApiError> {
    let id = id.to_string();
    Ok(db.call(move |c| summary_of(c, &id, true)).await?)
}

#[derive(Serialize)]
pub struct ReplayPayload {
    pub r#match: Value,
    pub frames: Vec<Frame>,
    pub verified: bool,
}

/// Rebuilds a finished match by re-simulating its input log (no agent is called).
pub async fn load_replay(db: &Db, id: &str) -> Result<ReplayPayload, ApiError> {
    let id2 = id.to_string();
    let (summary, log, decisions) = db
        .call(move |c| {
            let summary = summary_of(c, &id2, true)?;
            let log: Option<String> = c
                .query_row("SELECT replay_log FROM matches WHERE id = ?1", params![id2], |r| r.get(0))
                .optional()?
                .flatten();
            let mut st = c.prepare(
                "SELECT round, lane, player_id, latency_ms, action, raw_action, status, error, reasoning, strategy, input_tokens, output_tokens, cost_usd
                 FROM agent_decisions WHERE match_id = ?1 ORDER BY round, lane, player_id",
            )?;
            let decisions: Vec<DecisionRecord> = st
                .query_map(params![id2], |r| {
                    let it: Option<i64> = r.get(10)?;
                    let ot: Option<i64> = r.get(11)?;
                    let cost: Option<f64> = r.get(12)?;
                    Ok(DecisionRecord {
                        round: r.get(0)?,
                        lane: r.get::<_, i64>(1)? as usize,
                        player_id: r.get(2)?,
                        latency_ms: r.get::<_, i64>(3)? as u64,
                        action: r.get(4)?,
                        raw_action: r.get(5)?,
                        status: r.get(6)?,
                        error: r.get(7)?,
                        reasoning: r.get(8)?,
                        strategy: r.get(9)?,
                        usage: if it.is_some() || ot.is_some() || cost.is_some() {
                            Some(agent_protocol::Usage { input_tokens: it.map(|x| x as u64), output_tokens: ot.map(|x| x as u64), cost_usd: cost })
                        } else {
                            None
                        },
                    })
                })?
                .collect::<DbResult<_>>()?;
            Ok((summary, log, decisions))
        })
        .await?;
    let summary = summary.ok_or_else(|| ApiError::NotFound("match not found".into()))?;
    let log = log.ok_or_else(|| ApiError::Conflict("match has no replay yet".into()))?;
    let log: ReplayLog = serde_json::from_str(&log).map_err(|e| ApiError::Internal(e.to_string()))?;
    let r = replay::replay(&log, &decisions).map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(ReplayPayload { r#match: summary, frames: r.frames, verified: r.verified })
}
