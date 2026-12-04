//! Round resolution. The order below is the official rule order (see docs/GAME_RULES.md);
//! every phase is resolved simultaneously for all players so that the internal iteration
//! order never changes an outcome.
//!
//! 1. Agent outcomes (timeouts, invalid actions, forfeits, surrender, team messages)
//! 2. Bomb placement
//! 3. Movement (one sub-step per speed level), item pickup after each sub-step
//! 4. Bomb countdown (bombs placed this round do not tick)
//! 5. Explosions (chain reactions included)
//! 6. Damage and deaths, near misses
//! 7. Brick destruction, destroyed items, item drops
//! 8. Zone shrink
//! 9. End-of-match check, survival bonus, ranking

use crate::config::GameMode;
use crate::event::{DeathCause, EventKind, RankEntry};
use crate::map::Tile;
use crate::state::*;
use agent_protocol::{Action, ItemKind, Pos, TeamMessage};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum StepError {
    #[error("match already finished")]
    Finished,
    #[error("expected {expected} inputs, got {got}")]
    InputCount { expected: usize, got: usize },
}

impl GameState {
    /// Resolves one round. `inputs[i]` belongs to `players[i]`; inputs of eliminated players
    /// are ignored.
    pub fn step(&mut self, inputs: &[TurnInput]) -> Result<(), StepError> {
        if self.is_finished() {
            return Err(StepError::Finished);
        }
        if inputs.len() != self.players.len() {
            return Err(StepError::InputCount { expected: self.players.len(), got: inputs.len() });
        }
        self.round += 1;
        self.last_round_events_start = self.events.len();
        self.flames.clear();
        let round = self.round;
        let start_positions: Vec<Pos> = self.players.iter().map(|p| p.position).collect();

        // 1. Outcomes ------------------------------------------------------------------
        let actions = self.apply_outcomes(inputs);

        // 2. Bomb placement --------------------------------------------------------------
        for i in 0..self.players.len() {
            if !self.players[i].alive || actions[i] != Action::Bomb {
                continue;
            }
            let p = &self.players[i];
            let reason = if p.active_bombs >= p.bomb_capacity {
                Some("no_bomb_capacity")
            } else if self.bomb_at(p.position).is_some() {
                Some("cell_has_bomb")
            } else {
                None
            };
            if let Some(reason) = reason {
                self.players[i].stats.failed_bombs += 1;
                self.emit(Some(i), EventKind::ActionFailed { action: "BOMB".into(), reason: reason.into() });
                continue;
            }
            let id = self.next_bomb_id;
            self.next_bomb_id += 1;
            let (pos, range) = (self.players[i].position, self.players[i].bomb_range);
            self.bombs.push(Bomb { id, owner: i, position: pos, fuse: self.config.bomb_fuse, range, placed_round: round });
            self.players[i].active_bombs += 1;
            self.players[i].stats.bombs_placed += 1;
            self.emit(Some(i), EventKind::BombPlaced { bomb_id: id, position: pos, fuse: self.config.bomb_fuse, range });
        }

        // 3. Movement --------------------------------------------------------------------
        self.resolve_movement(&actions);

        // 4. Countdown -------------------------------------------------------------------
        for b in &mut self.bombs {
            if b.placed_round < round {
                b.fuse = b.fuse.saturating_sub(1);
            }
        }

        // 5-7. Explosions, damage, bricks, items -----------------------------------------
        self.resolve_explosions(&start_positions);

        // 8. Zone ------------------------------------------------------------------------
        self.resolve_zone();

        // 9. End check -------------------------------------------------------------------
        self.check_end();
        Ok(())
    }

