//! SQLite persistence. All access goes through one connection guarded by a mutex and run on
//! the blocking pool (`Db::call`).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS agents (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    developer TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,                 -- http | builtin
    endpoint TEXT,
    builtin_kind TEXT,
    protocol_version TEXT NOT NULL,
    model TEXT,
    avatar TEXT,
    color TEXT,
    intro TEXT NOT NULL DEFAULT '',
    current_version TEXT NOT NULL,
    current_version_id TEXT,
    secret TEXT NOT NULL,
    official INTEGER NOT NULL DEFAULT 0,
    hidden INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS agent_versions (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL REFERENCES agents(id),
    version TEXT NOT NULL,
    configuration_hash TEXT NOT NULL,
    endpoint TEXT,
    model TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE(agent_id, version)
);

CREATE TABLE IF NOT EXISTS seasons (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    active INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS matches (
    id TEXT PRIMARY KEY,
    number INTEGER NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    mode TEXT NOT NULL,
    status TEXT NOT NULL,               -- created | queued | running | finished | cancelled | aborted
    seed INTEGER NOT NULL,
    rules_version TEXT NOT NULL,
    max_rounds INTEGER NOT NULL,
    config TEXT NOT NULL,
    season_id INTEGER,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER,
    winner_id TEXT,
    winning_team INTEGER,
    draw INTEGER NOT NULL DEFAULT 0,
    final_round INTEGER NOT NULL DEFAULT 0,
    result TEXT,
    replay_log TEXT,
    replay_verified INTEGER,
    idempotency_key TEXT UNIQUE
);

CREATE TABLE IF NOT EXISTS match_participants (
    match_id TEXT NOT NULL REFERENCES matches(id),
    player_id TEXT NOT NULL,
    slot INTEGER NOT NULL,
    agent_id TEXT NOT NULL REFERENCES agents(id),
    agent_version_id TEXT NOT NULL,
    team_id INTEGER,
    final_rank INTEGER,
    kills INTEGER NOT NULL DEFAULT 0,
    survival_rounds INTEGER NOT NULL DEFAULT 0,
    score INTEGER NOT NULL DEFAULT 0,
    alive INTEGER NOT NULL DEFAULT 0,
    death_cause TEXT,
    stats TEXT,
    decisions INTEGER NOT NULL DEFAULT 0,
    valid_decisions INTEGER NOT NULL DEFAULT 0,
    timeouts INTEGER NOT NULL DEFAULT 0,
    errors INTEGER NOT NULL DEFAULT 0,
    invalid INTEGER NOT NULL DEFAULT 0,
    latency_sum_ms INTEGER NOT NULL DEFAULT 0,
    cost_usd REAL NOT NULL DEFAULT 0,
    tokens INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (match_id, player_id)
);

CREATE TABLE IF NOT EXISTS match_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    match_id TEXT NOT NULL,
    event_id INTEGER NOT NULL,
    round INTEGER NOT NULL,
    lane INTEGER NOT NULL DEFAULT 0,
    event_type TEXT NOT NULL,
    player_id TEXT,
    payload TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_events_match ON match_events(match_id, round);

CREATE TABLE IF NOT EXISTS agent_decisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    match_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    agent_version_id TEXT NOT NULL,
    player_id TEXT NOT NULL,
    round INTEGER NOT NULL,
    lane INTEGER NOT NULL DEFAULT 0,
    request_time INTEGER NOT NULL,
    response_time INTEGER NOT NULL,
    latency_ms INTEGER NOT NULL,
    action TEXT NOT NULL,
    raw_action TEXT,
    status TEXT NOT NULL,
    valid INTEGER NOT NULL,
    timeout INTEGER NOT NULL,
    error TEXT,
    reasoning TEXT,
    strategy TEXT,
    input_tokens INTEGER,
    output_tokens INTEGER,
    cost_usd REAL
);
CREATE INDEX IF NOT EXISTS idx_decisions_match ON agent_decisions(match_id, round);
CREATE INDEX IF NOT EXISTS idx_decisions_version ON agent_decisions(agent_version_id);

CREATE TABLE IF NOT EXISTS agent_ratings (
    agent_version_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    season_id INTEGER NOT NULL,
    rating REAL NOT NULL,
    wins INTEGER NOT NULL DEFAULT 0,
    losses INTEGER NOT NULL DEFAULT 0,
    draws INTEGER NOT NULL DEFAULT 0,
    matches_played INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (agent_version_id, season_id)
);
"#;

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

pub type DbResult<T> = Result<T, rusqlite::Error>;

