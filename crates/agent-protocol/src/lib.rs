//! Agent Protocol: the versioned JSON contract between the arena and agents.
//!
//! Everything an agent can ever see is defined in this crate. The engine builds an
//! [`Observation`] from its private `GameState`; agents (built-in or remote) only ever
//! receive observations, never the internal state.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Version of the agent protocol. Sent with every request.
pub const PROTOCOL_VERSION: &str = "1.0";

/// Grid position `[x, y]`. `x` grows to the right, `y` grows downwards; `[0, 0]` is the
/// top-left corner. `UP` means `y - 1`.
pub type Pos = [i32; 2];

/// One action per agent per round.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
#[serde(rename_all = "UPPERCASE")]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Stay,
    Bomb,
    Wait,
    /// Leave the match voluntarily. The player is eliminated and a `player_quit` event is logged.
    Surrender,
}

impl Action {
    pub const ALL: [Action; 8] = [
        Action::Up,
        Action::Down,
        Action::Left,
        Action::Right,
        Action::Stay,
        Action::Bomb,
        Action::Wait,
        Action::Surrender,
    ];
    pub const MOVES: [Action; 4] = [Action::Up, Action::Down, Action::Left, Action::Right];

    /// Case-insensitive parse; surrounding whitespace is ignored.
    pub fn parse(s: &str) -> Option<Action> {
        match s.trim().to_ascii_uppercase().as_str() {
            "UP" => Some(Action::Up),
            "DOWN" => Some(Action::Down),
            "LEFT" => Some(Action::Left),
            "RIGHT" => Some(Action::Right),
            "STAY" => Some(Action::Stay),
            "BOMB" => Some(Action::Bomb),
            "WAIT" => Some(Action::Wait),
            "SURRENDER" => Some(Action::Surrender),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Action::Up => "UP",
            Action::Down => "DOWN",
            Action::Left => "LEFT",
            Action::Right => "RIGHT",
            Action::Stay => "STAY",
            Action::Bomb => "BOMB",
            Action::Wait => "WAIT",
            Action::Surrender => "SURRENDER",
        }
    }

    /// Movement delta `(dx, dy)` for directional actions.
    pub fn delta(&self) -> Option<(i32, i32)> {
        match self {
            Action::Up => Some((0, -1)),
            Action::Down => Some((0, 1)),
            Action::Left => Some((-1, 0)),
            Action::Right => Some((1, 0)),
            _ => None,
        }
    }
}

/// Item types that can drop from destroyed bricks.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// +1 simultaneous bomb.
    BombUp,
    /// +1 blast range.
    FireUp,
    /// +1 speed: a move action advances up to `1 + speed` cells in a straight line.
    SpeedUp,
    /// Absorbs one blast hit.
    Shield,
    /// Increases vision radius (only meaningful when fog of war is enabled).
    Radar,
}

impl ItemKind {
    pub const ALL: [ItemKind; 5] = [
        ItemKind::BombUp,
        ItemKind::FireUp,
        ItemKind::SpeedUp,
        ItemKind::Shield,
        ItemKind::Radar,
    ];
    pub fn as_str(&self) -> &'static str {
        match self {
            ItemKind::BombUp => "bomb_up",
            ItemKind::FireUp => "fire_up",
            ItemKind::SpeedUp => "speed_up",
            ItemKind::Shield => "shield",
            ItemKind::Radar => "radar",
        }
    }
}

/// Request body of `POST <endpoint>` (conventionally `/agent/decide`).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DecideRequest {
    pub protocol_version: String,
    /// `"{match_id}:{player_id}:{round}"`. Identical for retries of the same decision; agents
    /// may use it to deduplicate.
    pub request_id: String,
    pub match_id: String,
    pub round: u32,
    pub player_id: String,
    /// Decision window in milliseconds. Answers arriving later are ignored (default action).
    pub deadline_ms: u64,
    pub observation: Observation,
}

/// Response body expected from an agent.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DecideResponse {
    pub action: String,
    /// Optional short summary of the decision (shown to spectators, truncated). Not a
    /// chain of thought; never required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    /// Free-form metadata, e.g. `{"strategy": "escape"}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// Team modes only: delivered to teammates in their next observation (max 200 chars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_message: Option<String>,
    /// Optional self-reported resource usage for this decision (used by the cost leaderboard).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Usage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
}

