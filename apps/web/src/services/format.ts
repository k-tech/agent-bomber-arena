import type { GameEvent } from "./api";

const ITEM: Record<string, string> = { bomb_up: "炸弹+1", fire_up: "火力+1", speed_up: "加速靴", shield: "护盾", radar: "雷达" };
const REASON: Record<string, string> = {
  wall: "撞墙", brick: "被砖块挡住", bomb: "被炸弹挡住", player: "被玩家挡住", conflict: "移动冲突", edge: "越界",
  no_bomb_capacity: "炸弹数量不足", cell_has_bomb: "此处已有炸弹",
};

/** Human-readable event line, or null for events too noisy for the feed. */
export function describe(e: GameEvent, name: (id?: string | null) => string): { text: string; tone: "kill" | "boom" | "item" | "warn" | "info" } | null {
  const who = name(e.player_id);
  const d = e.data ?? {};
  switch (e.type) {
    case "player_killed":
      if (d.cause === "bomb") return { text: `${name(d.killer)} 击败了 ${who}`, tone: "kill" };
      if (d.cause === "self_bomb") return { text: `${who} 被自己的炸弹炸飞`, tone: "kill" };
      if (d.cause === "team_bomb") return { text: `${name(d.killer)} 误伤队友 ${who}`, tone: "kill" };
      if (d.cause === "zone") return { text: `${who} 被缩圈吞没`, tone: "kill" };
      return { text: `${who} 出局`, tone: "kill" };
    case "bomb_placed":
      return { text: `${who} 放置炸弹（范围 ${d.range}）`, tone: "info" };
    case "bomb_exploded":
      return d.chained_by ? { text: `连锁爆炸！${who} 的炸弹被引爆`, tone: "boom" } : null;
    case "item_collected":
      return { text: `${who} 获得 ${ITEM[d.item] ?? d.item}`, tone: "item" };
    case "player_damaged":
      return { text: `${who} 的护盾挡下一击`, tone: "warn" };
    case "near_miss":
      return (d.owners ?? []).some((o: string) => o !== e.player_id) ? { text: `${who} 极限逃生`, tone: "warn" } : null;
    case "zone_shrunk":
      return { text: `安全区缩小`, tone: "warn" };
    case "player_timeout":
      return { text: `${who} 决策超时（连续 ${d.consecutive_failures}）`, tone: "warn" };
    case "invalid_action":
      return { text: `${who} 非法行动：${d.raw || d.reason}`, tone: "warn" };
    case "agent_error":
      return { text: `${who} 接口异常：${String(d.error).slice(0, 40)}`, tone: "warn" };
    case "agent_unstable":
      return { text: `${who} 连接不稳定`, tone: "warn" };
    case "player_forfeited":
      return { text: `${who} 连续失败，判定弃权`, tone: "kill" };
    case "player_quit":
      return { text: `${who} 主动退赛`, tone: "kill" };
    case "match_finished":
      return { text: `比赛结束`, tone: "info" };
    case "action_failed":
      return null;
    default:
      return null;
  }
}

export function failReason(r: string) {
  return REASON[r] ?? r;
}

export const ACTION_ICON: Record<string, string> = { UP: "↑", DOWN: "↓", LEFT: "←", RIGHT: "→", STAY: "·", WAIT: "·", BOMB: "💣", SURRENDER: "🏳" };
