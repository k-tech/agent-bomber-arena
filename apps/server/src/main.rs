//! Agent Bomber Arena server: REST API, WebSocket live feed, match scheduler, static web UI.

mod agent_http;
mod api;
mod db;
mod leaderboard;
mod matches;
mod report;
mod ws;

use agent_http::EndpointPolicy;
use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use db::{now_ms, AgentRow, Db};
use rusqlite::params;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;
use tokio::sync::Semaphore;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

pub struct ServerConfig {
    pub addr: SocketAddr,
    pub db_path: String,
    pub static_dir: String,
    pub admin_token: Option<String>,
    pub open_registration: bool,
    pub policy: EndpointPolicy,
    pub max_concurrent: usize,
    pub round_ms: u64,
    pub rate_per_minute: u32,
}

impl ServerConfig {
    fn from_env() -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let flag = |k: &str, d: bool| env(k).map(|v| matches!(v.as_str(), "1" | "true" | "yes")).unwrap_or(d);
        let admin_token = env("ARENA_ADMIN_TOKEN");
        Self {
            addr: env("ARENA_ADDR").unwrap_or_else(|| "127.0.0.1:8780".into()).parse().expect("ARENA_ADDR"),
            db_path: env("ARENA_DB").unwrap_or_else(|| "data/arena.db".into()),
            static_dir: env("ARENA_STATIC_DIR").unwrap_or_else(|| "apps/web/dist".into()),
            open_registration: flag("ARENA_OPEN_REGISTRATION", admin_token.is_none()),
            admin_token,
            policy: EndpointPolicy {
                allow_private: flag("ARENA_ALLOW_PRIVATE_ENDPOINTS", false),
                allowlist: env("ARENA_ENDPOINT_ALLOWLIST")
                    .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
                    .unwrap_or_default(),
            },
            max_concurrent: env("ARENA_MAX_CONCURRENT_MATCHES").and_then(|v| v.parse().ok()).unwrap_or(4),
            round_ms: env("ARENA_ROUND_MS").and_then(|v| v.parse().ok()).unwrap_or(450),
            rate_per_minute: env("ARENA_RATE_LIMIT_PER_MINUTE").and_then(|v| v.parse().ok()).unwrap_or(120),
        }
    }
}

pub struct AppState {
    pub db: Db,
    pub cfg: ServerConfig,
    pub live: RwLock<HashMap<String, Arc<matches::LiveMatch>>>,
    pub slots: Arc<Semaphore>,
    rate: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

/// Fixed-window rate limit for state-changing requests, per client IP.
async fn rate_limit(State(state): State<Arc<AppState>>, ConnectInfo(addr): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    if req.method() != axum::http::Method::GET {
        let ip = addr.ip();
        let mut map = state.rate.lock().unwrap();
        let now = Instant::now();
        let e = map.entry(ip).or_insert((now, 0));
        if now.duration_since(e.0).as_secs() >= 60 {
            *e = (now, 0);
        }
        e.1 += 1;
        if e.1 > state.cfg.rate_per_minute {
            return matches::ApiError::TooMany.into_response();
        }
        if map.len() > 10_000 {
            map.retain(|_, v| now.duration_since(v.0).as_secs() < 60);
        }
    }
    next.run(req).await
}

const AVATARS: [&str; 7] = ["🎲", "🛡️", "🧠", "🪨", "➡️", "💣", "👾"];
const COLORS: [&str; 7] = ["#f59e0b", "#22d3ee", "#a78bfa", "#94a3b8", "#4ade80", "#f43f5e", "#e879f9"];

/// Registers the official built-in agents (idempotent).
async fn seed_builtins(db: &Db) {
    db.call(|c| {
        db::active_season(c)?;
        for (i, b) in builtin_agents::BUILTINS.iter().enumerate() {
            let id = format!("builtin-{}", b.kind);
            if db::get_agent(c, &id)?.is_some() {
                continue;
            }
            let now = now_ms();
            let row = AgentRow {
                id: id.clone(),
                name: b.name.to_string(),
                developer: "Agent Arena 官方".into(),
                description: b.description.to_string(),
                kind: "builtin".into(),
                endpoint: None,
                builtin_kind: Some(b.kind.to_string()),
                protocol_version: agent_protocol::PROTOCOL_VERSION.into(),
                model: Some("rule-based".into()),
                avatar: Some(AVATARS[i % AVATARS.len()].into()),
                color: Some(COLORS[i % COLORS.len()].into()),
                intro: format!("官方{}示例 Agent，只使用与远程 Agent 相同的 Observation。", if b.official { "" } else { "测试用" }),
                current_version: "1.0.0".into(),
                current_version_id: None,
                secret: uuid::Uuid::new_v4().simple().to_string(),
                official: b.official,
                hidden: !b.official,
                created_at: now + i as i64,
                updated_at: now,
            };
            api::insert_agent(c, &row)?;
            db::ensure_version(c, &row)?;
        }
        // Matches interrupted by a restart cannot resume (agents keep no state for us).
        c.execute(
            "UPDATE matches SET status = 'aborted', finished_at = ?1 WHERE status IN ('queued', 'running')",
            params![now_ms()],
        )?;
        Ok(())
    })
    .await
    .expect("seed database");
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,tower_http=warn".into()))
        .init();
    let cfg = ServerConfig::from_env();
    let db = Db::open(&cfg.db_path).expect("open database");
    seed_builtins(&db).await;
    let addr = cfg.addr;
    let static_dir = cfg.static_dir.clone();
    if cfg.admin_token.is_none() {
        tracing::warn!("ARENA_ADMIN_TOKEN is not set: the arena runs in open mode (anyone can create matches)");
    }
    let state = Arc::new(AppState {
        db,
        slots: Arc::new(Semaphore::new(cfg.max_concurrent.max(1))),
        cfg,
        live: RwLock::new(HashMap::new()),
        rate: Mutex::new(HashMap::new()),
    });

    let api = Router::new()
        .route("/health", get(api::health))
        .route("/meta", get(api::meta))
        .route("/agents", get(api::list_agents).post(api::create_agent))
        .route("/agents/{id}", get(api::get_agent).put(api::update_agent))
        .route("/agents/{id}/test", post(api::test_agent))
        .route("/matches", get(api::list_matches).post(api::create_match))
        .route("/matches/{id}", get(api::get_match))
        .route("/matches/{id}/start", post(api::start_match))
        .route("/matches/{id}/cancel", post(api::cancel_match))
        .route("/matches/{id}/events", get(api::match_events))
        .route("/matches/{id}/replay", get(api::match_replay))
        .route("/matches/{id}/statistics", get(api::match_statistics))
        .route("/leaderboard", get(api::leaderboard_main))
        .route("/leaderboard/speed", get(api::leaderboard_speed))
        .route("/leaderboard/strategy", get(api::leaderboard_strategy))
        .route("/leaderboard/season/{id}", get(api::leaderboard_season))
        .route("/seasons", get(api::list_seasons).post(api::create_season));

    let index = format!("{static_dir}/index.html");
    let app = Router::new()
        .nest("/api", api)
        .route("/ws/matches/{id}", get(ws::ws_match))
        .fallback_service(ServeDir::new(&static_dir).fallback(ServeFile::new(index)))
        .layer(middleware::from_fn_with_state(state.clone(), rate_limit))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(256 * 1024))
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    tracing::info!("Agent Bomber Arena listening on http://{addr}");
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .expect("server");
}
