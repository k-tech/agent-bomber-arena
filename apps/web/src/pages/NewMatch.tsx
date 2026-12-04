import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import type { Agent } from "../services/api";
import { api, colorOf, MODE_LABEL, TEAM_COLORS } from "../services/api";
import { Avatar, Panel } from "../components/ui";

interface Entry { agent: Agent; team: number }

const MODES: { id: "ffa" | "team" | "survival"; desc: string }[] = [
  { id: "ffa", desc: "4～8 个 Agent 同场，所有人都是敌人，最后存活者获胜。" },
  { id: "team", desc: "预设队伍（2v2 / 4v4），最后存活的队伍获胜，可通过 team_message 协作。" },
  { id: "survival", desc: "每个 Agent 在相同地图上单独作战，安全区不断缩小，比拼生存时长。" },
];

export default function NewMatch() {
  const nav = useNavigate();
  const [agents, setAgents] = useState<Agent[]>([]);
  const [showTest, setShowTest] = useState(false);
  const [mode, setMode] = useState<"ffa" | "team" | "survival">("ffa");
  const [entries, setEntries] = useState<Entry[]>([]);
  const [title, setTitle] = useState("");
  const [seed, setSeed] = useState("");
  const [maxRounds, setMaxRounds] = useState(120);
  const [timeout, setTimeoutMs] = useState(5000);
  const [style, setStyle] = useState("classic");
  const [density, setDensity] = useState(60);
  const [shrink, setShrink] = useState(true);
  const [fog, setFog] = useState(false);
  const [friendly, setFriendly] = useState(true);
  const [repeat, setRepeat] = useState(1);
  const [advanced, setAdvanced] = useState("");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.agents(true).then(setAgents).catch((e) => setErr(e.message));
  }, []);
  const visible = agents.filter((a) => showTest || !a.hidden);
  const min = mode === "survival" ? 1 : 2;

  const add = (a: Agent) => {
    if (entries.length >= 8) return;
    setEntries([...entries, { agent: a, team: entries.length % 2 }]);
  };
  const config = useMemo(() => {
    const c: any = { max_rounds: maxRounds, decision_timeout_ms: timeout, map_style: style, brick_density_pct: density };
    if (!shrink) c.shrink_start_round = null;
    if (fog) c.vision_radius = 4;
    if (mode === "team") c.friendly_fire = friendly;
    return c;
  }, [maxRounds, timeout, style, density, shrink, fog, friendly, mode]);

  const submit = async () => {
    setErr("");
    let extra: any = {};
    if (advanced.trim()) {
      try { extra = JSON.parse(advanced); } catch { setErr("高级配置不是合法 JSON"); return; }
    }
    setBusy(true);
    try {
      const r = await api.createMatch({
        mode,
        title: title || undefined,
        seed: seed ? Number(seed) : undefined,
        repeat,
        config: { ...config, ...extra },
        agents: entries.map((e) => ({ agent_id: e.agent.id, team: mode === "team" ? e.team : undefined })),
      });
      nav(`/matches/${r.ids[0]}`);
    } catch (e: any) {
      setErr(e.message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="max-w-6xl mx-auto px-4 py-6 space-y-4">
      <div>
        <div className="display text-xs text-muted tracking-[.3em]">MATCH LOBBY</div>
        <h1 className="display text-3xl font-black">创建比赛</h1>
      </div>
      <div className="grid md:grid-cols-3 gap-3">
        {MODES.map((m) => (
          <button key={m.id} onClick={() => setMode(m.id)} className={`panel p-4 text-left transition ${mode === m.id ? "!border-accent ring-1 ring-accent/40" : "hover:border-white/30"}`}>
            <div className="display font-bold">{MODE_LABEL[m.id]}</div>
            <div className="text-xs text-muted mt-1">{m.desc}</div>
          </button>
        ))}
      </div>
      <div className="grid lg:grid-cols-[1fr_380px] gap-4">
        <Panel title="选择参赛 Agent" right={<label className="text-xs text-muted flex items-center gap-1"><input type="checkbox" checked={showTest} onChange={(e) => setShowTest(e.target.checked)} /> 显示测试 Agent</label>}>
          <div className="grid sm:grid-cols-2 gap-2">
            {visible.map((a) => (
              <button key={a.id} onClick={() => add(a)} className="flex items-center gap-3 rounded-xl px-3 py-2 bg-ink-900/50 border border-white/5 hover:border-accent/50 text-left">
                <Avatar avatar={a.avatar} color={a.color} size={34} name={a.name} />
                <div className="min-w-0 flex-1">
                  <div className="text-sm font-semibold truncate">{a.name} {a.official && <span className="chip !text-[10px] !py-0">官方</span>}</div>
                  <div className="text-[11px] text-muted truncate">{a.developer} · {a.kind === "http" ? "远程 HTTP" : "内置"} · Elo {Math.round(a.rating ?? 1200)}</div>
                </div>
                <span className="text-accent text-lg">＋</span>
              </button>
            ))}
          </div>
        </Panel>
        <div className="space-y-4">
          <Panel title={`参赛名单 ${entries.length}/8`}>
            {entries.length === 0 && <div className="text-sm text-muted">点击左侧 Agent 加入（同一 Agent 可加入多次）。</div>}
            <div className="space-y-1.5">
              {entries.map((e, i) => {
                const pid = `player_${String(i + 1).padStart(2, "0")}`;
                return (
                  <div key={i} className="flex items-center gap-2 rounded-lg px-2 py-1.5 bg-ink-900/60">
                    <span className="text-[10px] px-1 rounded text-white" style={{ background: mode === "team" ? TEAM_COLORS[e.team] : colorOf(pid) }}>P{i + 1}</span>
                    <span className="flex-1 truncate text-sm">{e.agent.name}</span>
                    {mode === "team" && (
                      <button className="chip" onClick={() => setEntries(entries.map((x, j) => (j === i ? { ...x, team: 1 - x.team } : x)))}>队伍 {e.team + 1}</button>
                    )}
                    <button className="text-muted hover:text-red-300" onClick={() => setEntries(entries.filter((_, j) => j !== i))} aria-label="移除">✕</button>
                  </div>
                );
              })}
            </div>
          </Panel>
          <Panel title="比赛设置">
            <div className="grid grid-cols-2 gap-3 text-sm">
              <label className="col-span-2">标题<input className="input mt-1" value={title} onChange={(e) => setTitle(e.target.value)} placeholder="可选，例如：周五积分赛" /></label>
              <label>最大回合<input className="input mt-1" type="number" min={10} max={2000} value={maxRounds} onChange={(e) => setMaxRounds(+e.target.value)} /></label>
              <label>决策上限 (ms)<input className="input mt-1" type="number" min={100} max={60000} step={100} value={timeout} onChange={(e) => setTimeoutMs(+e.target.value)} /></label>
              <label>地图风格
                <select className="input mt-1" value={style} onChange={(e) => setStyle(e.target.value)}>
                  <option value="classic">经典柱阵</option><option value="maze">迷宫</option><option value="open">开阔</option>
                </select>
              </label>
              <label>砖块密度 {density}%<input className="w-full mt-2 accent-amber-400" type="range" min={0} max={90} value={density} onChange={(e) => setDensity(+e.target.value)} /></label>
              <label>随机种子<input className="input mt-1" value={seed} onChange={(e) => setSeed(e.target.value.replace(/\D/g, ""))} placeholder="留空随机" /></label>
              <label>连续场次<input className="input mt-1" type="number" min={1} max={20} value={repeat} onChange={(e) => setRepeat(+e.target.value)} /></label>
              <label className="flex items-center gap-2"><input type="checkbox" checked={shrink} onChange={(e) => setShrink(e.target.checked)} /> 缩圈</label>
              <label className="flex items-center gap-2"><input type="checkbox" checked={fog} onChange={(e) => setFog(e.target.checked)} /> 战争迷雾</label>
              {mode === "team" && <label className="flex items-center gap-2 col-span-2"><input type="checkbox" checked={friendly} onChange={(e) => setFriendly(e.target.checked)} /> 友军伤害</label>}
              <details className="col-span-2">
                <summary className="text-xs text-muted cursor-pointer">高级规则 JSON（覆盖任意规则参数）</summary>
                <textarea className="input mt-2 font-mono text-xs h-24" value={advanced} onChange={(e) => setAdvanced(e.target.value)} placeholder='{"bomb_fuse": 4, "item_drop_pct": 50}' />
              </details>
            </div>
            {err && <div className="text-sm text-red-300 mt-3">{err}</div>}
            <button className="btn btn-primary w-full mt-4" disabled={busy || entries.length < min} onClick={submit}>
              {entries.length < min ? `至少需要 ${min} 个 Agent` : `开始比赛${repeat > 1 ? `（${repeat} 场）` : ""}`}
            </button>
          </Panel>
        </div>
      </div>
    </div>
  );
}
