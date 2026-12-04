//! REST API (see docs/API.md).

use crate::agent_http::{resolve_endpoint, HttpAdapter};
use crate::db::{self, now_ms, AgentRow, DbResult};
use crate::matches::{self, ApiError, CreateMatch};
use crate::{leaderboard, report, AppState};
use agent_protocol::{Action, DecideRequest, PROTOCOL_VERSION};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use game_core::{GameMode, GameState, PlayerSpec, RulesConfig, RULES_VERSION};
use match_engine::{AgentAdapter, BuiltinAdapter};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub type ApiResult = Result<Response, ApiError>;

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (code, msg) = match self {
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            ApiError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            ApiError::Conflict(m) => (StatusCode::CONFLICT, m),
            ApiError::Unauthorized => (StatusCode::UNAUTHORIZED, "admin token required".into()),
            ApiError::TooMany => (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded".into()),
            ApiError::Internal(m) => {
                tracing::error!("internal error: {m}");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
            }
        };
        (code, Json(json!({ "error": msg }))).into_response()
    }
}

fn ok(v: Value) -> ApiResult {
    Ok(Json(v).into_response())
}

fn is_admin(state: &AppState, headers: &HeaderMap) -> bool {
    match &state.cfg.admin_token {
        None => true,
        Some(t) => headers
            .get("authorization")
            .and_then(|h| h.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "))
            .map(|h| constant_eq(h.trim(), t))
            .unwrap_or(false),
    }
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    if is_admin(state, headers) {
        Ok(())
    } else {
        Err(ApiError::Unauthorized)
    }
}

// --- meta -------------------------------------------------------------------------------

pub async fn health() -> Json<Value> {
    Json(json!({"ok": true, "time": now_ms()}))
}

pub async fn meta(State(state): State<Arc<AppState>>) -> Json<Value> {
    let builtins: Vec<Value> = builtin_agents::BUILTINS
        .iter()
        .map(|b| json!({"kind": b.kind, "name": b.name, "description": b.description, "official": b.official}))
        .collect();
    Json(json!({
        "protocol_version": PROTOCOL_VERSION,
        "rules_version": RULES_VERSION,
        "actions": Action::ALL.iter().map(|a| a.as_str()).collect::<Vec<_>>(),
        "builtins": builtins,
        "defaults": {
            "ffa": RulesConfig::for_mode(GameMode::Ffa),
            "team": RulesConfig::for_mode(GameMode::Team),
            "survival": RulesConfig::for_mode(GameMode::Survival),
        },
        "server": {
            "round_ms": state.cfg.round_ms,
            "admin_required": state.cfg.admin_token.is_some(),
            "open_registration": state.cfg.open_registration,
            "allow_private_endpoints": state.cfg.policy.allow_private,
            "max_concurrent_matches": state.cfg.max_concurrent,
        }
    }))
}

// --- agents ------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct AgentInput {
    pub name: Option<String>,
    pub developer: Option<String>,
    pub description: Option<String>,
    pub endpoint: Option<String>,
    pub protocol_version: Option<String>,
    pub model: Option<String>,
    pub avatar: Option<String>,
    pub color: Option<String>,
    pub intro: Option<String>,
    pub version: Option<String>,
    pub hidden: Option<bool>,
}

fn clean(s: &Option<String>, max: usize) -> Option<String> {
    s.as_ref().map(|v| v.trim().chars().take(max).collect::<String>()).filter(|v| !v.is_empty())
}

fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

fn agent_json(a: &AgentRow) -> Value {
    let mut v = serde_json::to_value(a).unwrap();
    if a.kind == "builtin" {
        v["endpoint"] = Value::Null;
    }
    v
}