/// What a single agent is allowed to know at the start of a round.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Observation {
    pub mode: String,
    pub round: u32,
    pub max_rounds: u32,
    pub remaining_rounds: u32,
    #[serde(rename = "self")]
    pub me: SelfView,
    pub map: MapView,
    pub players: Vec<PlayerView>,
    /// Public events of the previous round that this player could see.
    pub visible_events: Vec<EventView>,
    /// Messages from teammates sent last round (team modes only).
    pub team_messages: Vec<TeamMessage>,
    pub zone: ZoneView,
    pub rules: RulesView,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SelfView {
    pub id: String,
    pub position: Pos,
    pub alive: bool,
    pub team: Option<u8>,
    pub bomb_capacity: u8,
    pub active_bombs: u8,
    pub bomb_range: u8,
    pub speed: u8,
    pub shield: u8,
    pub vision: Option<u8>,
    pub kills: u32,
    pub score: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MapView {
    pub width: i32,
    pub height: i32,
    /// One string per row (`tiles[y].chars().nth(x)`): `#` wall, `+` brick, `.` floor,
    /// `?` unknown (outside vision, only with fog of war). Bombs/items/players are listed
    /// separately.
    pub tiles: Vec<String>,
    pub walls: Vec<Pos>,
    pub bricks: Vec<Pos>,
    pub bombs: Vec<BombView>,
    pub items: Vec<ItemView>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BombView {
    pub id: u32,
    pub position: Pos,
    pub owner: String,
    /// Resolutions left **including the current round**: `fuse == 1` explodes at the end of
    /// this round (unless chained earlier by another explosion).
    pub fuse: u8,
    pub range: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ItemView {
    pub position: Pos,
    #[serde(rename = "type")]
    pub kind: ItemKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlayerView {
    pub id: String,
    pub name: String,
    /// `None` when the player is outside this agent's vision (fog of war) or dead.
    pub position: Option<Pos>,
    pub alive: bool,
    pub team: Option<u8>,
    pub is_teammate: bool,
    pub bomb_range: u8,
    pub speed: u8,
    pub shield: u8,
    pub kills: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EventView {
    pub round: u32,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_id: Option<String>,
    pub data: Value,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TeamMessage {
    pub from: String,
    pub round: u32,
    pub text: String,
}

/// The closing zone (sudden death / survival). Cells outside `[safe_min, safe_max]` are walls.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ZoneView {
    pub enabled: bool,
    pub safe_min: Pos,
    pub safe_max: Pos,
    /// Round whose resolution turns the next ring into walls (anyone standing there dies).
    pub next_shrink_round: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RulesView {
    pub rules_version: String,
    pub bomb_fuse: u8,
    pub max_bomb_capacity: u8,
    pub max_bomb_range: u8,
    pub max_speed: u8,
    pub max_shield: u8,
    pub friendly_fire: bool,
    pub vision_radius: Option<u8>,
    pub decision_timeout_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_actions() {
        assert_eq!(Action::parse(" right "), Some(Action::Right));
        assert_eq!(Action::parse("Bomb"), Some(Action::Bomb));
        assert_eq!(Action::parse("JUMP"), None);
        for a in Action::ALL {
            assert_eq!(Action::parse(a.as_str()), Some(a));
        }
    }

    #[test]
    fn response_optional_fields() {
        let r: DecideResponse = serde_json::from_str(r#"{"action":"UP"}"#).unwrap();
        assert_eq!(r.action, "UP");
        assert!(r.reasoning.is_none());
        let r: DecideResponse = serde_json::from_str(
            r#"{"action":"BOMB","reasoning":"trap","metadata":{"strategy":"attack"},"usage":{"input_tokens":10}}"#,
        )
        .unwrap();
        assert_eq!(r.usage.unwrap().input_tokens, Some(10));
    }

    #[test]
    fn item_kind_serde() {
        assert_eq!(serde_json::to_string(&ItemKind::FireUp).unwrap(), "\"fire_up\"");
    }
}
