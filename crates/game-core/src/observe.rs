//! Observation (what one agent may know) and spectator frames (what viewers see).
//! GameState and Observation are deliberately separate types: agents never get the RNG,
//! other agents' connection problems or anything outside their vision.

use crate::event::GameEvent;
use crate::map::Tile;
use crate::state::{GameState, MatchResult, PlayerStats};
use agent_protocol::*;
use serde::{Deserialize, Serialize};

impl GameState {
    fn vision_of(&self, i: usize) -> Option<i32> {
        self.config.vision_radius.map(|r| r as i32 + self.players[i].vision_bonus as i32)
    }

    fn visible(&self, i: usize, p: Pos) -> bool {
        match self.vision_of(i) {
            None => true,
            Some(r) => {
                let me = self.players[i].position;
                (me[0] - p[0]).abs().max((me[1] - p[1]).abs()) <= r
            }
        }
    }

    /// Builds the observation for player `i` at the start of the next round.
    pub fn observe(&self, i: usize) -> Observation {
        let me = &self.players[i];
        let w = self.map.width;
        let h = self.map.height;
        let mut tiles = Vec::with_capacity(h as usize);
        let mut walls = Vec::new();
        let mut bricks = Vec::new();
        for y in 0..h {
            let mut row = String::with_capacity(w as usize);
            for x in 0..w {
                let t = self.map.get([x, y]);
                // Walls are static public knowledge; bricks need vision.
                if t == Tile::Wall {
                    walls.push([x, y]);
                    row.push('#');
                } else if !self.visible(i, [x, y]) {
                    row.push('?');
                } else {
                    if t == Tile::Brick {
                        bricks.push([x, y]);
                    }
                    row.push(t.glyph());
                }
            }
            tiles.push(row);
        }
        let bombs = self
            .bombs
            .iter()
            .filter(|b| self.visible(i, b.position))
            .map(|b| BombView {
                id: b.id,
                position: b.position,
                owner: self.players[b.owner].id.clone(),
                fuse: b.fuse,
                range: b.range,
            })
            .collect();
        let items = self
            .items
            .iter()
            .filter(|it| self.visible(i, it.position))
            .map(|it| ItemView { position: it.position, kind: it.kind })
            .collect();
        let players = self
            .players
            .iter()
            .filter(|p| p.index != i)
            .map(|p| PlayerView {
                id: p.id.clone(),
                name: p.name.clone(),
                position: if p.alive && self.visible(i, p.position) { Some(p.position) } else { None },
                alive: p.alive,
                team: p.team,
                is_teammate: self.same_team(i, p.index),
                bomb_range: p.bomb_range,
                speed: p.speed,
                shield: p.shield,
                kills: p.kills,
            })
            .collect();
        let visible_events = self
            .last_round_events()
            .iter()
            .filter(|e| {
                let own = e.player_id.as_deref() == Some(me.id.as_str());
                if e.kind.is_private() {
                    return own;
                }
                own || e.kind.position().map(|p| self.visible(i, p)).unwrap_or(true)
            })
            .map(|e| event_view(e))
            .collect();
        let team_messages = match me.team {
            Some(t) => self
                .inbox
                .iter()
                .filter(|(team, m)| *team == Some(t) && m.from != me.id)
                .map(|(_, m)| m.clone())
                .collect(),
            None => Vec::new(),
        };
        Observation {
            mode: self.config.mode.as_str().to_string(),
            round: self.round + 1,
            max_rounds: self.config.max_rounds,
            remaining_rounds: self.config.max_rounds.saturating_sub(self.round),
            me: SelfView {
                id: me.id.clone(),
                position: me.position,
                alive: me.alive,
                team: me.team,
                bomb_capacity: me.bomb_capacity,
                active_bombs: me.active_bombs,
                bomb_range: me.bomb_range,
                speed: me.speed,
                shield: me.shield,
                vision: self.vision_of(i).map(|v| v.clamp(0, 255) as u8),
                kills: me.kills,
                score: me.score,
            },
            map: MapView { width: w, height: h, tiles, walls, bricks, bombs, items },
            players,
            visible_events,
            team_messages,
            zone: ZoneView {
                enabled: self.zone.enabled,
                safe_min: self.zone.safe_min,
                safe_max: self.zone.safe_max,
                next_shrink_round: self.zone.next_shrink_round,
            },
            rules: RulesView {
                rules_version: self.config.rules_version.clone(),
                bomb_fuse: self.config.bomb_fuse,
                max_bomb_capacity: self.config.max_bomb_capacity,
                max_bomb_range: self.config.max_bomb_range,
                max_speed: self.config.max_speed,
                max_shield: self.config.max_shield,
                friendly_fire: self.config.friendly_fire,
                vision_radius: self.config.vision_radius,
                decision_timeout_ms: self.config.decision_timeout_ms,
            },
        }
    }