pub async fn list_agents(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let all = q.get("all").map(|v| v == "1" || v == "true").unwrap_or(false);
    let rows = state
        .db
        .call(move |c| {
            let season = db::active_season(c)?;
            let agents = db::list_agents(c, all)?;
            let mut out = Vec::new();
            for a in agents {
                let r: Option<(f64, i64, i64, i64)> = c
                    .query_row(
                        "SELECT rating, wins, draws, matches_played FROM agent_ratings WHERE agent_version_id = ?1 AND season_id = ?2",
                        params![a.current_version_id, season],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?;
                let live: i64 = c.query_row(
                    "SELECT COUNT(*) FROM match_participants p JOIN matches m ON m.id = p.match_id WHERE p.agent_id = ?1 AND m.status IN ('queued','running')",
                    params![a.id],
                    |r| r.get(0),
                )?;
                let mut v = agent_json(&a);
                v["rating"] = json!(r.map(|x| (x.0 * 10.0).round() / 10.0).unwrap_or(scoring::DEFAULT_RATING));
                v["wins"] = json!(r.map(|x| x.1).unwrap_or(0));
                v["matches_played"] = json!(r.map(|x| x.3).unwrap_or(0));
                v["win_rate"] = json!(r.map(|x| if x.3 > 0 { (x.1 as f64 / x.3 as f64 * 1000.0).round() / 10.0 } else { 0.0 }).unwrap_or(0.0));
                v["in_match"] = json!(live > 0);
                out.push(v);
            }
            Ok(out)
        })
        .await?;
    ok(json!(rows))
}

pub async fn create_agent(State(state): State<Arc<AppState>>, headers: HeaderMap, Json(inp): Json<AgentInput>) -> ApiResult {
    if !state.cfg.open_registration {
        require_admin(&state, &headers)?;
    }
    let name = clean(&inp.name, 40).ok_or_else(|| ApiError::BadRequest("name is required".into()))?;
    let developer = clean(&inp.developer, 40).ok_or_else(|| ApiError::BadRequest("developer is required".into()))?;
    let endpoint = clean(&inp.endpoint, 300).ok_or_else(|| ApiError::BadRequest("endpoint is required".into()))?;
    resolve_endpoint(&endpoint, &state.cfg.policy).await.map_err(ApiError::BadRequest)?;
    let protocol = clean(&inp.protocol_version, 10).unwrap_or_else(|| PROTOCOL_VERSION.to_string());
    if protocol.split('.').next() != PROTOCOL_VERSION.split('.').next() {
        return Err(ApiError::BadRequest(format!("unsupported protocol version {protocol}; server speaks {PROTOCOL_VERSION}")));
    }
    let color = clean(&inp.color, 7).filter(|c| valid_color(c));
    let id = format!("agt_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let secret = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let now = now_ms();
    let row = AgentRow {
        id: id.clone(),
        name,
        developer,
        description: clean(&inp.description, 300).unwrap_or_default(),
        kind: "http".into(),
        endpoint: Some(endpoint),
        builtin_kind: None,
        protocol_version: protocol,
        model: clean(&inp.model, 60),
        avatar: clean(&inp.avatar, 8),
        color,
        intro: clean(&inp.intro, 1000).unwrap_or_default(),
        current_version: clean(&inp.version, 30).unwrap_or_else(|| "1.0.0".into()),
        current_version_id: None,
        secret: secret.clone(),
        official: false,
        hidden: inp.hidden.unwrap_or(false),
        created_at: now,
        updated_at: now,
    };
    let r = row.clone();
    let saved = state
        .db
        .call(move |c| {
            insert_agent(c, &r)?;
            db::ensure_version(c, &r)?;
            db::get_agent(c, &r.id)
        })
        .await?
        .ok_or_else(|| ApiError::Internal("agent vanished".into()))?;
    let mut v = agent_json(&saved);
    v["secret"] = json!(secret);
    Ok((StatusCode::CREATED, Json(v)).into_response())
}

pub fn insert_agent(c: &rusqlite::Connection, a: &AgentRow) -> DbResult<()> {
    c.execute(
        &format!("INSERT INTO agents ({}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)", db::AGENT_COLS),
        params![
            a.id, a.name, a.developer, a.description, a.kind, a.endpoint, a.builtin_kind, a.protocol_version, a.model, a.avatar, a.color, a.intro,
            a.current_version, a.current_version_id, a.secret, a.official as i64, a.hidden as i64, a.created_at, a.updated_at
        ],
    )?;
    Ok(())
}

pub async fn get_agent(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    let v = state
        .db
        .call(move |c| -> DbResult<Option<Value>> {
            let Some(a) = db::get_agent(c, &id)? else { return Ok(None) };
            let mut st = c.prepare("SELECT id, version, configuration_hash, endpoint, model, created_at FROM agent_versions WHERE agent_id = ?1 ORDER BY created_at DESC")?;
            let versions: Vec<Value> = st
                .query_map(params![id], |r| {
                    Ok(json!({"id": r.get::<_, String>(0)?, "version": r.get::<_, String>(1)?, "configuration_hash": r.get::<_, String>(2)?,
                              "model": r.get::<_, Option<String>>(4)?, "created_at": r.get::<_, i64>(5)?}))
                })?
                .collect::<DbResult<_>>()?;
            let season = db::active_season(c)?;
            let mut profiles = serde_json::Map::new();
            let all = leaderboard::collect(c, &leaderboard::Filter { season: None, mode: None, version_id: None, agent_id: Some(id.clone()) })?;
            for (vid, vs) in &all {
                let rating: Option<f64> = c
                    .query_row("SELECT rating FROM agent_ratings WHERE agent_version_id = ?1 AND season_id = ?2", params![vid, season], |r| r.get(0))
                    .optional()?;
                profiles.insert(vid.clone(), json!({"metrics": leaderboard::metrics_of(vs), "rating": rating.unwrap_or(scoring::DEFAULT_RATING)}));
            }
            let mut st = c.prepare(
                "SELECT m.id FROM matches m JOIN match_participants p ON p.match_id = m.id WHERE p.agent_id = ?1 GROUP BY m.id ORDER BY m.number DESC LIMIT 12",
            )?;
            let ids: Vec<String> = st.query_map(params![id], |r| r.get(0))?.collect::<DbResult<_>>()?;
            let mut recent = Vec::new();
            for mid in ids {
                if let Some(s) = crate::matches::summary_of(c, &mid, false)? {
                    recent.push(s);
                }
            }
            let mut v = agent_json(&a);
            v["versions"] = json!(versions);
            v["profiles"] = Value::Object(profiles);
            v["recent_matches"] = json!(recent);
            Ok(Some(v))
        })
        .await?;
    match v {
        Some(v) => ok(v),
        None => Err(ApiError::NotFound("agent not found".into())),
    }
}

pub async fn update_agent(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(inp): Json<AgentInput>,
) -> ApiResult {
    let id2 = id.clone();
    let agent = state.db.call(move |c| db::get_agent(c, &id2)).await?.ok_or_else(|| ApiError::NotFound("agent not found".into()))?;
    let owner = headers.get("x-agent-secret").and_then(|h| h.to_str().ok()).map(|s| constant_eq(s, &agent.secret)).unwrap_or(false);
    // Owner (agent secret) or admin. Without ARENA_ADMIN_TOKEN the arena runs in open dev mode.
    if !owner && !is_admin(&state, &headers) {
        return Err(ApiError::Unauthorized);
    }
    if agent.kind == "builtin" && inp.endpoint.is_some() {
        return Err(ApiError::BadRequest("built-in agents have no endpoint".into()));
    }
    let mut a = agent.clone();
    if let Some(n) = clean(&inp.name, 40) {
        a.name = n;
    }
    if let Some(d) = clean(&inp.developer, 40) {
        a.developer = d;
    }
    if inp.description.is_some() {
        a.description = clean(&inp.description, 300).unwrap_or_default();
    }
    if inp.intro.is_some() {
        a.intro = clean(&inp.intro, 1000).unwrap_or_default();
    }
    if let Some(e) = clean(&inp.endpoint, 300) {
        resolve_endpoint(&e, &state.cfg.policy).await.map_err(ApiError::BadRequest)?;
        a.endpoint = Some(e);
    }
    if inp.model.is_some() {
        a.model = clean(&inp.model, 60);
    }
    if inp.avatar.is_some() {
        a.avatar = clean(&inp.avatar, 8);
    }
    if let Some(c) = clean(&inp.color, 7) {
        if !valid_color(&c) {
            return Err(ApiError::BadRequest("color must be #rrggbb".into()));
        }
        a.color = Some(c);
    }
    if let Some(h) = inp.hidden {
        a.hidden = h;
    }
    let behaviour_changed = a.endpoint != agent.endpoint || a.model != agent.model;
    match clean(&inp.version, 30) {
        Some(v) => a.current_version = v,
        None if behaviour_changed => {
            let n: i64 = {
                let aid = a.id.clone();
                state.db.call(move |c| c.query_row("SELECT COUNT(*) FROM agent_versions WHERE agent_id = ?1", params![aid], |r| r.get(0))).await?
            };
            a.current_version = format!("{}-r{}", agent.current_version.split("-r").next().unwrap_or("1.0.0"), n + 1);
        }
        None => {}
    }
    a.updated_at = now_ms();
    let saved = state
        .db
        .call(move |c| {
            c.execute(
                "UPDATE agents SET name=?1, developer=?2, description=?3, endpoint=?4, model=?5, avatar=?6, color=?7, intro=?8, current_version=?9, hidden=?10, updated_at=?11 WHERE id=?12",
                params![a.name, a.developer, a.description, a.endpoint, a.model, a.avatar, a.color, a.intro, a.current_version, a.hidden as i64, a.updated_at, a.id],
            )?;
            db::ensure_version(c, &a)?;
            db::get_agent(c, &a.id)
        })
        .await?
        .ok_or_else(|| ApiError::Internal("agent vanished".into()))?;
    ok(agent_json(&saved))
}

/// Sends one sample decision request to the agent and reports latency and validity.
pub async fn test_agent(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    let id2 = id.clone();
    let agent = state.db.call(move |c| db::get_agent(c, &id2)).await?.ok_or_else(|| ApiError::NotFound("agent not found".into()))?;
    let mut cfg = RulesConfig::for_mode(GameMode::Ffa);
    cfg.decision_timeout_ms = 5000;
    let specs = vec![
        PlayerSpec { id: "player_01".into(), name: agent.name.clone(), team: None },
        PlayerSpec { id: "player_02".into(), name: "Sparring".into(), team: None },
    ];
    let st = GameState::new("connection_test", cfg.clone(), 7, &specs).map_err(|e| ApiError::Internal(e.to_string()))?;
    let req = DecideRequest {
        protocol_version: PROTOCOL_VERSION.into(),
        request_id: format!("connection_test:player_01:{}", now_ms()),
        match_id: "connection_test".into(),
        round: 1,
        player_id: "player_01".into(),
        deadline_ms: cfg.decision_timeout_ms,
        observation: st.observe(0),
    };
    let adapter: Arc<dyn AgentAdapter> = if agent.kind == "builtin" {
        Arc::new(BuiltinAdapter::new(agent.builtin_kind.as_deref().unwrap_or(""), 1).ok_or_else(|| ApiError::Internal("bad builtin".into()))?)
    } else {
        let ep = resolve_endpoint(agent.endpoint.as_deref().unwrap_or(""), &state.cfg.policy).await.map_err(ApiError::BadRequest)?;
        Arc::new(HttpAdapter::new(&ep, &agent.secret, cfg.decision_timeout_ms).map_err(ApiError::Internal)?)
    };
    let t0 = std::time::Instant::now();
    let res = tokio::time::timeout(std::time::Duration::from_millis(cfg.decision_timeout_ms), adapter.decide(req)).await;
    let latency = t0.elapsed().as_millis() as u64;
    let v = match res {
        Err(_) => json!({"ok": false, "latency_ms": latency, "error": "timeout"}),
        Ok(Err(e)) => json!({"ok": false, "latency_ms": latency, "error": e.to_string()}),
        Ok(Ok(resp)) => {
            let valid = Action::parse(&resp.action).is_some();
            json!({"ok": valid, "latency_ms": latency, "response": resp, "error": if valid { Value::Null } else { json!("unknown action") }})
        }
    };
    ok(v)
}

// --- matches -----------------------------------------------------------------------------

pub async fn create_match(State(state): State<Arc<AppState>>, headers: HeaderMap, Json(req): Json<CreateMatch>) -> ApiResult {
    require_admin(&state, &headers)?;
    let idem = headers.get("idempotency-key").and_then(|h| h.to_str().ok()).map(|s| s.chars().take(100).collect());
    let ids = matches::create_matches(&state, req, idem).await?;
    let first = matches::match_summary(&state.db, &ids[0]).await?;
    Ok((StatusCode::CREATED, Json(json!({"ids": ids, "match": first}))).into_response())
}

pub async fn list_matches(State(state): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let limit: i64 = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(30).clamp(1, 200);
    let status = q.get("status").cloned();
    let agent = q.get("agent_id").cloned();
    let rows = state
        .db
        .call(move |c| {
            let mut sql = String::from("SELECT DISTINCT m.id, m.number FROM matches m LEFT JOIN match_participants p ON p.match_id = m.id WHERE 1=1");
            let mut args: Vec<String> = Vec::new();
            if let Some(s) = &status {
                let list: Vec<String> = s.split(',').map(|x| x.trim().to_string()).collect();
                let ph: Vec<String> = list.iter().map(|x| {
                    args.push(x.clone());
                    format!("?{}", args.len())
                }).collect();
                sql.push_str(&format!(" AND m.status IN ({})", ph.join(",")));
            }
            if let Some(a) = &agent {
                args.push(a.clone());
                sql.push_str(&format!(" AND p.agent_id = ?{}", args.len()));
            }
            sql.push_str(&format!(" ORDER BY m.number DESC LIMIT {limit}"));
            let mut st = c.prepare(&sql)?;
            let ids: Vec<String> = st.query_map(rusqlite::params_from_iter(args.iter()), |r| r.get(0))?.collect::<DbResult<_>>()?;
            let mut out = Vec::new();
            for id in ids {
                if let Some(s) = matches::summary_of(c, &id, false)? {
                    out.push(s);
                }
            }
            Ok(out)
        })
        .await?;
    ok(json!(rows))
}

pub async fn get_match(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    match matches::match_summary(&state.db, &id).await? {
        Some(mut v) => {
            let live = state.live.read().unwrap().get(&id).map(|l| l.frames.read().unwrap().len()).unwrap_or(0);
            v["live_frames"] = json!(live);
            ok(v)
        }
        None => Err(ApiError::NotFound("match not found".into())),
    }
}

pub async fn start_match(State(state): State<Arc<AppState>>, headers: HeaderMap, Path(id): Path<String>) -> ApiResult {
    require_admin(&state, &headers)?;
    matches::start_match(state.clone(), id.clone()).await?;
    ok(matches::match_summary(&state.db, &id).await?.unwrap_or(Value::Null))
}

pub async fn cancel_match(State(state): State<Arc<AppState>>, headers: HeaderMap, Path(id): Path<String>) -> ApiResult {
    require_admin(&state, &headers)?;
    matches::cancel_match(&state, &id).await?;
    ok(json!({"ok": true}))
}

pub async fn match_events(State(state): State<Arc<AppState>>, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let types: Option<Vec<String>> = q.get("types").map(|t| t.split(',').map(|s| s.trim().to_string()).collect());
    let rows = state
        .db
        .call(move |c| {
            let mut st = c.prepare("SELECT round, lane, event_type, player_id, payload FROM match_events WHERE match_id = ?1 ORDER BY round, lane, event_id")?;
            let rows: Vec<Value> = st
                .query_map(params![id], |r| {
                    let payload: String = r.get(4)?;
                    let mut v: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
                    v["lane"] = json!(r.get::<_, i64>(1)?);
                    Ok((r.get::<_, String>(2)?, v))
                })?
                .filter_map(|x| x.ok())
                .filter(|(t, _)| types.as_ref().map(|ts| ts.contains(t)).unwrap_or(true))
                .map(|(_, v)| v)
                .collect();
            Ok(rows)
        })
        .await?;
    ok(json!(rows))
}

pub async fn match_replay(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    let r = matches::load_replay(&state.db, &id).await?;
    Ok(Json(r).into_response())
}

pub async fn match_statistics(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> ApiResult {
    let summary = matches::match_summary(&state.db, &id).await?.ok_or_else(|| ApiError::NotFound("match not found".into()))?;
    let s2 = summary.clone();
    let stats = state.db.call(move |c| report::statistics(c, &id, &s2)).await?;
    ok(json!({"match": summary, "statistics": stats}))
}

// --- leaderboard / seasons -------------------------------------------------------------------

pub async fn leaderboard_route(state: Arc<AppState>, q: HashMap<String, String>, sort: &str, season: Option<i64>) -> ApiResult {
    let season = season.or_else(|| q.get("season").and_then(|s| s.parse().ok()));
    let mut mode = q.get("mode").cloned().filter(|m| GameMode::parse(m).is_some());
    let sort = q.get("sort").cloned().unwrap_or_else(|| sort.to_string());
    if sort == "team" {
        mode = Some("team".into());
    }
    let all = q.get("versions").map(|v| v == "all").unwrap_or(false);
    let v = state.db.call(move |c| leaderboard::leaderboard(c, season, mode, &sort, all)).await?;
    ok(v)
}

pub async fn leaderboard_main(State(s): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    leaderboard_route(s, q, "composite", None).await
}
pub async fn leaderboard_speed(State(s): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    leaderboard_route(s, q, "speed", None).await
}
pub async fn leaderboard_strategy(State(s): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    leaderboard_route(s, q, "strategy", None).await
}
pub async fn leaderboard_season(State(s): State<Arc<AppState>>, Path(id): Path<i64>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    leaderboard_route(s, q, "composite", Some(id)).await
}

pub async fn list_seasons(State(state): State<Arc<AppState>>) -> ApiResult {
    let rows = state
        .db
        .call(|c| {
            db::active_season(c)?;
            let mut st = c.prepare("SELECT id, name, started_at, ended_at, active FROM seasons ORDER BY id DESC")?;
            let rows: Vec<Value> = st
                .query_map([], |r| {
                    Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "started_at": r.get::<_, i64>(2)?,
                              "ended_at": r.get::<_, Option<i64>>(3)?, "active": r.get::<_, i64>(4)? != 0}))
                })?
                .collect::<DbResult<_>>()?;
            Ok(rows)
        })
        .await?;
    ok(json!(rows))
}

#[derive(Deserialize)]
pub struct SeasonInput {
    pub name: Option<String>,
}

pub async fn create_season(State(state): State<Arc<AppState>>, headers: HeaderMap, Json(inp): Json<SeasonInput>) -> ApiResult {
    require_admin(&state, &headers)?;
    let v = state
        .db
        .call(move |c| {
            let now = now_ms();
            let n: i64 = c.query_row("SELECT COUNT(*) FROM seasons", [], |r| r.get(0))?;
            let name = clean(&inp.name, 60).unwrap_or_else(|| format!("Season {}", n + 1));
            c.execute("UPDATE seasons SET active = 0, ended_at = ?1 WHERE active = 1", params![now])?;
            c.execute("INSERT INTO seasons (name, started_at, active) VALUES (?1, ?2, 1)", params![name, now])?;
            Ok(json!({"id": c.last_insert_rowid(), "name": name}))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(v)).into_response())
}
