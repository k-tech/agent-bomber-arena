//! Official built-in agents. They implement exactly the same contract as remote agents:
//! `Observation -> DecideResponse`, with no access to engine internals.

pub mod tactics;

use agent_protocol::{Action, DecideResponse, ItemKind, Observation, Pos};
use serde_json::json;
use tactics::{manhattan, Board, DIRS};

pub trait Brain: Send {
    fn decide(&mut self, obs: &Observation) -> DecideResponse;
}

pub struct BuiltinInfo {
    pub kind: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Shown in the UI; test agents are hidden from the default roster.
    pub official: bool,
}

pub const BUILTINS: &[BuiltinInfo] = &[
    BuiltinInfo { kind: "random", name: "Random Rex", description: "随机执行合法行动，用于测试游戏引擎。", official: true },
    BuiltinInfo { kind: "survival", name: "Survivor Sage", description: "识别炸弹和危险区域，优先寻找安全路线、保证生存。", official: true },
    BuiltinInfo { kind: "strategic", name: "Tactician Tess", description: "预测爆炸、收集道具、寻找攻击机会，在进攻和撤退之间切换。", official: true },
    BuiltinInfo { kind: "idle", name: "Idle Ivan", description: "测试用：永远 STAY。", official: false },
    BuiltinInfo { kind: "straight", name: "Straight Stan", description: "测试用：只会直线移动，撞墙后顺时针转向。", official: false },
    BuiltinInfo { kind: "bomber", name: "Boomer Bea", description: "测试用：总是尝试放炸弹。", official: false },
    BuiltinInfo { kind: "glitch", name: "Glitchy Gus", description: "测试用：约三成回合返回非法行动。", official: false },
];

pub fn create(kind: &str, seed: u64) -> Option<Box<dyn Brain>> {
    let rng = Lcg(seed | 1);
    Some(match kind {
        "random" => Box::new(RandomAgent { rng }),
        "survival" => Box::new(SurvivalAgent { rng }),
        "strategic" => Box::new(StrategicAgent { rng }),
        "idle" => Box::new(IdleAgent),
        "straight" => Box::new(StraightAgent { dir: 0 }),
        "bomber" => Box::new(BomberAgent { rng }),
        "glitch" => Box::new(GlitchAgent { rng, inner: SurvivalAgent { rng: Lcg(seed ^ 0xABCD | 1) } }),
        _ => return None,
    })
}

