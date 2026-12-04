//! Grid map and seeded map generation.

use crate::config::{MapStyle, RulesConfig};
use crate::rng::MatchRng;
use agent_protocol::Pos;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tile {
    Floor,
    Wall,
    Brick,
}

impl Tile {
    pub fn glyph(&self) -> char {
        match self {
            Tile::Floor => '.',
            Tile::Wall => '#',
            Tile::Brick => '+',
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GameMap {
    pub width: i32,
    pub height: i32,
    tiles: Vec<Tile>,
}

pub const DIRS: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];

impl GameMap {
    pub fn filled(width: i32, height: i32, tile: Tile) -> Self {
        Self { width, height, tiles: vec![tile; (width * height) as usize] }
    }

    pub fn in_bounds(&self, p: Pos) -> bool {
        p[0] >= 0 && p[1] >= 0 && p[0] < self.width && p[1] < self.height
    }

    fn idx(&self, p: Pos) -> usize {
        (p[1] * self.width + p[0]) as usize
    }

    /// Out-of-bounds cells read as walls.
    pub fn get(&self, p: Pos) -> Tile {
        if self.in_bounds(p) {
            self.tiles[self.idx(p)]
        } else {
            Tile::Wall
        }
    }

    pub fn set(&mut self, p: Pos, t: Tile) {
        if self.in_bounds(p) {
            let i = self.idx(p);
            self.tiles[i] = t;
        }
    }

    pub fn rows(&self) -> Vec<String> {
        (0..self.height)
            .map(|y| (0..self.width).map(|x| self.get([x, y]).glyph()).collect())
            .collect()
    }

    pub fn from_rows(rows: &[&str]) -> Self {
        let height = rows.len() as i32;
        let width = rows[0].chars().count() as i32;
        let mut m = GameMap::filled(width, height, Tile::Floor);
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let t = match c {
                    '#' => Tile::Wall,
                    '+' => Tile::Brick,
                    _ => Tile::Floor,
                };
                m.set([x as i32, y as i32], t);
            }
        }
        m
    }

    pub fn cells_of(&self, tile: Tile) -> Vec<Pos> {
        let mut out = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                if self.get([x, y]) == tile {
                    out.push([x, y]);
                }
            }
        }
        out
    }

    /// Every non-wall cell reachable from `start`, treating bricks as passable (they can be
    /// blown up).
    pub fn reachable_ignoring_bricks(&self, start: Pos) -> Vec<bool> {
        let mut seen = vec![false; self.tiles.len()];
        if self.get(start) == Tile::Wall {
            return seen;
        }
        let mut q = VecDeque::from([start]);
        seen[self.idx(start)] = true;
        while let Some(p) = q.pop_front() {
            for (dx, dy) in DIRS {
                let n = [p[0] + dx, p[1] + dy];
                if self.in_bounds(n) && self.get(n) != Tile::Wall && !seen[self.idx(n)] {
                    seen[self.idx(n)] = true;
                    q.push_back(n);
                }
            }
        }
        seen
    }

    /// True if every non-wall cell is connected to every other one (bricks passable).
    pub fn is_connected(&self) -> bool {
        let floors: Vec<Pos> =
            (0..self.height).flat_map(|y| (0..self.width).map(move |x| [x, y])).collect();
        let Some(start) = floors.iter().copied().find(|p| self.get(*p) != Tile::Wall) else {
            return true;
        };
        let seen = self.reachable_ignoring_bricks(start);
        floors.iter().all(|p| self.get(*p) == Tile::Wall || seen[self.idx(*p)])
    }
}

/// Spawn points in assignment-priority order (before the seeded shuffle).
pub fn spawn_points(width: i32, height: i32, count: usize) -> Vec<Pos> {
    let (r, b) = (width - 2, height - 2);
    let (mx, my) = (width / 2, height / 2);
    let corners = [[1, 1], [r, b], [r, 1], [1, b]];
    let edges = [[mx, 1], [mx, b], [1, my], [r, my]];
    let mut all: Vec<Pos> = match count {
        0..=1 => vec![corners[0]],
        2 => vec![corners[0], corners[1]],
        3 => vec![corners[0], corners[1], corners[2]],
        _ => corners.iter().chain(edges.iter()).copied().collect(),
    };
    all.truncate(count.max(1));
    all
}

/// Cells kept free of bricks and extra walls around a spawn: the spawn and up to two cells
/// in each straight direction (stopping at walls).
pub fn spawn_safe_cells(map: &GameMap, spawn: Pos) -> Vec<Pos> {
    let mut out = vec![spawn];
    for (dx, dy) in DIRS {
        for k in 1..=2 {
            let p = [spawn[0] + dx * k, spawn[1] + dy * k];
            if map.get(p) == Tile::Wall {
                break;
            }
            out.push(p);
        }
    }
    out
}

