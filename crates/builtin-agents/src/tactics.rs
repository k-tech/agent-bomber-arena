//! Tactical helpers computed purely from an `Observation` (the same information any remote
//! agent receives). Time index convention: `t = 0` is now (before this round's resolution),
//! `t = 1` is the state right after this round's resolution, and so on. A bomb with
//! `fuse = f` explodes at `t = f`; a bomb placed now explodes at `t = bomb_fuse + 1`.

use agent_protocol::{Action, Observation, Pos};
use std::collections::{BTreeMap, VecDeque};

pub const DIRS: [(Action, i32, i32); 4] =
    [(Action::Up, 0, -1), (Action::Down, 0, 1), (Action::Left, -1, 0), (Action::Right, 1, 0)];

#[derive(Clone, Debug)]
pub struct SimBomb {
    pub position: Pos,
    pub range: u8,
    /// Explosion time index after chain reactions.
    pub t: u32,
    pub owner: String,
}

#[derive(Clone)]
pub struct Board {
    pub w: i32,
    pub h: i32,
    /// `#` wall, `+` brick, `.` floor, `?` unknown (treated as brick).
    pub grid: Vec<u8>,
    pub bombs: Vec<SimBomb>,
    /// cell -> sorted explosion times
    pub danger: BTreeMap<Pos, Vec<u32>>,
    /// Cells that become walls at time index `zone_t` and stay deadly afterwards.
    pub zone_ring: Vec<Pos>,
    pub zone_t: Option<u32>,
    pub me: Pos,
    pub speed: u8,
}

impl Board {
    pub fn from_obs(obs: &Observation) -> Self {
        let w = obs.map.width;
        let h = obs.map.height;
        let mut grid = Vec::with_capacity((w * h) as usize);
        for row in &obs.map.tiles {
            for c in row.bytes() {
                grid.push(if c == b'?' { b'+' } else { c });
            }
        }
        let bombs = obs
            .map
            .bombs
            .iter()
            .map(|b| SimBomb { position: b.position, range: b.range, t: b.fuse as u32, owner: b.owner.clone() })
            .collect();
        let mut zone_ring = Vec::new();
        let mut zone_t = None;
        if obs.zone.enabled {
            if let Some(r) = obs.zone.next_shrink_round {
                let (a, b) = (obs.zone.safe_min, obs.zone.safe_max);
                for y in a[1]..=b[1] {
                    for x in a[0]..=b[0] {
                        if x == a[0] || x == b[0] || y == a[1] || y == b[1] {
                            zone_ring.push([x, y]);
                        }
                    }
                }
                zone_t = Some(r.saturating_sub(obs.round) + 1);
            }
        }
        let mut board = Board {
            w,
            h,
            grid,
            bombs,
            danger: BTreeMap::new(),
            zone_ring,
            zone_t,
            me: obs.me.position,
            speed: obs.me.speed,
        };
        board.recompute_danger();
        board
    }

    pub fn tile(&self, p: Pos) -> u8 {
        if p[0] < 0 || p[1] < 0 || p[0] >= self.w || p[1] >= self.h {
            return b'#';
        }
        self.grid[(p[1] * self.w + p[0]) as usize]
    }

    pub fn has_bomb(&self, p: Pos) -> bool {
        self.bombs.iter().any(|b| b.position == p)
    }

    /// Can a player enter `p` (ignoring other players)?
    pub fn passable(&self, p: Pos) -> bool {
        self.tile(p) == b'.' && !self.has_bomb(p)
    }

    pub fn blast(&self, center: Pos, range: u8) -> Vec<Pos> {
        let mut cells = vec![center];
        for (_, dx, dy) in DIRS {
            for k in 1..=range as i32 {
                let p = [center[0] + dx * k, center[1] + dy * k];
                match self.tile(p) {
                    b'#' => break,
                    b'+' => {
                        cells.push(p);
                        break;
                    }
                    _ => cells.push(p),
                }
            }
        }
        cells
    }