/// Tiny deterministic generator for agent-side randomness.
#[derive(Clone, Copy)]
pub struct Lcg(u64);
impl Lcg {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn respond(action: Action, reasoning: impl Into<String>, strategy: &str) -> DecideResponse {
    DecideResponse {
        action: action.as_str().to_string(),
        reasoning: Some(reasoning.into()),
        metadata: Some(json!({ "strategy": strategy })),
        team_message: None,
        usage: None,
    }
}

// --- Random ---------------------------------------------------------------------------------

pub struct RandomAgent {
    rng: Lcg,
}

impl Brain for RandomAgent {
    fn decide(&mut self, obs: &Observation) -> DecideResponse {
        let board = Board::from_obs(obs);
        let mut legal = vec![Action::Stay];
        for (a, dx, dy) in DIRS {
            if board.passable([obs.me.position[0] + dx, obs.me.position[1] + dy]) {
                legal.push(a);
            }
        }
        if obs.me.active_bombs < obs.me.bomb_capacity && !board.has_bomb(obs.me.position) {
            legal.push(Action::Bomb);
        }
        let a = legal[self.rng.below(legal.len())];
        respond(a, "Random legal action.", "random")
    }
}

// --- Survival -------------------------------------------------------------------------------

pub struct SurvivalAgent {
    rng: Lcg,
}

fn escape_or_none(board: &Board, obs: &Observation) -> Option<DecideResponse> {
    if !board.is_threatened(obs.me.position) && !board.deadly_at(obs.me.position, 1) {
        return None;
    }
    match board.escape_plan(obs.me.position, 0) {
        Some((a, steps)) => Some(respond(a, format!("Danger: escaping, safe in {steps} step(s)."), "escape")),
        None => Some(respond(Action::Stay, "No escape route found; holding position.", "doomed")),
    }
}

/// Moves towards the closest cell satisfying `goal`, only along safe steps.
fn approach(board: &Board, obs: &Observation, goal: impl Fn(Pos) -> bool) -> Option<(Action, Pos, u32)> {
    let dist = board.distances(obs.me.position);
    let mut best: Option<(u32, Pos, Action)> = None;
    for (p, (d, first)) in &dist {
        if *d == 0 || !goal(*p) {
            continue;
        }
        if best.map(|b| (*d, *p) < (b.0, b.1)).unwrap_or(true) {
            best = Some((*d, *p, *first));
        }
    }
    let (d, p, a) = best?;
    let range = obs.me.bomb_range;
    if board.action_is_safe(a, range, obs.rules.bomb_fuse, &obs.me.id) {
        Some((a, p, d))
    } else {
        None
    }
}

fn adjacent_brick(board: &Board, p: Pos) -> bool {
    board.neighbours(p).any(|n| board.tile(n) == b'+')
}

fn can_bomb(obs: &Observation, board: &Board) -> bool {
    obs.me.active_bombs < obs.me.bomb_capacity && !board.has_bomb(obs.me.position)
}

fn safe_random(board: &Board, obs: &Observation, rng: &mut Lcg) -> DecideResponse {
    let mut options: Vec<Action> = [Action::Stay, Action::Up, Action::Down, Action::Left, Action::Right]
        .into_iter()
        .filter(|a| board.action_is_safe(*a, obs.me.bomb_range, obs.rules.bomb_fuse, &obs.me.id))
        .collect();
    if options.is_empty() {
        options.push(Action::Stay);
    }
    let a = options[rng.below(options.len())];
    respond(a, "Wandering on safe ground.", "wander")
}

fn zone_pressure(obs: &Observation) -> bool {
    match obs.zone.next_shrink_round {
        Some(r) if obs.zone.enabled && r.saturating_sub(obs.round) <= 18 => {
            let p = obs.me.position;
            let (a, b) = (obs.zone.safe_min, obs.zone.safe_max);
            // Outer two rings of the current safe area (only the outer one when it is small).
            let m = if b[0] - a[0] >= 6 { 1 } else { 0 };
            p[0] <= a[0] + m || p[1] <= a[1] + m || p[0] >= b[0] - m || p[1] >= b[1] - m
        }
        _ => false,
    }
}

fn toward_center(board: &Board, obs: &Observation) -> Option<DecideResponse> {
    let (a, b) = (obs.zone.safe_min, obs.zone.safe_max);
    let m = if b[0] - a[0] >= 6 { 1 } else { 0 };
    let inner = |p: Pos| p[0] > a[0] + m && p[1] > a[1] + m && p[0] < b[0] - m && p[1] < b[1] - m;
    if let Some((act, _, d)) = approach(board, obs, inner) {
        return Some(respond(act, format!("Zone closing: moving inward ({d} steps)."), "zone"));
    }
    // Inner area sealed by bricks: blast a way through.
    if can_bomb(obs, board) && adjacent_brick(board, obs.me.position)
        && board.action_is_safe(Action::Bomb, obs.me.bomb_range, obs.rules.bomb_fuse, &obs.me.id)
    {
        return Some(respond(Action::Bomb, "Zone closing: blasting a path inward.", "zone"));
    }
    None
}

impl Brain for SurvivalAgent {
    fn decide(&mut self, obs: &Observation) -> DecideResponse {
        let board = Board::from_obs(obs);
        if let Some(r) = escape_or_none(&board, obs) {
            return r;
        }
        if zone_pressure(obs) {
            if let Some(r) = toward_center(&board, obs) {
                return r;
            }
        }
        let enemies: Vec<Pos> = obs.players.iter().filter(|p| p.alive && !p.is_teammate).filter_map(|p| p.position).collect();
        // Keep distance from enemies.
        let close_enemy = enemies.iter().any(|e| manhattan(*e, obs.me.position) <= 2);
        if close_enemy {
            let mut best: Option<(i32, Action)> = None;
            for a in [Action::Up, Action::Down, Action::Left, Action::Right, Action::Stay] {
                if !board.action_is_safe(a, obs.me.bomb_range, obs.rules.bomb_fuse, &obs.me.id) {
                    continue;
                }
                let n = a.delta().map(|(dx, dy)| board.slide(obs.me.position, dx, dy)).unwrap_or(obs.me.position);
                let d = enemies.iter().map(|e| manhattan(*e, n)).min().unwrap_or(99);
                if best.map(|b| d > b.0).unwrap_or(true) {
                    best = Some((d, a));
                }
            }
            if let Some((_, a)) = best {
                return respond(a, "Enemy nearby: keeping distance.", "evade");
            }
        }
        // Items within reach.
        let items: Vec<Pos> = obs.map.items.iter().map(|i| i.position).collect();
        if let Some((a, p, d)) = approach(&board, obs, |p| items.contains(&p)) {
            if d <= 6 {
                return respond(a, format!("Collecting item at {p:?}."), "collect");
            }
        }
        // Occasionally open the map by blowing bricks, but only with a guaranteed escape.
        if can_bomb(obs, &board)
            && adjacent_brick(&board, obs.me.position)
            && board.action_is_safe(Action::Bomb, obs.me.bomb_range, obs.rules.bomb_fuse, &obs.me.id)
        {
            return respond(Action::Bomb, "Breaking bricks with a safe escape route.", "farm");
        }
        if obs.me.active_bombs == 0 {
            if let Some((a, _, _)) = approach(&board, obs, |p| adjacent_brick(&board, p) && board.safe_after(p, 0)) {
                return respond(a, "Heading to a brick wall.", "farm");
            }
        }
        safe_random(&board, obs, &mut self.rng)
    }
}

// --- Strategic ------------------------------------------------------------------------------

pub struct StrategicAgent {
    rng: Lcg,
}

fn item_value(kind: ItemKind, obs: &Observation) -> i32 {
    match kind {
        ItemKind::BombUp if obs.me.bomb_capacity < 4 => 9,
        ItemKind::FireUp if obs.me.bomb_range < 5 => 9,
        ItemKind::Shield if obs.me.shield < obs.rules.max_shield => 10,
        ItemKind::SpeedUp if obs.me.speed < obs.rules.max_speed => 5,
        ItemKind::Radar => 2,
        _ => 3,
    }
}

impl StrategicAgent {
    /// How many cells an enemy at `e` could still reach safely if we drop a bomb now.
    fn enemy_escape_room(board_with_bomb: &Board, e: Pos) -> usize {
        let mut room = 0;
        for (_, n) in board_with_bomb.successors(e) {
            if !board_with_bomb.deadly_at(n, 1) && board_with_bomb.escape_plan(n, 1).is_some() {
                room += 1;
            }
        }
        room
    }
}

impl Brain for StrategicAgent {
    fn decide(&mut self, obs: &Observation) -> DecideResponse {
        let board = Board::from_obs(obs);
        let me = obs.me.position;
        let fuse = obs.rules.bomb_fuse;
        let range = obs.me.bomb_range;
        if let Some(r) = escape_or_none(&board, obs) {
            return r;
        }
        if zone_pressure(obs) {
            if let Some(r) = toward_center(&board, obs) {
                return r;
            }
        }
        let enemies: Vec<(String, Pos)> = obs
            .players
            .iter()
            .filter(|p| p.alive && !p.is_teammate)
            .filter_map(|p| p.position.map(|pos| (p.id.clone(), pos)))
            .collect();

        // 1. Attack: an enemy inside the would-be blast, and we can still escape.
        if can_bomb(obs, &board) && board.action_is_safe(Action::Bomb, range, fuse, &obs.me.id) {
            let with = board.with_bomb(me, range, fuse as u32 + 1, &obs.me.id);
            let blast = board.blast(me, range);
            let mut best: Option<(usize, String)> = None;
            for (id, e) in &enemies {
                if blast.contains(e) {
                    let room = Self::enemy_escape_room(&with, *e);
                    if best.as_ref().map(|b| room < b.0).unwrap_or(true) {
                        best = Some((room, id.clone()));
                    }
                }
            }
            if let Some((room, id)) = best {
                let why = if room <= 1 {
                    format!("Trap: {id} has {room} escape option(s).")
                } else {
                    format!("Pressure bomb on {id}.")
                };
                return respond(Action::Bomb, why, "attack");
            }
        }

        // 2. Valuable items nearby.
        let mut best_item: Option<(i32, Action, Pos)> = None;
        let dist = board.distances(me);
        for it in &obs.map.items {
            if let Some((d, a)) = dist.get(&it.position) {
                if *d == 0 {
                    continue;
                }
                let v = item_value(it.kind, obs) * 4 - *d as i32;
                if v > 0 && best_item.map(|b| v > b.0).unwrap_or(true) {
                    best_item = Some((v, *a, it.position));
                }
            }
        }
        if let Some((_, a, p)) = best_item {
            if board.action_is_safe(a, range, fuse, &obs.me.id) {
                return respond(a, format!("Collecting power-up at {p:?}."), "collect");
            }
        }

        // 3. Hunt when strong enough or when bricks run out; otherwise farm bricks.
        let bricks_left = obs.map.bricks.len();
        let strong = obs.me.bomb_range >= 3 && obs.me.bomb_capacity >= 2;
        let hunt = strong || bricks_left < 12 || obs.round > obs.max_rounds / 2;
        if hunt && !enemies.is_empty() {
            // Move to a cell from which an enemy is in our blast line.
            let targets: Vec<Pos> = enemies.iter().map(|(_, p)| *p).collect();
            let attack_cell = |p: Pos| {
                let blast = board.blast(p, range);
                targets.iter().any(|t| blast.contains(t)) && board.safe_after(p, 0)
            };
            if let Some((a, _, d)) = approach(&board, obs, attack_cell) {
                return respond(a, format!("Hunting: attack position {d} step(s) away."), "hunt");
            }
            // Enemy sealed off by bricks: dig towards the closest one.
        }

        // 4. Farm bricks: bomb if adjacent (more bricks = better), else walk to the best spot.
        if can_bomb(obs, &board) && board.action_is_safe(Action::Bomb, range, fuse, &obs.me.id) {
            let n = board.blast(me, range).iter().filter(|c| board.tile(**c) == b'+').count();
            if n >= 1 {
                return respond(Action::Bomb, format!("Breaking {n} brick(s)."), "farm");
            }
        }
        if obs.me.active_bombs < obs.me.bomb_capacity {
            let mut best: Option<(i32, Action)> = None;
            for (p, (d, a)) in &dist {
                if *d == 0 || !board.safe_after(*p, 0) {
                    continue;
                }
                let bricks = board.blast(*p, range).iter().filter(|c| board.tile(**c) == b'+').count() as i32;
                if bricks == 0 {
                    continue;
                }
                let v = bricks * 3 - *d as i32;
                if best.map(|b| v > b.0).unwrap_or(true) {
                    best = Some((v, *a));
                }
            }
            if let Some((_, a)) = best {
                if board.action_is_safe(a, range, fuse, &obs.me.id) {
                    return respond(a, "Moving to a brick cluster.", "farm");
                }
            }
        }

        // 5. Approach the nearest enemy even through bricks-free paths.
        if let Some((a, _, _)) = approach(&board, obs, |p| enemies.iter().any(|(_, e)| manhattan(*e, p) <= 2)) {
            return respond(a, "Closing distance.", "hunt");
        }
        safe_random(&board, obs, &mut self.rng)
    }
}

// --- Test agents ----------------------------------------------------------------------------

pub struct IdleAgent;
impl Brain for IdleAgent {
    fn decide(&mut self, _: &Observation) -> DecideResponse {
        respond(Action::Stay, "Idle.", "idle")
    }
}

pub struct StraightAgent {
    dir: usize,
}
impl Brain for StraightAgent {
    fn decide(&mut self, obs: &Observation) -> DecideResponse {
        let board = Board::from_obs(obs);
        let order = [Action::Up, Action::Right, Action::Down, Action::Left];
        for k in 0..4 {
            let a = order[(self.dir + k) % 4];
            let (dx, dy) = a.delta().unwrap();
            if board.passable([obs.me.position[0] + dx, obs.me.position[1] + dy]) {
                self.dir = (self.dir + k) % 4;
                return respond(a, "Straight line.", "straight");
            }
        }
        respond(Action::Stay, "Boxed in.", "straight")
    }
}

pub struct BomberAgent {
    rng: Lcg,
}
impl Brain for BomberAgent {
    fn decide(&mut self, obs: &Observation) -> DecideResponse {
        if obs.me.active_bombs < obs.me.bomb_capacity {
            return respond(Action::Bomb, "Always bomb.", "bomber");
        }
        let a = Action::MOVES[self.rng.below(4)];
        respond(a, "Waiting for bombs.", "bomber")
    }
}

pub struct GlitchAgent {
    rng: Lcg,
    inner: SurvivalAgent,
}
impl Brain for GlitchAgent {
    fn decide(&mut self, obs: &Observation) -> DecideResponse {
        if self.rng.below(10) < 3 {
            return DecideResponse { action: "JUMP".into(), ..Default::default() };
        }
        self.inner.decide(obs)
    }
}