    fn apply_outcomes(&mut self, inputs: &[TurnInput]) -> Vec<Action> {
        let mut actions = vec![Action::Stay; self.players.len()];
        let default = self.config.default_action;
        let mut new_inbox = Vec::new();
        for i in 0..self.players.len() {
            if !self.players[i].alive {
                continue;
            }
            let input = &inputs[i];
            let mut action = default;
            match &input.outcome {
                DecisionOutcome::Ok => {
                    self.players[i].consecutive_failures = 0;
                    match input.action {
                        Some(a) => action = a,
                        None => {
                            // Treated as an invalid (missing) action.
                            self.penalize_invalid(i, String::new(), "missing action".into());
                        }
                    }
                }
                DecisionOutcome::Invalid { raw, reason } => {
                    self.players[i].consecutive_failures = 0;
                    self.penalize_invalid(i, raw.clone(), reason.clone());
                }
                DecisionOutcome::Timeout => {
                    self.players[i].consecutive_failures += 1;
                    self.players[i].stats.timeouts += 1;
                    let c = self.players[i].consecutive_failures;
                    self.emit(Some(i), EventKind::PlayerTimeout { consecutive_failures: c });
                    self.check_failures(i);
                }
                DecisionOutcome::Error { error } => {
                    self.players[i].consecutive_failures += 1;
                    self.players[i].stats.errors += 1;
                    let c = self.players[i].consecutive_failures;
                    let error: String = error.chars().take(300).collect();
                    self.emit(Some(i), EventKind::AgentError { error, consecutive_failures: c });
                    self.check_failures(i);
                }
            }
            if !self.players[i].alive {
                continue;
            }
            if action == Action::Surrender {
                self.eliminate(i, DeathCause::Quit, None);
                self.emit(Some(i), EventKind::PlayerQuit {});
                continue;
            }
            self.players[i].last_action = Some(action);
            actions[i] = action;
            if self.config.mode == GameMode::Team {
                if let Some(text) = input.team_message.as_ref().filter(|t| !t.trim().is_empty()) {
                    let text: String = text.chars().take(self.config.team_message_max_chars).collect();
                    new_inbox.push((
                        self.players[i].team,
                        TeamMessage { from: self.players[i].id.clone(), round: self.round, text },
                    ));
                }
            }
        }
        self.inbox = new_inbox;
        actions
    }

    fn penalize_invalid(&mut self, i: usize, raw: String, reason: String) {
        let raw: String = raw.chars().take(120).collect();
        self.players[i].stats.invalid_actions += 1;
        self.players[i].score += self.config.scoring.invalid_action;
        self.emit(Some(i), EventKind::InvalidAction { raw, reason });
    }

    fn check_failures(&mut self, i: usize) {
        let c = self.players[i].consecutive_failures;
        if self.config.unstable_after_failures > 0 && c == self.config.unstable_after_failures {
            self.emit(Some(i), EventKind::AgentUnstable { consecutive_failures: c });
        }
        if self.config.forfeit_after_failures > 0 && c >= self.config.forfeit_after_failures {
            self.eliminate(i, DeathCause::Forfeit, None);
            self.emit(Some(i), EventKind::PlayerForfeited { consecutive_failures: c });
        }
    }

    fn eliminate(&mut self, i: usize, cause: DeathCause, killer: Option<usize>) {
        let killer_id = killer.map(|k| self.players[k].id.clone());
        let p = &mut self.players[i];
        p.alive = false;
        p.death_round = Some(self.round);
        p.death_cause = Some(cause);
        p.killer = killer_id;
    }

