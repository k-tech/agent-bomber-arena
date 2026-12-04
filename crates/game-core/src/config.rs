//! Match rules. Every gameplay parameter lives here; nothing is hard-coded in the engine.

use agent_protocol::{Action, ItemKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const RULES_VERSION: &str = "1.0";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    /// Free for all: last survivor wins.
    Ffa,
    /// Preset teams: last team standing wins.
    Team,
    /// Every agent plays alone on an identical map while the zone closes in.
    Survival,
}

impl GameMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            GameMode::Ffa => "ffa",
            GameMode::Team => "team",
            GameMode::Survival => "survival",
        }
    }
    pub fn parse(s: &str) -> Option<GameMode> {
        match s {
            "ffa" => Some(GameMode::Ffa),
            "team" => Some(GameMode::Team),
            "survival" => Some(GameMode::Survival),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MapStyle {
    /// Border + pillar grid.
    Classic,
    /// Pillar grid plus extra indestructible walls forming corridors.
    Maze,
    /// Sparse pillars, wide lanes.
    Open,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ItemWeights {
    pub bomb_up: u32,
    pub fire_up: u32,
    pub speed_up: u32,
    pub shield: u32,
    pub radar: u32,
}

impl Default for ItemWeights {
    fn default() -> Self {
        Self { bomb_up: 30, fire_up: 30, speed_up: 15, shield: 12, radar: 0 }
    }
}

impl ItemWeights {
    pub fn as_table(&self) -> [(ItemKind, u32); 5] {
        [
            (ItemKind::BombUp, self.bomb_up),
            (ItemKind::FireUp, self.fire_up),
            (ItemKind::SpeedUp, self.speed_up),
            (ItemKind::Shield, self.shield),
            (ItemKind::Radar, self.radar),
        ]
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ScoreRules {
    pub survive: i32,
    pub kill: i32,
    pub brick: i32,
    pub item: i32,
    pub zone_control: i32,
    pub suicide: i32,
    pub team_kill: i32,
    pub invalid_action: i32,
}

impl Default for ScoreRules {
    fn default() -> Self {
        Self {
            survive: 100,
            kill: 30,
            brick: 2,
            item: 5,
            zone_control: 10,
            suicide: -15,
            team_kill: -15,
            invalid_action: -2,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct RulesConfig {
    pub rules_version: String,
    pub mode: GameMode,
    pub width: i32,
    pub height: i32,
    pub map_style: MapStyle,
    /// Chance (0-100) that a free, non-protected floor cell starts as a brick.
    pub brick_density_pct: u32,
    pub max_rounds: u32,
    pub decision_timeout_ms: u64,
    /// Action applied on timeout / invalid response / agent error.
    pub default_action: Action,
    pub bomb_fuse: u8,
    pub initial_bomb_capacity: u8,
    pub initial_bomb_range: u8,
    pub initial_speed: u8,
    pub initial_shield: u8,
    pub max_bomb_capacity: u8,
    pub max_bomb_range: u8,
    pub max_speed: u8,
    pub max_shield: u8,
    /// Chance (0-100) that a destroyed brick drops an item.
    pub item_drop_pct: u32,
    pub item_weights: ItemWeights,
    pub friendly_fire: bool,
    /// Fog of war: Chebyshev vision radius. `None` = full information.
    pub vision_radius: Option<u8>,
    pub radar_bonus: u8,
    /// Round whose resolution shrinks the zone for the first time. `None` disables the zone.
    pub shrink_start_round: Option<u32>,
    pub shrink_interval: u32,
    /// The zone stops shrinking when the safe area side would drop below this.
    pub min_zone_size: i32,
    pub scoring: ScoreRules,
    /// Consecutive timeouts/errors before an `agent_unstable` event.
    pub unstable_after_failures: u32,
    /// Consecutive timeouts/errors before the player forfeits. 0 disables forfeits.
    pub forfeit_after_failures: u32,
    pub team_message_max_chars: usize,
}

impl Default for RulesConfig {
    fn default() -> Self {
        Self::for_mode(GameMode::Ffa)
    }
}

impl RulesConfig {
    pub fn for_mode(mode: GameMode) -> Self {
        let mut c = RulesConfig {
            rules_version: RULES_VERSION.to_string(),
            mode,
            width: 15,
            height: 15,
            map_style: MapStyle::Classic,
            brick_density_pct: 60,
            max_rounds: 120,
            decision_timeout_ms: 5000,
            default_action: Action::Stay,
            bomb_fuse: 3,
            initial_bomb_capacity: 1,
            initial_bomb_range: 2,
            initial_speed: 0,
            initial_shield: 0,
            max_bomb_capacity: 8,
            max_bomb_range: 8,
            max_speed: 1,
            max_shield: 1,
            item_drop_pct: 35,
            item_weights: ItemWeights::default(),
            friendly_fire: true,
            vision_radius: None,
            radar_bonus: 3,
            shrink_start_round: Some(80),
            shrink_interval: 5,
            min_zone_size: 3,
            scoring: ScoreRules::default(),
            unstable_after_failures: 3,
            forfeit_after_failures: 5,
            team_message_max_chars: 200,
        };
        if mode == GameMode::Survival {
            c.shrink_start_round = Some(30);
            c.shrink_interval = 8;
            c.max_rounds = 120;
        }
        c
    }

    /// Mode defaults, then any keys present in `overrides` (a JSON object) replace them.
    pub fn from_overrides(mode: GameMode, overrides: &Value) -> Result<Self, ConfigError> {
        let mut base = serde_json::to_value(Self::for_mode(mode)).expect("config serializes");
        if let Some(obj) = overrides.as_object() {
            merge(&mut base, overrides);
            if obj.contains_key("mode") && obj["mode"] != Value::String(mode.as_str().into()) {
                return Err(ConfigError::Invalid("mode in overrides does not match".into()));
            }
        } else if !overrides.is_null() {
            return Err(ConfigError::Invalid("config overrides must be an object".into()));
        }
        let cfg: RulesConfig =
            serde_json::from_value(base).map_err(|e| ConfigError::Invalid(e.to_string()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError::Invalid(m.to_string()));
        if self.rules_version != RULES_VERSION {
            return bad("unsupported rules_version");
        }
        if !(7..=31).contains(&self.width) || !(7..=31).contains(&self.height) {
            return bad("width/height must be within 7..=31");
        }
        if self.width % 2 == 0 || self.height % 2 == 0 {
            return bad("width/height must be odd");
        }
        if self.brick_density_pct > 95 || self.item_drop_pct > 100 {
            return bad("percentages out of range");
        }
        if self.max_rounds == 0 || self.max_rounds > 2000 {
            return bad("max_rounds must be within 1..=2000");
        }
        if !(100..=60_000).contains(&self.decision_timeout_ms) {
            return bad("decision_timeout_ms must be within 100..=60000");
        }
        if self.bomb_fuse == 0 || self.bomb_fuse > 10 {
            return bad("bomb_fuse must be within 1..=10");
        }
        if self.initial_bomb_capacity == 0 || self.initial_bomb_range == 0 {
            return bad("initial bomb capacity/range must be >= 1");
        }
        if self.initial_bomb_capacity > self.max_bomb_capacity
            || self.initial_bomb_range > self.max_bomb_range
            || self.initial_speed > self.max_speed
            || self.initial_shield > self.max_shield
        {
            return bad("initial values exceed their maximum");
        }
        if self.max_speed > 3 {
            return bad("max_speed must be <= 3");
        }
        if self.shrink_interval == 0 {
            return bad("shrink_interval must be >= 1");
        }
        if self.min_zone_size < 1 {
            return bad("min_zone_size must be >= 1");
        }
        if matches!(self.default_action, Action::Bomb | Action::Surrender) {
            return bad("default_action must be a passive action");
        }
        Ok(())
    }

    pub fn max_players(&self) -> usize {
        8
    }
}

fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                match b.get_mut(k) {
                    Some(slot) if slot.is_object() && v.is_object() => merge(slot, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ConfigError {
    #[error("invalid config: {0}")]
    Invalid(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn overrides_merge() {
        let c = RulesConfig::from_overrides(
            GameMode::Ffa,
            &json!({"max_rounds": 50, "scoring": {"kill": 50}, "map_style": "maze"}),
        )
        .unwrap();
        assert_eq!(c.max_rounds, 50);
        assert_eq!(c.scoring.kill, 50);
        assert_eq!(c.scoring.survive, 100);
        assert_eq!(c.map_style, MapStyle::Maze);
    }

    #[test]
    fn rejects_bad_values() {
        assert!(RulesConfig::from_overrides(GameMode::Ffa, &json!({"width": 14})).is_err());
        assert!(RulesConfig::from_overrides(GameMode::Ffa, &json!({"bomb_fuse": 0})).is_err());
        assert!(RulesConfig::from_overrides(GameMode::Ffa, &json!({"default_action": "BOMB"})).is_err());
        assert!(RulesConfig::from_overrides(GameMode::Ffa, &json!([1])).is_err());
    }

    #[test]
    fn survival_defaults() {
        let c = RulesConfig::for_mode(GameMode::Survival);
        assert_eq!(c.shrink_start_round, Some(30));
    }
}
