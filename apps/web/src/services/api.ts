// Shared data protocol with the Rust server (see docs/API.md and crates/game-core).

export type Pos = [number, number];

export interface BombView { id: number; position: Pos; owner: string; fuse: number; range: number }
export interface ItemView { position: Pos; type: "bomb_up" | "fire_up" | "speed_up" | "shield" | "radar" }
export interface PlayerStats {
  bombs_placed: number; effective_bombs: number; bricks_destroyed: number; items_collected: number;
  suicides: number; team_kills: number; shield_saves: number; near_misses: number; blocked_moves: number;
  failed_bombs: number; invalid_actions: number; timeouts: number; errors: number; moves: number;
}
export interface PlayerFrame {
  id: string; name: string; team: number | null; position: Pos; alive: boolean;
  bomb_capacity: number; active_bombs: number; bomb_range: number; speed: number; shield: number;
  kills: number; score: number; last_action: string | null; death_round: number | null; death_cause: string | null;
  stats: PlayerStats;
}
export interface GameEvent { event_id: number; round: number; player_id?: string; type: string; data: any }
export interface Zone { enabled: boolean; safe_min: Pos; safe_max: Pos; next_shrink_round: number | null }
export interface RankEntry { player_id: string; rank: number; team: number | null; alive: boolean; kills: number; score: number; survival_rounds: number; death_cause: string | null }
export interface MatchResult { winner: string | null; winning_team: number | null; draw: boolean; reason: string; final_round: number; ranking: RankEntry[] }
export interface BoardFrame {
  round: number; width: number; height: number; tiles: string[]; bombs: BombView[]; items: ItemView[];
  flames: Pos[]; players: PlayerFrame[]; zone: Zone; events: GameEvent[]; finished: boolean; result: MatchResult | null;
}
export interface Decision {
  round: number; lane: number; player_id: string; latency_ms: number; action: string; raw_action: string | null;
  status: "ok" | "timeout" | "invalid" | "error"; error: string | null; reasoning: string | null; strategy: string | null;
  usage: { input_tokens?: number | null; output_tokens?: number | null; cost_usd?: number | null } | null;
}
export interface Frame { match_id: string; round: number; max_rounds: number; mode: string; lanes: BoardFrame[]; decisions: Decision[]; finished: boolean }

export interface Participant {
  player_id: string; slot: number; agent_id: string; agent_version_id: string; team: number | null; rank: number | null;
  kills: number; survival_rounds: number; score: number; alive: boolean; death_cause: string | null; name: string;
  developer: string; avatar: string | null; color: string | null; kind: string; model: string | null; version: string | null;
  decisions: number; valid_decisions: number; avg_latency_ms: number; timeouts: number; errors: number; invalid: number;
  cost_usd: number; tokens: number; stats: PlayerStats | null;
}
export interface MatchSummary {
  id: string; number: number; title: string; mode: "ffa" | "team" | "survival"; status: string; seed: string;
  rules_version: string; max_rounds: number; season_id: number | null; created_at: number; started_at: number | null;
  finished_at: number | null; final_round: number; winner_id: string | null; winning_team: number | null; draw: boolean;
  replay_verified: boolean | null; participants: Participant[]; config?: any; result?: MatchResult | null; live_frames?: number;
}

export interface Agent {
  id: string; name: string; developer: string; description: string; kind: "http" | "builtin"; endpoint: string | null;
  builtin_kind: string | null; protocol_version: string; model: string | null; avatar: string | null; color: string | null;
  intro: string; current_version: string; current_version_id: string | null; official: boolean; hidden: boolean;
  created_at: number; updated_at: number; rating?: number; wins?: number; matches_played?: number; win_rate?: number; in_match?: boolean;
  secret?: string;
}
export interface AbilityScores { win: number; strategy: number; spatial: number; stability: number; speed: number; accuracy: number; composite: number; cost_efficiency: number | null }
export interface Metrics {
  matches: number; wins: number; draws: number; losses: number; win_rate: number; kill_rate: number; survival_rate: number;
  avg_latency_ms: number; p95_latency_ms: number; valid_action_rate: number; timeout_rate: number; self_elimination_rate: number;
  item_efficiency: number; avg_cost_usd: number | null; avg_tokens: number | null; scores: AbilityScores; confidence: string;
}
export interface AgentDetail extends Agent {
  versions: { id: string; version: string; configuration_hash: string; model: string | null; created_at: number }[];
  profiles: Record<string, { metrics: Metrics; rating: number }>;
  recent_matches: MatchSummary[];
}
export interface LeaderRow {
  position: number; agent_id: string; agent_version_id: string; name: string; developer: string; avatar: string | null;
  color: string | null; model: string | null; version: string; current: boolean; kind: string; official: boolean;
  rating: number; rated_matches: number; metrics: Metrics; last_match_at: number; rules_version: string;
}
export interface Leaderboard { season: { id: number; name: string }; mode: string | null; sort: string; rows: LeaderRow[]; weights: { key: string; weight: number }[] }
export interface Meta {
  protocol_version: string; rules_version: string; actions: string[];
  builtins: { kind: string; name: string; description: string; official: boolean }[];
  defaults: Record<string, any>;
  server: { round_ms: number; admin_required: boolean; open_registration: boolean; allow_private_endpoints: boolean; max_concurrent_matches: number };
}
export interface Highlight { round: number | null; type: string; player_id: string; text: string }
export interface Statistics {
  match: MatchSummary;
  statistics: {
    players: {
      player_id: string; agent_id: string; name: string; rank: number | null; team: number | null; kills: number; survival_rounds: number;
      score: number; alive: boolean; death_cause: string | null; items_collected: number | null; bricks_destroyed: number | null;
      bombs_placed: number | null; near_misses: number | null; valid_action_rate: number; avg_latency_ms: number; p95_latency_ms: number;
      timeouts: number; errors: number; invalid: number; tokens: number; cost_usd: number;
    }[];
    highlights: Highlight[];
    report: string;
  };
}

