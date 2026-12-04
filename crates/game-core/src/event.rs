//! Match events. The event log is the source for live feeds, highlights, battle reports and
//! statistics.

use agent_protocol::{ItemKind, Pos};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeathCause {
    /// Killed by an opponent's bomb.
    Bomb,
    /// Own bomb only.
    SelfBomb,
    /// Teammate's bomb (friendly fire).
    TeamBomb,
    /// Caught by the closing zone.
    Zone,
    /// Too many consecutive timeouts/errors.
    Forfeit,
    /// Agent answered SURRENDER.
    Quit,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RankEntry {
    pub player_id: String,
    pub rank: u32,
    pub team: Option<u8>,
    pub alive: bool,
    pub kills: u32,
    pub score: i32,
    pub survival_rounds: u32,
    pub death_cause: Option<DeathCause>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum EventKind {
    MatchStarted { seed: u64, mode: String, players: Vec<String> },
    PlayerMoved { from: Pos, to: Pos, path: Vec<Pos> },
    /// A valid action that had no effect (blocked move, bomb without capacity, ...).
    ActionFailed { action: String, reason: String },
    BombPlaced { bomb_id: u32, position: Pos, fuse: u8, range: u8 },
    BombExploded { bomb_id: u32, owner: String, position: Pos, cells: Vec<Pos>, chained_by: Option<u32> },
    BrickDestroyed { position: Pos, by: String },
    ItemSpawned { position: Pos, item: ItemKind },
    ItemCollected { position: Pos, item: ItemKind },
    ItemDestroyed { position: Pos, item: ItemKind },
    /// Hit absorbed by a shield.
    PlayerDamaged { by: Option<String>, position: Pos, shield_left: u8 },
    PlayerKilled { killer: Option<String>, cause: DeathCause, position: Pos },
    /// Stood inside this round's blast at the start of the round and got out alive.
    NearMiss { position: Pos, bomb_ids: Vec<u32>, owners: Vec<String> },
    PlayerTimeout { consecutive_failures: u32 },
    InvalidAction { raw: String, reason: String },
    AgentError { error: String, consecutive_failures: u32 },
    AgentUnstable { consecutive_failures: u32 },
    PlayerForfeited { consecutive_failures: u32 },
    PlayerQuit {},
    ZoneShrunk { safe_min: Pos, safe_max: Pos, cells: Vec<Pos> },
    MatchFinished {
        winner: Option<String>,
        winning_team: Option<u8>,
        draw: bool,
        reason: String,
        ranking: Vec<RankEntry>,
    },
}

impl EventKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            EventKind::MatchStarted { .. } => "match_started",
            EventKind::PlayerMoved { .. } => "player_moved",
            EventKind::ActionFailed { .. } => "action_failed",
            EventKind::BombPlaced { .. } => "bomb_placed",
            EventKind::BombExploded { .. } => "bomb_exploded",
            EventKind::BrickDestroyed { .. } => "brick_destroyed",
            EventKind::ItemSpawned { .. } => "item_spawned",
            EventKind::ItemCollected { .. } => "item_collected",
            EventKind::ItemDestroyed { .. } => "item_destroyed",
            EventKind::PlayerDamaged { .. } => "player_damaged",
            EventKind::PlayerKilled { .. } => "player_killed",
            EventKind::NearMiss { .. } => "near_miss",
            EventKind::PlayerTimeout { .. } => "player_timeout",
            EventKind::InvalidAction { .. } => "invalid_action",
            EventKind::AgentError { .. } => "agent_error",
            EventKind::AgentUnstable { .. } => "agent_unstable",
            EventKind::PlayerForfeited { .. } => "player_forfeited",
            EventKind::PlayerQuit {} => "player_quit",
            EventKind::ZoneShrunk { .. } => "zone_shrunk",
            EventKind::MatchFinished { .. } => "match_finished",
        }
    }

    /// Events about an agent's own connection quality are not shown to other agents.
    pub fn is_private(&self) -> bool {
        matches!(
            self,
            EventKind::PlayerTimeout { .. }
                | EventKind::InvalidAction { .. }
                | EventKind::AgentError { .. }
                | EventKind::AgentUnstable { .. }
                | EventKind::ActionFailed { .. }
        )
    }

    /// Main position of the event, used for fog-of-war filtering.
    pub fn position(&self) -> Option<Pos> {
        match self {
            EventKind::PlayerMoved { to, .. } => Some(*to),
            EventKind::BombPlaced { position, .. }
            | EventKind::BombExploded { position, .. }
            | EventKind::BrickDestroyed { position, .. }
            | EventKind::ItemSpawned { position, .. }
            | EventKind::ItemCollected { position, .. }
            | EventKind::ItemDestroyed { position, .. }
            | EventKind::PlayerDamaged { position, .. }
            | EventKind::PlayerKilled { position, .. }
            | EventKind::NearMiss { position, .. } => Some(*position),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GameEvent {
    pub event_id: u64,
    pub round: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_id: Option<String>,
    #[serde(flatten)]
    pub kind: EventKind,
}
