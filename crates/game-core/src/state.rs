//! Internal, authoritative game state. Never sent to agents as-is (see `observe`).

use crate::config::{ConfigError, GameMode, RulesConfig};
use crate::event::{DeathCause, EventKind, GameEvent, RankEntry};
use crate::map::{self, GameMap};
use crate::rng::MatchRng;
use agent_protocol::{Action, ItemKind, Pos, TeamMessage};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlayerSpec {
    pub id: String,
    pub name: String,
    pub team: Option<u8>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PlayerStats {
    pub bombs_placed: u32,
    /// Bombs whose blast destroyed a brick or reached an opponent.
    pub effective_bombs: u32,
    pub bricks_destroyed: u32,
    pub items_collected: u32,
    pub suicides: u32,
    pub team_kills: u32,
    pub shield_saves: u32,
    pub near_misses: u32,
    pub blocked_moves: u32,
    pub failed_bombs: u32,
    pub invalid_actions: u32,
    pub timeouts: u32,
    pub errors: u32,
    pub moves: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Player {
    pub id: String,
    pub name: String,
    pub index: usize,
    pub team: Option<u8>,
    pub spawn: Pos,
    pub position: Pos,
    pub alive: bool,
    pub bomb_capacity: u8,
    pub bomb_range: u8,
    pub active_bombs: u8,
    pub speed: u8,
    pub shield: u8,
    pub vision_bonus: u8,
    pub kills: u32,
    pub score: i32,
    pub death_round: Option<u32>,
    pub death_cause: Option<DeathCause>,
    pub killer: Option<String>,
    pub consecutive_failures: u32,
    pub last_action: Option<Action>,
    pub stats: PlayerStats,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bomb {
    pub id: u32,
    pub owner: usize,
    pub position: Pos,
    pub fuse: u8,
    pub range: u8,
    pub placed_round: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub position: Pos,
    pub kind: ItemKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Flame {
    pub position: Pos,
    pub bomb_ids: Vec<u32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MatchStatus {
    Running,
    Finished,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Zone {
    pub enabled: bool,
    pub safe_min: Pos,
    pub safe_max: Pos,
    pub next_shrink_round: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MatchResult {
    pub winner: Option<String>,
    pub winning_team: Option<u8>,
    pub draw: bool,
    pub reason: String,
    pub final_round: u32,
    pub ranking: Vec<RankEntry>,
}

/// How the arena obtained a player's action this round. Part of the replay log so that
/// penalties and forfeits replay exactly.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DecisionOutcome {
    #[default]
    Ok,
    Timeout,
    Invalid { raw: String, reason: String },
    Error { error: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct TurnInput {
    /// The agent's action. Ignored (replaced by `default_action`) unless `outcome` is `Ok`.
    pub action: Option<Action>,
    #[serde(default)]
    pub outcome: DecisionOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_message: Option<String>,
}

impl TurnInput {
    pub fn act(action: Action) -> Self {
        Self { action: Some(action), outcome: DecisionOutcome::Ok, team_message: None }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GameState {
    pub match_id: String,
    pub seed: u64,
    pub config: RulesConfig,
    /// Number of resolved rounds. The next resolution is round `round + 1`.
    pub round: u32,
    pub map: GameMap,
    pub players: Vec<Player>,
    pub bombs: Vec<Bomb>,
    pub items: Vec<Item>,
    /// Blast cells of the last resolved round (flames last exactly one resolution).
    pub flames: Vec<Flame>,
    pub zone: Zone,
    pub status: MatchStatus,
    pub result: Option<MatchResult>,
    /// Team messages sent during the last resolution, delivered in the next observation.
    pub inbox: Vec<(Option<u8>, TeamMessage)>,
    /// Full event log.
    pub events: Vec<GameEvent>,
    /// Index in `events` where the last resolved round's events start.
    pub last_round_events_start: usize,
    pub next_bomb_id: u32,
    pub next_event_id: u64,
    pub rng: MatchRng,
}

impl GameState {
    pub fn new(
        match_id: &str,
        config: RulesConfig,
        seed: u64,
        specs: &[PlayerSpec],
    ) -> Result<Self, ConfigError> {
        config.validate()?;
        if specs.is_empty() || specs.len() > config.max_players() {
            return Err(ConfigError::Invalid(format!(
                "player count must be within 1..={}",
                config.max_players()
            )));
        }
        if config.mode != GameMode::Survival && specs.len() < 2 {
            return Err(ConfigError::Invalid("at least 2 players are required".into()));
        }
        if config.mode == GameMode::Survival && specs.len() != 1 {
            return Err(ConfigError::Invalid("a survival lane has exactly one player".into()));
        }
        let mut ids: Vec<&str> = specs.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        if ids.len() != specs.len() {
            return Err(ConfigError::Invalid("duplicate player id".into()));
        }
        if config.mode == GameMode::Team {
            let mut teams: Vec<u8> = Vec::new();
            for s in specs {
                match s.team {
                    Some(t) => teams.push(t),
                    None => return Err(ConfigError::Invalid("team mode needs a team for every player".into())),
                }
            }
            teams.sort();
            teams.dedup();
            if teams.len() < 2 {
                return Err(ConfigError::Invalid("team mode needs at least 2 teams".into()));
            }
        }

        let mut rng = MatchRng::new(seed);
        let (map, spawns) = map::generate(&config, specs.len(), &mut rng);
        let players = specs
            .iter()
            .enumerate()
            .map(|(i, s)| Player {
                id: s.id.clone(),
                name: s.name.clone(),
                index: i,
                team: if config.mode == GameMode::Team { s.team } else { None },
                spawn: spawns[i],
                position: spawns[i],
                alive: true,
                bomb_capacity: config.initial_bomb_capacity,
                bomb_range: config.initial_bomb_range,
                active_bombs: 0,
                speed: config.initial_speed,
                shield: config.initial_shield,
                vision_bonus: 0,
                kills: 0,
                score: 0,
                death_round: None,
                death_cause: None,
                killer: None,
                consecutive_failures: 0,
                last_action: None,
                stats: PlayerStats::default(),
            })
            .collect();
        let zone = Zone {
            enabled: config.shrink_start_round.is_some(),
            safe_min: [1, 1],
            safe_max: [config.width - 2, config.height - 2],
            next_shrink_round: config.shrink_start_round,
        };
        let mut st = GameState {
            match_id: match_id.to_string(),
            seed,
            config,
            round: 0,
            map,
            players,
            bombs: Vec::new(),
            items: Vec::new(),
            flames: Vec::new(),
            zone,
            status: MatchStatus::Running,
            result: None,
            inbox: Vec::new(),
            events: Vec::new(),
            last_round_events_start: 0,
            next_bomb_id: 1,
            next_event_id: 1,
            rng,
        };
        let kind = EventKind::MatchStarted {
            seed,
            mode: st.config.mode.as_str().to_string(),
            players: st.players.iter().map(|p| p.id.clone()).collect(),
        };
        st.emit(None, kind);
        Ok(st)
    }

    /// Builds a state from an explicit layout (`#` wall, `+` brick, `.` floor). Used by rule
    /// tests and scenario tools. Zone is disabled unless `config.shrink_start_round` is set.
    pub fn sandbox(rows: &[&str], config: RulesConfig, players: &[(&str, Pos, Option<u8>)]) -> Self {
        let specs: Vec<PlayerSpec> = players
            .iter()
            .map(|(id, _, team)| PlayerSpec { id: id.to_string(), name: id.to_string(), team: *team })
            .collect();
        let mut cfg = config;
        let map = GameMap::from_rows(rows);
        cfg.width = map.width;
        cfg.height = map.height;
        let mut st = if cfg.mode == GameMode::Survival && specs.len() == 1 || specs.len() >= 2 {
            GameState::new("sandbox", cfg, 0, &specs).expect("valid sandbox")
        } else {
            panic!("invalid sandbox players")
        };
        st.map = map;
        for (i, (_, pos, _)) in players.iter().enumerate() {
            st.players[i].position = *pos;
            st.players[i].spawn = *pos;
        }
        st
    }

    pub(crate) fn emit(&mut self, player: Option<usize>, kind: EventKind) {
        let ev = GameEvent {
            event_id: self.next_event_id,
            round: self.round,
            player_id: player.map(|i| self.players[i].id.clone()),
            kind,
        };
        self.next_event_id += 1;
        self.events.push(ev);
    }

    pub fn is_finished(&self) -> bool {
        self.status == MatchStatus::Finished
    }

    pub fn player_index(&self, id: &str) -> Option<usize> {
        self.players.iter().position(|p| p.id == id)
    }

    pub fn bomb_at(&self, p: Pos) -> Option<&Bomb> {
        self.bombs.iter().find(|b| b.position == p)
    }

    pub fn alive_player_at(&self, p: Pos) -> Option<usize> {
        self.players.iter().position(|pl| pl.alive && pl.position == p)
    }

    /// Events produced by the most recent resolution.
    pub fn last_round_events(&self) -> &[GameEvent] {
        &self.events[self.last_round_events_start..]
    }

    pub fn remaining_rounds(&self) -> u32 {
        self.config.max_rounds.saturating_sub(self.round)
    }

    /// Survival rounds of a player: rounds survived so far, or until death.
    pub fn survival_rounds(&self, i: usize) -> u32 {
        let p = &self.players[i];
        match p.death_round {
            Some(r) => r.saturating_sub(1),
            None => self.round,
        }
    }

    /// Stable 64-bit FNV-1a hash of the full state, used to prove replays are identical.
    pub fn state_hash(&self) -> String {
        let bytes = serde_json::to_vec(self).expect("state serializes");
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        format!("{h:016x}")
    }

    pub fn result(&self) -> Option<&MatchResult> {
        self.result.as_ref()
    }

    pub fn rank_entry(&self, i: usize, rank: u32) -> RankEntry {
        let p = &self.players[i];
        RankEntry {
            player_id: p.id.clone(),
            rank,
            team: p.team,
            alive: p.alive,
            kills: p.kills,
            score: p.score,
            survival_rounds: self.survival_rounds(i),
            death_cause: p.death_cause,
        }
    }
}