    fn blocked_reason(&self, target: Pos) -> Option<&'static str> {
        if !self.map.in_bounds(target) {
            return Some("edge");
        }
        match self.map.get(target) {
            Tile::Wall => return Some("wall"),
            Tile::Brick => return Some("brick"),
            Tile::Floor => {}
        }
        if self.bomb_at(target).is_some() {
            return Some("bomb");
        }
        None
    }

    /// Simultaneous movement. In every sub-step:
    /// * a move into a wall/brick/bomb/out of bounds fails;
    /// * if several players target the same cell, all of them fail;
    /// * two players swapping cells both fail;
    /// * a move into a cell occupied by a player who does not successfully leave it fails
    ///   (propagated until stable, so chains resolve independently of iteration order).
    fn resolve_movement(&mut self, actions: &[Action]) {
        let n = self.players.len();
        let origin: Vec<Pos> = self.players.iter().map(|p| p.position).collect();
        let mut paths: Vec<Vec<Pos>> = vec![Vec::new(); n];
        let mut still_moving: Vec<bool> = (0..n)
            .map(|i| self.players[i].alive && actions[i].delta().is_some())
            .collect();

        for sub in 0..=self.config.max_speed {
            let movers: Vec<usize> = (0..n)
                .filter(|&i| still_moving[i] && self.players[i].alive && self.players[i].speed >= sub)
                .collect();
            if movers.is_empty() {
                break;
            }
            let mut target: BTreeMap<usize, Pos> = BTreeMap::new();
            let mut ok: BTreeMap<usize, bool> = BTreeMap::new();
            let mut reason: BTreeMap<usize, &'static str> = BTreeMap::new();
            for &i in &movers {
                let (dx, dy) = actions[i].delta().unwrap();
                let p = self.players[i].position;
                let t = [p[0] + dx, p[1] + dy];
                target.insert(i, t);
                match self.blocked_reason(t) {
                    Some(r) => {
                        ok.insert(i, false);
                        reason.insert(i, r);
                    }
                    None => {
                        ok.insert(i, true);
                    }
                }
            }
            // Contested targets.
            let mut counts: BTreeMap<Pos, u32> = BTreeMap::new();
            for &i in &movers {
                *counts.entry(target[&i]).or_default() += 1;
            }
            for &i in &movers {
                if counts[&target[&i]] > 1 {
                    ok.insert(i, false);
                    reason.entry(i).or_insert("conflict");
                }
            }
            // Swaps.
            for &a in &movers {
                for &b in &movers {
                    if a < b
                        && target[&a] == self.players[b].position
                        && target[&b] == self.players[a].position
                    {
                        ok.insert(a, false);
                        ok.insert(b, false);
                        reason.entry(a).or_insert("conflict");
                        reason.entry(b).or_insert("conflict");
                    }
                }
            }
            // Occupied targets, propagated to a fixed point.
            loop {
                let mut changed = false;
                for &i in &movers {
                    if !ok[&i] {
                        continue;
                    }
                    if let Some(occ) = self.alive_player_at(target[&i]) {
                        if occ != i && !ok.get(&occ).copied().unwrap_or(false) {
                            ok.insert(i, false);
                            reason.entry(i).or_insert("player");
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            for &i in &movers {
                if ok[&i] {
                    self.players[i].position = target[&i];
                    paths[i].push(target[&i]);
                } else {
                    still_moving[i] = false;
                    if sub == 0 {
                        self.players[i].stats.blocked_moves += 1;
                        let action = actions[i].as_str().to_string();
                        self.emit(Some(i), EventKind::ActionFailed { action, reason: reason[&i].to_string() });
                    }
                }
            }
            // Item pickup after each sub-step.
            for &i in &movers {
                if ok[&i] {
                    self.pickup(i);
                }
            }
        }

        for i in 0..n {
            if !paths[i].is_empty() {
                self.players[i].stats.moves += 1;
                let to = self.players[i].position;
                let path = paths[i].clone();
                self.emit(Some(i), EventKind::PlayerMoved { from: origin[i], to, path });
            }
        }
    }

    fn pickup(&mut self, i: usize) {
        let pos = self.players[i].position;
        let Some(k) = self.items.iter().position(|it| it.position == pos) else { return };
        let item = self.items.remove(k);
        let c = self.config.clone();
        let p = &mut self.players[i];
        match item.kind {
            ItemKind::BombUp => p.bomb_capacity = (p.bomb_capacity + 1).min(c.max_bomb_capacity),
            ItemKind::FireUp => p.bomb_range = (p.bomb_range + 1).min(c.max_bomb_range),
            ItemKind::SpeedUp => p.speed = (p.speed + 1).min(c.max_speed),
            ItemKind::Shield => p.shield = (p.shield + 1).min(c.max_shield),
            ItemKind::Radar => p.vision_bonus = p.vision_bonus.saturating_add(c.radar_bonus),
        }
        p.stats.items_collected += 1;
        p.score += c.scoring.item;
        self.emit(Some(i), EventKind::ItemCollected { position: pos, item: item.kind });
    }

    /// Cells covered by a bomb's blast against the current (pre-explosion) map. Walls stop
    /// the blast and are not included; a brick is included and stops it; bombs and items do
    /// not stop it.
    pub fn blast_cells(&self, center: Pos, range: u8) -> Vec<Pos> {
        let mut cells = vec![center];
        for (dx, dy) in crate::map::DIRS {
            for k in 1..=range as i32 {
                let p = [center[0] + dx * k, center[1] + dy * k];
                match self.map.get(p) {
                    Tile::Wall => break,
                    Tile::Brick => {
                        cells.push(p);
                        break;
                    }
                    Tile::Floor => cells.push(p),
                }
            }
        }
        cells
    }

    fn resolve_explosions(&mut self, start_positions: &[Pos]) {
        // Closure of exploding bombs (fuse 0 plus chain reactions). The closure does not
        // depend on processing order.
        let mut exploding: BTreeSet<u32> = self.bombs.iter().filter(|b| b.fuse == 0).map(|b| b.id).collect();
        if exploding.is_empty() {
            return;
        }
        let mut blasts: BTreeMap<u32, Vec<Pos>> = BTreeMap::new();
        loop {
            let mut added = false;
            for id in exploding.clone() {
                if blasts.contains_key(&id) {
                    continue;
                }
                let b = self.bombs.iter().find(|b| b.id == id).unwrap().clone();
                let cells = self.blast_cells(b.position, b.range);
                for c in &cells {
                    if let Some(other) = self.bomb_at(*c) {
                        if exploding.insert(other.id) {
                            added = true;
                        }
                    }
                }
                blasts.insert(id, cells);
            }
            if !added && blasts.len() == exploding.len() {
                break;
            }
        }

        // Coverage map: cell -> bomb ids (sorted).
        let mut coverage: BTreeMap<Pos, Vec<u32>> = BTreeMap::new();
        for (id, cells) in &blasts {
            for c in cells {
                coverage.entry(*c).or_default().push(*id);
            }
        }
        let owner_of: BTreeMap<u32, usize> = self.bombs.iter().map(|b| (b.id, b.owner)).collect();

        // Bomb exploded events (with chained_by = lowest other exploding bomb covering it).
        for (id, cells) in &blasts {
            let b = self.bombs.iter().find(|b| b.id == *id).unwrap().clone();
            let chained_by = if b.fuse == 0 {
                None
            } else {
                coverage.get(&b.position).and_then(|ids| ids.iter().copied().find(|o| o != id))
            };
            let owner_id = self.players[b.owner].id.clone();
            self.emit(
                Some(b.owner),
                EventKind::BombExploded { bomb_id: *id, owner: owner_id, position: b.position, cells: cells.clone(), chained_by },
            );
        }

        // Effective-bomb bookkeeping.
        let mut effective: BTreeSet<u32> = BTreeSet::new();
        for (cell, ids) in &coverage {
            let is_brick = self.map.get(*cell) == Tile::Brick;
            for id in ids {
                let owner = owner_of[id];
                let hits_enemy = self.players.iter().any(|p| {
                    p.alive && p.position == *cell && p.index != owner && !self.same_team(p.index, owner)
                });
                if is_brick || hits_enemy {
                    effective.insert(*id);
                }
            }
        }
        for id in &effective {
            self.players[owner_of[id]].stats.effective_bombs += 1;
        }

        // Remove exploded bombs.
        for id in &exploding {
            let owner = owner_of[id];
            self.players[owner].active_bombs = self.players[owner].active_bombs.saturating_sub(1);
        }
        self.bombs.retain(|b| !exploding.contains(&b.id));
        self.flames = coverage
            .iter()
            .map(|(p, ids)| Flame { position: *p, bomb_ids: ids.clone() })
            .collect();

        // 6. Damage -------------------------------------------------------------------------
        let mut killed: Vec<(usize, DeathCause, Option<usize>)> = Vec::new();
        for i in 0..self.players.len() {
            let p = &self.players[i];
            if !p.alive {
                continue;
            }
            let Some(ids) = coverage.get(&p.position) else {
                // Near miss: inside this round's blast at the start of the round.
                if let Some(ids) = coverage.get(&start_positions[i]) {
                    let ids = ids.clone();
                    let pos = p.position;
                    let mut owners: Vec<String> = ids.iter().map(|id| self.players[owner_of[id]].id.clone()).collect();
                    owners.sort();
                    owners.dedup();
                    self.players[i].stats.near_misses += 1;
                    self.emit(Some(i), EventKind::NearMiss { position: pos, bomb_ids: ids, owners });
                }
                continue;
            };
            let ids = ids.clone();
            let enemy = ids.iter().copied().find(|id| {
                let o = owner_of[id];
                o != i && !self.same_team(o, i)
            });
            let mate = ids.iter().copied().find(|id| {
                let o = owner_of[id];
                o != i && self.same_team(o, i)
            });
            let first_owner = enemy.or(mate).map(|id| owner_of[&id]);
            // Friendly fire disabled: only teammate/own bombs hit -> no damage from teammates.
            let only_team = enemy.is_none() && mate.is_some();
            let only_self = enemy.is_none() && mate.is_none();
            if only_team && !self.config.friendly_fire {
                continue;
            }
            if self.players[i].shield > 0 {
                self.players[i].shield -= 1;
                self.players[i].stats.shield_saves += 1;
                let (pos, left) = (self.players[i].position, self.players[i].shield);
                let by = first_owner.map(|o| self.players[o].id.clone());
                self.emit(Some(i), EventKind::PlayerDamaged { by, position: pos, shield_left: left });
                continue;
            }
            let cause = if enemy.is_some() {
                DeathCause::Bomb
            } else if only_self {
                DeathCause::SelfBomb
            } else {
                DeathCause::TeamBomb
            };
            killed.push((i, cause, first_owner));
        }
        for (i, cause, killer) in killed {
            self.eliminate(i, cause, killer);
            let s = self.config.scoring.clone();
            match cause {
                DeathCause::Bomb => {
                    let k = killer.unwrap();
                    self.players[k].kills += 1;
                    self.players[k].score += s.kill;
                }
                DeathCause::TeamBomb => {
                    let k = killer.unwrap();
                    self.players[k].stats.team_kills += 1;
                    self.players[k].score += s.team_kill;
                }
                DeathCause::SelfBomb => {
                    self.players[i].stats.suicides += 1;
                    self.players[i].score += s.suicide;
                }
                _ => {}
            }
            let killer_id = killer.map(|k| self.players[k].id.clone());
            let pos = self.players[i].position;
            self.emit(Some(i), EventKind::PlayerKilled { killer: killer_id, cause, position: pos });
        }

        // 7. Items in flames are destroyed, bricks break, drops spawn -----------------------
        let burnt: Vec<Item> = self.items.iter().filter(|it| coverage.contains_key(&it.position)).cloned().collect();
        self.items.retain(|it| !coverage.contains_key(&it.position));
        for it in burnt {
            self.emit(None, EventKind::ItemDestroyed { position: it.position, item: it.kind });
        }
        let weights = self.config.item_weights.as_table();
        let weight_values: Vec<u32> = weights.iter().map(|(_, w)| *w).collect();
        for (cell, ids) in &coverage {
            if self.map.get(*cell) != Tile::Brick {
                continue;
            }
            self.map.set(*cell, Tile::Floor);
            let owner = owner_of[&ids[0]];
            self.players[owner].stats.bricks_destroyed += 1;
            self.players[owner].score += self.config.scoring.brick;
            let by = self.players[owner].id.clone();
            self.emit(Some(owner), EventKind::BrickDestroyed { position: *cell, by });
            if self.rng.chance_pct(self.config.item_drop_pct) {
                if let Some(k) = self.rng.weighted(&weight_values) {
                    let kind = weights[k].0;
                    self.items.push(Item { position: *cell, kind });
                    self.emit(None, EventKind::ItemSpawned { position: *cell, item: kind });
                }
            }
        }
    }

    pub fn same_team(&self, a: usize, b: usize) -> bool {
        match (self.players[a].team, self.players[b].team) {
            (Some(x), Some(y)) => x == y,
            _ => false,
        }
    }

    fn resolve_zone(&mut self) {
        if !self.zone.enabled || self.zone.next_shrink_round != Some(self.round) {
            return;
        }
        let (min, max) = (self.zone.safe_min, self.zone.safe_max);
        let mut ring = Vec::new();
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                if x == min[0] || x == max[0] || y == min[1] || y == max[1] {
                    ring.push([x, y]);
                }
            }
        }
        for c in &ring {
            self.map.set(*c, Tile::Wall);
        }
        let ring_set: BTreeSet<Pos> = ring.iter().copied().collect();
        let removed: Vec<Bomb> = self.bombs.iter().filter(|b| ring_set.contains(&b.position)).cloned().collect();
        for b in &removed {
            self.players[b.owner].active_bombs = self.players[b.owner].active_bombs.saturating_sub(1);
        }
        self.bombs.retain(|b| !ring_set.contains(&b.position));
        self.items.retain(|it| !ring_set.contains(&it.position));
        let new_min = [min[0] + 1, min[1] + 1];
        let new_max = [max[0] - 1, max[1] - 1];
        self.zone.safe_min = new_min;
        self.zone.safe_max = new_max;
        let side = (new_max[0] - new_min[0] + 1).min(new_max[1] - new_min[1] + 1);
        self.zone.next_shrink_round =
            if side - 2 >= self.config.min_zone_size { Some(self.round + self.config.shrink_interval) } else { None };
        self.emit(None, EventKind::ZoneShrunk { safe_min: new_min, safe_max: new_max, cells: ring.clone() });
        for i in 0..self.players.len() {
            if self.players[i].alive && ring_set.contains(&self.players[i].position) {
                self.eliminate(i, DeathCause::Zone, None);
                let pos = self.players[i].position;
                self.emit(Some(i), EventKind::PlayerKilled { killer: None, cause: DeathCause::Zone, position: pos });
            }
        }
    }

    fn check_end(&mut self) {
        let alive: Vec<usize> = (0..self.players.len()).filter(|&i| self.players[i].alive).collect();
        let max_reached = self.round >= self.config.max_rounds;
        let (finished, reason) = match self.config.mode {
            GameMode::Survival => (alive.is_empty() || max_reached, if alive.is_empty() { "eliminated" } else { "max_rounds" }),
            GameMode::Ffa => {
                if alive.len() <= 1 {
                    (true, if alive.is_empty() { "all_eliminated" } else { "last_survivor" })
                } else {
                    (max_reached, "max_rounds")
                }
            }
            GameMode::Team => {
                let teams: BTreeSet<Option<u8>> = alive.iter().map(|&i| self.players[i].team).collect();
                if teams.len() <= 1 {
                    (true, if teams.is_empty() { "all_eliminated" } else { "last_team" })
                } else {
                    (max_reached, "max_rounds")
                }
            }
        };
        if !finished {
            return;
        }
        for &i in &alive {
            self.players[i].score += self.config.scoring.survive;
        }
        let ranking = self.compute_ranking();
        let rank1: Vec<&RankEntry> = ranking.iter().filter(|r| r.rank == 1).collect();
        let (winner, winning_team, draw) = match self.config.mode {
            GameMode::Team => {
                let teams: BTreeSet<Option<u8>> = rank1.iter().map(|r| r.team).collect();
                if teams.len() == 1 {
                    (None, *teams.iter().next().unwrap(), false)
                } else {
                    (None, None, true)
                }
            }
            GameMode::Survival => (None, None, false),
            GameMode::Ffa => {
                if rank1.len() == 1 {
                    (Some(rank1[0].player_id.clone()), None, false)
                } else {
                    (None, None, true)
                }
            }
        };
        let result = MatchResult {
            winner: winner.clone(),
            winning_team,
            draw,
            reason: reason.to_string(),
            final_round: self.round,
            ranking: ranking.clone(),
        };
        self.status = MatchStatus::Finished;
        self.result = Some(result);
        self.emit(None, EventKind::MatchFinished { winner, winning_team, draw, reason: reason.into(), ranking });
    }

    /// Ranking with ties (competition ranking "1, 2, 2, 4").
    /// FFA/Survival key: alive, survival rounds, shield, kills, score.
    /// Team: teams ranked by (alive members, last death round, kills, score); members share it.
    pub fn compute_ranking(&self) -> Vec<RankEntry> {
        let n = self.players.len();
        // Players eliminated in the same round tie (simultaneous death = draw); kills and
        // score only separate players that are still alive.
        let player_key = |i: usize| {
            let p = &self.players[i];
            if p.alive {
                (true, self.survival_rounds(i), p.shield, p.kills, p.score)
            } else {
                (false, self.survival_rounds(i), 0, 0, 0)
            }
        };
        let mut keys: Vec<(usize, (bool, u32, u8, u32, i32))> = Vec::with_capacity(n);
        if self.config.mode == GameMode::Team {
            let mut team_keys: BTreeMap<u8, (bool, u32, u8, u32, i32)> = BTreeMap::new();
            for i in 0..n {
                let t = self.players[i].team.unwrap_or(0);
                let k = player_key(i);
                let e = team_keys.entry(t).or_insert((false, 0, 0, 0, 0));
                e.0 |= k.0;
                e.1 = e.1.max(k.1);
                e.2 = e.2.saturating_add(if k.0 { 1 } else { 0 }); // alive members
                e.3 += k.3;
                e.4 += k.4;
            }
            for i in 0..n {
                let t = self.players[i].team.unwrap_or(0);
                let tk = team_keys[&t];
                // alive, alive members, last survival; kills/score only for surviving teams.
                let (kills, score) = if tk.0 { (tk.3, tk.4) } else { (0, 0) };
                keys.push((i, (tk.0, tk.2 as u32 * 10_000 + tk.1, 0, kills, score)));
            }
        } else {
            for i in 0..n {
                keys.push((i, player_key(i)));
            }
        }
        keys.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut out = Vec::with_capacity(n);
        for (pos, (i, k)) in keys.iter().enumerate() {
            let rank = keys.iter().position(|(_, k2)| k2 == k).unwrap_or(pos) as u32 + 1;
            out.push(self.rank_entry(*i, rank));
        }
        out
    }
}
