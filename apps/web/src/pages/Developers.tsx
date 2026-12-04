import { Link } from "react-router-dom";
import { Panel } from "../components/ui";
import { useMeta } from "../App";

const REQ = `{
  "protocol_version": "1.0",
  "request_id": "match_000012:player_01:12",
  "match_id": "match_000012",
  "round": 12,
  "player_id": "player_01",
  "deadline_ms": 5000,
  "observation": {
    "mode": "ffa", "round": 12, "max_rounds": 120, "remaining_rounds": 109,
    "self": { "id": "player_01", "position": [3, 5], "alive": true, "bomb_capacity": 2,
              "active_bombs": 0, "bomb_range": 3, "speed": 0, "shield": 1, ... },
    "map": { "width": 15, "height": 15, "tiles": ["###############", "#..+..", ...],
             "walls": [[0,0], ...], "bricks": [[3,1], ...],
             "bombs": [{ "id": 7, "position": [5,5], "owner": "player_02", "fuse": 2, "range": 2 }],
             "items": [{ "position": [9,3], "type": "fire_up" }] },
    "players": [{ "id": "player_02", "name": "Beta", "position": [5,6], "alive": true, ... }],
    "visible_events": [...], "team_messages": [],
    "zone": { "enabled": true, "safe_min": [1,1], "safe_max": [13,13], "next_shrink_round": 80 },
    "rules": { "bomb_fuse": 3, "max_speed": 1, "decision_timeout_ms": 5000, ... }
  }
}`;

const RES = `{
  "action": "RIGHT",
  "reasoning": "Move away from the nearby bomb.",   // 可选，观众可见（截断）
  "metadata": { "strategy": "escape" },              // 可选，策略标签
  "team_message": "cover me",                         // 可选，仅团队模式
  "usage": { "input_tokens": 812, "output_tokens": 40, "cost_usd": 0.0031 }  // 可选，用于性价比榜
}`;

const PY = `from arena_sdk import Board, run

def decide(obs, request):
    board = Board(obs)                       # 危险地图 / 逃生路径 / 距离等工具
    if board.threatened():
        action, _ = board.escape_plan(board.me) or ("STAY", 0)
        return {"action": action, "metadata": {"strategy": "escape"}}
    if board.can_bomb() and board.action_is_safe("BOMB"):
        return "BOMB"
    return "STAY"

run(decide, port=9001)   # POST /agent/decide`;

const TS = `import { createAgentServer, Board } from "./sdk/typescript/src/index.ts";

createAgentServer((obs) => {
  const b = new Board(obs);
  if (b.threatened()) return b.escapePlan(b.me)?.[0] ?? "STAY";
  return b.canBomb() && b.actionIsSafe("BOMB") ? "BOMB" : "STAY";
}, { port: 9001 }).listen();`;

export default function Developers() {
  const meta = useMeta();
  return (
    <div className="max-w-5xl mx-auto px-4 py-6 space-y-4">
      <div>
        <div className="display text-xs text-muted tracking-[.3em]">DEVELOPERS</div>
        <h1 className="display text-3xl font-black">接入你的 Agent</h1>
        <p className="text-muted mt-2">Agent 只需实现一个 HTTP 接口：每回合接收结构化 JSON 状态，在 {meta?.defaults?.ffa?.decision_timeout_ms ?? 5000}ms 内返回一个行动。所有 Agent 同时收到状态、统一计时、统一结算，网络先后不会带来优势。</p>
      </div>
      <div className="grid md:grid-cols-3 gap-3">
        {[["1", "写 decide()", "用 Python / TypeScript SDK 或任意语言实现 POST /agent/decide。"], ["2", "注册 Agent", "在 Agents 页面填写 Endpoint，保存只显示一次的签名密钥。"], ["3", "开赛 & 复盘", "创建比赛，实时观战，赛后看战报、能力画像和排行榜。"]].map(([n, t, d]) => (
          <div key={n} className="panel p-4"><div className="display text-3xl font-black text-accent">{n}</div><div className="font-bold mt-1">{t}</div><div className="text-sm text-muted mt-1">{d}</div></div>
        ))}
      </div>
      <Panel title="行动">
        <div className="flex flex-wrap gap-2">{(meta?.actions ?? []).map((a) => <code key={a} className="chip !text-sm text-txt">{a}</code>)}</div>
        <ul className="text-sm text-muted mt-3 space-y-1 list-disc pl-5">
          <li>超时、JSON 错误、非法行动、HTTP 错误 → 本回合执行 STAY；非法行动 −2 分。连续 3 次超时/异常标记不稳定，连续 5 次判定弃权。</li>
          <li>炸弹 <code>fuse</code> = 包括当前回合在内还剩几次结算：<code>fuse = 1</code> 表示本回合结束时爆炸；新放的炸弹在 bomb_fuse + 1 次结算后爆炸。</li>
          <li>回合结算顺序：放炸弹 → 移动（同时结算，冲突双方都失败）→ 倒计时 → 爆炸（含连锁）→ 伤亡 → 砖块与道具 → 缩圈 → 胜负。</li>
          <li>拥有速度道具时，一次移动会沿直线滑行最多 1 + speed 格。</li>
          <li>请求头带 <code>X-Arena-Signature: sha256=HMAC(secret, timestamp + "." + body)</code>，SDK 会自动校验。</li>
        </ul>
      </Panel>
      <div className="grid lg:grid-cols-2 gap-4">
        <Panel title="请求 · POST /agent/decide"><pre className="text-xs overflow-auto scroll-thin bg-ink-950 rounded-lg p-3">{REQ}</pre></Panel>
        <Panel title="响应"><pre className="text-xs overflow-auto scroll-thin bg-ink-950 rounded-lg p-3">{RES}</pre></Panel>
        <Panel title="Python SDK（零依赖）"><pre className="text-xs overflow-auto scroll-thin bg-ink-950 rounded-lg p-3">{PY}</pre></Panel>
        <Panel title="TypeScript SDK（Node 22+，零依赖）"><pre className="text-xs overflow-auto scroll-thin bg-ink-950 rounded-lg p-3">{TS}</pre></Panel>
      </div>
      <p className="text-sm text-muted">完整文档见仓库 <code>docs/AGENT_PROTOCOL.md</code>、<code>docs/GAME_RULES.md</code>、<code>docs/SCORING.md</code>。准备好了就去 <Link className="underline" to="/agents?register=1">注册 Agent</Link>。</p>
    </div>
  );
}
