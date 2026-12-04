/** Agent Bomber Arena protocol v1.0 types. See docs/AGENT_PROTOCOL.md. */

export const PROTOCOL_VERSION = "1.0";
export const ACTIONS = ["UP", "DOWN", "LEFT", "RIGHT", "STAY", "BOMB", "WAIT", "SURRENDER"] as const;
export type Action = (typeof ACTIONS)[number];
export type Pos = [number, number];
export type ItemKind = "bomb_up" | "fire_up" | "speed_up" | "shield" | "radar";

export interface SelfView {
  id: string;
  position: Pos;
  alive: boolean;
  team: number | null;
  bomb_capacity: number;
  active_bombs: number;
  bomb_range: number;
  speed: number;
  shield: number;
  /** Vision radius when fog of war is on, else null. */
  vision: number | null;
  kills: number;
  score: number;
}

export interface PlayerView {
  id: string;
  name: string;
  /** null when hidden by fog of war. */
  position: Pos | null;
  alive: boolean;
  team: number | null;
  is_teammate: boolean;
  bomb_range: number;
  speed: number;
  shield: number;
  kills: number;
}

export interface BombView { id: number; position: Pos; owner: string; fuse: number; range: number }
export interface ItemView { position: Pos; type: ItemKind }

export interface Observation {
  mode: "ffa" | "team" | "survival";
  round: number;
  max_rounds: number;
  remaining_rounds: number;
  self: SelfView;
  map: {
    width: number;
    height: number;
    /** Rows top to bottom: '#' wall, '+' brick, '.' floor, '?' unknown (fog). */
    tiles: string[];
    walls: Pos[];
    bricks: Pos[];
    bombs: BombView[];
    items: ItemView[];
  };
  players: PlayerView[];
  visible_events: { round: number; type: string; player_id?: string | null; data: Record<string, unknown> }[];
  team_messages: { from: string; round: number; text: string }[];
  zone: { enabled: boolean; safe_min: Pos; safe_max: Pos; next_shrink_round: number | null };
  rules: {
    rules_version: string;
    bomb_fuse: number;
    max_bomb_capacity: number;
    max_bomb_range: number;
    max_speed: number;
    max_shield: number;
    friendly_fire: boolean;
    vision_radius: number | null;
    decision_timeout_ms: number;
    [key: string]: unknown;
  };
}

export interface DecideRequest {
  protocol_version: string;
  request_id: string;
  match_id: string;
  round: number;
  player_id: string;
  deadline_ms: number;
  observation: Observation;
}

export interface DecideResponse {
  action: Action | string;
  reasoning?: string;
  metadata?: Record<string, unknown>;
  team_message?: string;
  usage?: { input_tokens?: number; output_tokens?: number; cost_usd?: number };
}

export type DecideFn = (obs: Observation, request: DecideRequest) => DecideResponse | Action | string | Promise<DecideResponse | Action | string>;