    /// Full-information view for spectators and replays.
    pub fn board_frame(&self) -> BoardFrame {
        BoardFrame {
            round: self.round,
            width: self.map.width,
            height: self.map.height,
            tiles: self.map.rows(),
            bombs: self
                .bombs
                .iter()
                .map(|b| BombView {
                    id: b.id,
                    position: b.position,
                    owner: self.players[b.owner].id.clone(),
                    fuse: b.fuse,
                    range: b.range,
                })
                .collect(),
            items: self.items.iter().map(|it| ItemView { position: it.position, kind: it.kind }).collect(),
            flames: self.flames.iter().map(|f| f.position).collect(),
            players: self
                .players
                .iter()
                .map(|p| PlayerFrame {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    team: p.team,
                    position: p.position,
                    alive: p.alive,
                    bomb_capacity: p.bomb_capacity,
                    active_bombs: p.active_bombs,
                    bomb_range: p.bomb_range,
                    speed: p.speed,
                    shield: p.shield,
                    kills: p.kills,
                    score: p.score,
                    last_action: p.last_action.map(|a| a.as_str().to_string()),
                    death_round: p.death_round,
                    death_cause: p.death_cause.map(|c| serde_json::to_value(c).unwrap().as_str().unwrap().to_string()),
                    stats: p.stats.clone(),
                })
                .collect(),
            zone: ZoneView {
                enabled: self.zone.enabled,
                safe_min: self.zone.safe_min,
                safe_max: self.zone.safe_max,
                next_shrink_round: self.zone.next_shrink_round,
            },
            events: self.last_round_events().to_vec(),
            finished: self.is_finished(),
            result: self.result.clone(),
        }
    }
}

pub fn event_view(e: &GameEvent) -> EventView {
    EventView {
        round: e.round,
        kind: e.kind.type_name().to_string(),
        player_id: e.player_id.clone(),
        data: serde_json::to_value(&e.kind)
            .ok()
            .and_then(|v| v.get("data").cloned())
            .unwrap_or(serde_json::Value::Null),
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlayerFrame {
    pub id: String,
    pub name: String,
    pub team: Option<u8>,
    pub position: Pos,
    pub alive: bool,
    pub bomb_capacity: u8,
    pub active_bombs: u8,
    pub bomb_range: u8,
    pub speed: u8,
    pub shield: u8,
    pub kills: u32,
    pub score: i32,
    pub last_action: Option<String>,
    pub death_round: Option<u32>,
    pub death_cause: Option<String>,
    pub stats: PlayerStats,
}

/// Spectator snapshot of one board after a resolution.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BoardFrame {
    pub round: u32,
    pub width: i32,
    pub height: i32,
    pub tiles: Vec<String>,
    pub bombs: Vec<BombView>,
    pub items: Vec<ItemView>,
    pub flames: Vec<Pos>,
    pub players: Vec<PlayerFrame>,
    pub zone: ZoneView,
    pub events: Vec<GameEvent>,
    pub finished: bool,
    pub result: Option<MatchResult>,
}