/// Generates the map for a match. The result depends only on `cfg`, `player_count` and the
/// RNG state, which makes it reproducible from the seed.
pub fn generate(cfg: &RulesConfig, player_count: usize, rng: &mut MatchRng) -> (GameMap, Vec<Pos>) {
    let (w, h) = (cfg.width, cfg.height);
    let mut map = GameMap::filled(w, h, Tile::Floor);
    for y in 0..h {
        for x in 0..w {
            let border = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            let pillar = match cfg.map_style {
                MapStyle::Classic | MapStyle::Maze => x % 2 == 0 && y % 2 == 0,
                MapStyle::Open => x % 4 == 2 && y % 4 == 2,
            };
            if border || pillar {
                map.set([x, y], Tile::Wall);
            }
        }
    }

    let mut spawns = spawn_points(w, h, player_count);
    let mut protected = vec![false; (w * h) as usize];
    let mark = |protected: &mut Vec<bool>, p: Pos| protected[(p[1] * w + p[0]) as usize] = true;
    for s in &spawns {
        for p in spawn_safe_cells(&map, *s) {
            mark(&mut protected, p);
        }
    }
    let is_protected = |protected: &Vec<bool>, p: Pos| protected[(p[1] * w + p[0]) as usize];

    if cfg.map_style == MapStyle::Maze {
        // Extra walls on cells with exactly one even coordinate (corridor segments between
        // pillars), kept only if the map stays connected.
        let mut candidates: Vec<Pos> = Vec::new();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let p = [x, y];
                if map.get(p) == Tile::Floor && !is_protected(&protected, p) && (x % 2 == 0) != (y % 2 == 0) {
                    candidates.push(p);
                }
            }
        }
        rng.shuffle(&mut candidates);
        let target = candidates.len() / 5;
        let mut placed = 0;
        for p in candidates {
            if placed >= target {
                break;
            }
            map.set(p, Tile::Wall);
            if map.is_connected() {
                placed += 1;
            } else {
                map.set(p, Tile::Floor);
            }
        }
    }

    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let p = [x, y];
            if map.get(p) == Tile::Floor
                && !is_protected(&protected, p)
                && rng.chance_pct(cfg.brick_density_pct)
            {
                map.set(p, Tile::Brick);
            }
        }
    }

    // Fair but varied spawn assignment.
    rng.shuffle(&mut spawns);
    debug_assert!(map.is_connected());
    (map, spawns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GameMode;

    #[test]
    fn deterministic_generation() {
        let cfg = RulesConfig::for_mode(GameMode::Ffa);
        let a = generate(&cfg, 4, &mut MatchRng::new(99));
        let b = generate(&cfg, 4, &mut MatchRng::new(99));
        let c = generate(&cfg, 4, &mut MatchRng::new(100));
        assert_eq!(a, b);
        assert_ne!(a.0, c.0);
    }

    #[test]
    fn spawns_are_free_and_connected() {
        for style in [MapStyle::Classic, MapStyle::Maze, MapStyle::Open] {
            for n in [1, 2, 3, 4, 5, 8] {
                for seed in 0..20 {
                    let mut cfg = RulesConfig::for_mode(GameMode::Ffa);
                    cfg.map_style = style;
                    cfg.brick_density_pct = 90;
                    let (map, spawns) = generate(&cfg, n, &mut MatchRng::new(seed));
                    assert_eq!(spawns.len(), n.max(1));
                    assert!(map.is_connected(), "{style:?} {n} {seed}");
                    for s in &spawns {
                        assert_eq!(map.get(*s), Tile::Floor);
                        // At least two free neighbours in an L so the first bomb can be escaped.
                        let free = DIRS
                            .iter()
                            .filter(|(dx, dy)| map.get([s[0] + dx, s[1] + dy]) == Tile::Floor)
                            .count();
                        assert!(free >= 2, "spawn {s:?} boxed in");
                    }
                    let mut uniq = spawns.clone();
                    uniq.sort();
                    uniq.dedup();
                    assert_eq!(uniq.len(), spawns.len());
                }
            }
        }
    }

    #[test]
    fn borders_are_walls() {
        let cfg = RulesConfig::for_mode(GameMode::Ffa);
        let (map, _) = generate(&cfg, 4, &mut MatchRng::new(5));
        for x in 0..15 {
            assert_eq!(map.get([x, 0]), Tile::Wall);
            assert_eq!(map.get([x, 14]), Tile::Wall);
            assert_eq!(map.get([0, x]), Tile::Wall);
            assert_eq!(map.get([14, x]), Tile::Wall);
        }
        assert_eq!(map.get([-1, 3]), Tile::Wall);
    }
}
