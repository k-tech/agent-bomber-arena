//! Agent Bomber Arena game core: deterministic, engine-only, no I/O.

pub mod config;
pub mod event;
pub mod map;
pub mod observe;
pub mod rng;
pub mod simulation;
pub mod state;

pub use config::{ConfigError, GameMode, MapStyle, RulesConfig, RULES_VERSION};
pub use event::{DeathCause, EventKind, GameEvent, RankEntry};
pub use map::{GameMap, Tile};
pub use observe::{event_view, BoardFrame, PlayerFrame};
pub use simulation::StepError;
pub use state::{
    Bomb, DecisionOutcome, GameState, Item, MatchResult, MatchStatus, Player, PlayerSpec, PlayerStats,
    TurnInput,
};