impl Db {
    pub fn open(path: &str) -> DbResult<Self> {
        if let Some(dir) = std::path::Path::new(path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    /// Runs `f` with the connection on the blocking thread pool.
    pub async fn call<T, F>(&self, f: F) -> DbResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> DbResult<T> + Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut c = conn.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut c)
        })
        .await
        .expect("db task panicked")
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AgentRow {
    pub id: String,
    pub name: String,
    pub developer: String,
    pub description: String,
    pub kind: String,
    pub endpoint: Option<String>,
    pub builtin_kind: Option<String>,
    pub protocol_version: String,
    pub model: Option<String>,
    pub avatar: Option<String>,
    pub color: Option<String>,
    pub intro: String,
    pub current_version: String,
    pub current_version_id: Option<String>,
    #[serde(skip_serializing)]
    pub secret: String,
    pub official: bool,
    pub hidden: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

pub const AGENT_COLS: &str = "id, name, developer, description, kind, endpoint, builtin_kind, protocol_version, model, avatar, color, intro, current_version, current_version_id, secret, official, hidden, created_at, updated_at";

pub fn agent_from_row(r: &rusqlite::Row) -> DbResult<AgentRow> {
    Ok(AgentRow {
        id: r.get(0)?,
        name: r.get(1)?,
        developer: r.get(2)?,
        description: r.get(3)?,
        kind: r.get(4)?,
        endpoint: r.get(5)?,
        builtin_kind: r.get(6)?,
        protocol_version: r.get(7)?,
        model: r.get(8)?,
        avatar: r.get(9)?,
        color: r.get(10)?,
        intro: r.get(11)?,
        current_version: r.get(12)?,
        current_version_id: r.get(13)?,
        secret: r.get(14)?,
        official: r.get::<_, i64>(15)? != 0,
        hidden: r.get::<_, i64>(16)? != 0,
        created_at: r.get(17)?,
        updated_at: r.get(18)?,
    })
}

pub fn get_agent(c: &Connection, id: &str) -> DbResult<Option<AgentRow>> {
    c.query_row(&format!("SELECT {AGENT_COLS} FROM agents WHERE id = ?1"), params![id], agent_from_row).optional()
}

pub fn list_agents(c: &Connection, include_hidden: bool) -> DbResult<Vec<AgentRow>> {
    let sql = format!(
        "SELECT {AGENT_COLS} FROM agents {} ORDER BY official DESC, created_at ASC",
        if include_hidden { "" } else { "WHERE hidden = 0" }
    );
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map([], agent_from_row)?.collect::<DbResult<Vec<_>>>()?;
    Ok(rows)
}

pub fn active_season(c: &Connection) -> DbResult<i64> {
    if let Some(id) = c.query_row("SELECT id FROM seasons WHERE active = 1 ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).optional()? {
        return Ok(id);
    }
    c.execute("INSERT INTO seasons (name, started_at, active) VALUES ('Season 1', ?1, 1)", params![now_ms()])?;
    Ok(c.last_insert_rowid())
}

/// Ensures a version row exists for the agent's current configuration and returns its id.
pub fn ensure_version(c: &Connection, agent: &AgentRow) -> DbResult<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(agent.kind.as_bytes());
    h.update(agent.endpoint.clone().unwrap_or_default().as_bytes());
    h.update(agent.builtin_kind.clone().unwrap_or_default().as_bytes());
    h.update(agent.model.clone().unwrap_or_default().as_bytes());
    h.update(agent.current_version.as_bytes());
    let hash = hex::encode(h.finalize());
    let existing: Option<(String, String)> = c
        .query_row(
            "SELECT id, configuration_hash FROM agent_versions WHERE agent_id = ?1 AND version = ?2",
            params![agent.id, agent.current_version],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let id = match existing {
        Some((id, old_hash)) => {
            if old_hash != hash {
                c.execute(
                    "UPDATE agent_versions SET configuration_hash = ?1, endpoint = ?2, model = ?3 WHERE id = ?4",
                    params![hash, agent.endpoint, agent.model, id],
                )?;
            }
            id
        }
        None => {
            let id = format!("ver_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            c.execute(
                "INSERT INTO agent_versions (id, agent_id, version, configuration_hash, endpoint, model, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, agent.id, agent.current_version, hash, agent.endpoint, agent.model, now_ms()],
            )?;
            id
        }
    };
    c.execute("UPDATE agents SET current_version_id = ?1 WHERE id = ?2", params![id, agent.id])?;
    Ok(id)
}