export function adminToken(): string | null {
  return localStorage.getItem("arena_admin_token");
}

export class ApiError extends Error {
  constructor(public status: number, message: string) { super(message); }
}

async function req<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers: Record<string, string> = { "content-type": "application/json", ...(init.headers as any) };
  const tok = adminToken();
  if (tok) headers.authorization = `Bearer ${tok}`;
  const r = await fetch(path, { ...init, headers });
  const text = await r.text();
  const body = text ? JSON.parse(text) : null;
  if (!r.ok) throw new ApiError(r.status, body?.error ?? r.statusText);
  return body as T;
}

export const api = {
  meta: () => req<Meta>("/api/meta"),
  agents: (all = false) => req<Agent[]>(`/api/agents${all ? "?all=1" : ""}`),
  agent: (id: string) => req<AgentDetail>(`/api/agents/${id}`),
  registerAgent: (body: any) => req<Agent>("/api/agents", { method: "POST", body: JSON.stringify(body) }),
  updateAgent: (id: string, body: any, secret?: string) =>
    req<Agent>(`/api/agents/${id}`, { method: "PUT", body: JSON.stringify(body), headers: secret ? { "x-agent-secret": secret } : {} }),
  testAgent: (id: string) => req<any>(`/api/agents/${id}/test`, { method: "POST" }),
  matches: (q = "") => req<MatchSummary[]>(`/api/matches${q}`),
  match: (id: string) => req<MatchSummary>(`/api/matches/${id}`),
  createMatch: (body: any) => req<{ ids: string[]; match: MatchSummary }>("/api/matches", { method: "POST", body: JSON.stringify(body) }),
  startMatch: (id: string) => req<MatchSummary>(`/api/matches/${id}/start`, { method: "POST" }),
  cancelMatch: (id: string) => req<any>(`/api/matches/${id}/cancel`, { method: "POST" }),
  replay: (id: string) => req<{ match: MatchSummary; frames: Frame[]; verified: boolean }>(`/api/matches/${id}/replay`),
  statistics: (id: string) => req<Statistics>(`/api/matches/${id}/statistics`),
  leaderboard: (q: string) => req<Leaderboard>(`/api/leaderboard${q}`),
  seasons: () => req<{ id: number; name: string; active: boolean; started_at: number }[]>("/api/seasons"),
};

// Player slot colours: categorical palette validated for CVD separation on the dark surface.
export const SLOT_COLORS = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];
export const TEAM_COLORS = ["#338ced", "#e76624"];

export function slotOf(playerId: string): number {
  const n = parseInt(playerId.replace(/\D/g, ""), 10);
  return Number.isFinite(n) ? (n - 1) % 8 : 0;
}
export function colorOf(playerId: string): string {
  return SLOT_COLORS[slotOf(playerId)];
}

export const MODE_LABEL: Record<string, string> = { ffa: "自由混战", team: "团队对抗", survival: "生存挑战" };
export const STATUS_LABEL: Record<string, string> = {
  created: "待开始", queued: "排队中", running: "进行中", finished: "已结束", cancelled: "已取消", aborted: "已中止",
};
export const CAUSE_LABEL: Record<string, string> = {
  bomb: "被击杀", self_bomb: "自爆", team_bomb: "队友误伤", zone: "缩圈", forfeit: "弃权", quit: "退赛",
};

export function timeAgo(ms: number | null | undefined): string {
  if (!ms) return "—";
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "刚刚";
  if (s < 3600) return `${Math.floor(s / 60)} 分钟前`;
  if (s < 86400) return `${Math.floor(s / 3600)} 小时前`;
  return `${Math.floor(s / 86400)} 天前`;
}