    pub fn recompute_danger(&mut self) {
        // Chain reactions: a bomb inside an earlier blast explodes at that earlier time.
        loop {
            let mut changed = false;
            for i in 0..self.bombs.len() {
                let cells = self.blast(self.bombs[i].position, self.bombs[i].range);
                let ti = self.bombs[i].t;
                for j in 0..self.bombs.len() {
                    if i != j && self.bombs[j].t > ti && cells.contains(&self.bombs[j].position) {
                        self.bombs[j].t = ti;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        self.danger.clear();
        for b in &self.bombs {
            for c in self.blast(b.position, b.range) {
                let e = self.danger.entry(c).or_default();
                if !e.contains(&b.t) {
                    e.push(b.t);
                    e.sort();
                }
            }
        }
    }

    pub fn with_bomb(&self, at: Pos, range: u8, t: u32, owner: &str) -> Board {
        let mut b = self.clone();
        b.bombs.push(SimBomb { position: at, range, t, owner: owner.to_string() });
        b.recompute_danger();
        b
    }

    pub fn deadly_at(&self, p: Pos, t: u32) -> bool {
        if let Some(z) = self.zone_t {
            if t >= z && self.zone_ring.contains(&p) {
                return true;
            }
        }
        self.danger.get(&p).map(|ts| ts.contains(&t)).unwrap_or(false)
    }

    /// No bomb will ever hit `p` after time `t` (and the zone won't take it soon).
    pub fn safe_after(&self, p: Pos, t: u32) -> bool {
        if let Some(z) = self.zone_t {
            if self.zone_ring.contains(&p) && z <= t + 1 {
                return false;
            }
        }
        self.danger.get(&p).map(|ts| ts.iter().all(|x| *x <= t)).unwrap_or(true)
    }

    pub fn is_threatened(&self, p: Pos) -> bool {
        !self.safe_after(p, 0)
    }

    /// Where a move action ends, given speed (slides up to 1 + speed cells).
    pub fn slide(&self, from: Pos, dx: i32, dy: i32) -> Pos {
        let mut p = from;
        for _ in 0..=self.speed {
            let n = [p[0] + dx, p[1] + dy];
            if !self.passable(n) {
                break;
            }
            p = n;
        }
        p
    }

    /// Successor positions with the action leading there (STAY included).
    pub fn successors(&self, p: Pos) -> Vec<(Action, Pos)> {
        let mut out = vec![(Action::Stay, p)];
        for (a, dx, dy) in DIRS {
            let n = self.slide(p, dx, dy);
            if n != p {
                out.push((a, n));
            }
        }
        out
    }

    /// Searches (position, time) space for a survivable plan from `start` at time `t0`.
    /// Returns the first action and the number of steps to a permanently safe cell.
    pub fn escape_plan(&self, start: Pos, t0: u32) -> Option<(Action, u32)> {
        if self.safe_after(start, t0) && !self.deadly_at(start, t0) {
            return Some((Action::Stay, 0));
        }
        let zone = self.zone_t.filter(|z| *z <= t0 + 10).unwrap_or(0);
        let horizon = self.bombs.iter().map(|b| b.t).max().unwrap_or(0).max(t0).max(zone) + 2;
        let mut q: VecDeque<(Pos, u32, Action)> = VecDeque::new();
        let mut seen: BTreeMap<(Pos, u32), ()> = BTreeMap::new();
        q.push_back((start, t0, Action::Stay));
        while let Some((p, t, first)) = q.pop_front() {
            if t >= horizon {
                continue;
            }
            for (a, n) in self.successors(p) {
                let nt = t + 1;
                if self.deadly_at(n, nt) || seen.contains_key(&(n, nt)) {
                    continue;
                }
                seen.insert((n, nt), ());
                let f = if t == t0 { a } else { first };
                if self.safe_after(n, nt) {
                    return Some((f, nt - t0));
                }
                q.push_back((n, nt, f));
            }
        }
        None
    }

    /// Is it survivable to perform `action` now?
    pub fn action_is_safe(&self, action: Action, bomb_range: u8, bomb_fuse: u8, me_id: &str) -> bool {
        match action {
            Action::Bomb => {
                let b = self.with_bomb(self.me, bomb_range, bomb_fuse as u32 + 1, me_id);
                if b.deadly_at(self.me, 1) {
                    return false;
                }
                b.escape_plan(self.me, 1).is_some()
            }
            a => {
                let n = match a.delta() {
                    Some((dx, dy)) => self.slide(self.me, dx, dy),
                    None => self.me,
                };
                !self.deadly_at(n, 1) && self.escape_plan(n, 1).is_some()
            }
        }
    }

    /// BFS distances over currently passable cells (bricks/bombs block), from `from`.
    pub fn distances(&self, from: Pos) -> BTreeMap<Pos, (u32, Action)> {
        let mut out = BTreeMap::new();
        let mut q = VecDeque::new();
        out.insert(from, (0, Action::Stay));
        q.push_back(from);
        while let Some(p) = q.pop_front() {
            let (d, first) = out[&p];
            for (a, dx, dy) in DIRS {
                let n = [p[0] + dx, p[1] + dy];
                if !self.passable(n) || out.contains_key(&n) {
                    continue;
                }
                out.insert(n, (d + 1, if d == 0 { a } else { first }));
                q.push_back(n);
            }
        }
        out
    }

    pub fn neighbours(&self, p: Pos) -> impl Iterator<Item = Pos> + '_ {
        DIRS.iter().map(move |(_, dx, dy)| [p[0] + dx, p[1] + dy])
    }
}

pub fn manhattan(a: Pos, b: Pos) -> i32 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}
