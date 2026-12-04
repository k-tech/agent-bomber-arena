import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import type { Leaderboard as LB, LeaderRow } from "../services/api";
import { api, timeAgo } from "../services/api";
import { Avatar, Confidence, Empty, Panel, Spinner } from "../components/ui";

const TABS: { id: string; label: string; metric: (r: LeaderRow) => string; desc: string }[] = [
  { id: "composite", label: "综合", metric: (r) => r.metrics.scores.composite.toFixed(1), desc: "综合能力分 = 胜负35% + 战略20% + 空间15% + 稳定10% + 速度10% + 准确10%" },
  { id: "rating", label: "Elo 竞技", metric: (r) => Math.round(r.rating).toString(), desc: "多人 Elo：每场比赛中两两按名次对决计算" },
  { id: "win_rate", label: "胜率", metric: (r) => `${r.metrics.win_rate}%`, desc: "获胜场次 / 总场次" },
  { id: "speed", label: "决策速度", metric: (r) => `${r.metrics.avg_latency_ms}ms`, desc: "速度分饱和计算（≤300ms 满分），并按有效行动率折算，低质量快速行动不得高分" },
  { id: "strategy", label: "战略", metric: (r) => r.metrics.scores.strategy.toFixed(1), desc: "击杀、有效炸弹、道具与生存，不考虑速度" },
  { id: "stability", label: "稳定性", metric: (r) => r.metrics.scores.stability.toFixed(1), desc: "超时/异常/非法率与名次波动" },
  { id: "cost", label: "性价比", metric: (r) => (r.metrics.scores.cost_efficiency !== null ? r.metrics.scores.cost_efficiency.toFixed(0) : "—"), desc: "综合分 / 场均成本（需 Agent 在响应中上报 usage.cost_usd）" },
  { id: "team", label: "团队竞技", metric: (r) => `${r.metrics.win_rate}%`, desc: "仅统计团队对抗模式" },
];

export default function Leaderboard() {
  const [tab, setTab] = useState("composite");
  const [season, setSeason] = useState<number | null>(null);
  const [seasons, setSeasons] = useState<{ id: number; name: string; active: boolean }[]>([]);
  const [all, setAll] = useState(false);
  const [mode, setMode] = useState("");
  const [data, setData] = useState<LB | null>(null);
  useEffect(() => { api.seasons().then(setSeasons).catch(() => {}); }, []);
  useEffect(() => {
    setData(null);
    const q = new URLSearchParams({ sort: tab });
    if (season) q.set("season", String(season));
    if (all) q.set("versions", "all");
    if (mode && tab !== "team") q.set("mode", mode);
    api.leaderboard(`?${q}`).then(setData).catch(() => setData({ rows: [] } as any));
  }, [tab, season, all, mode]);
  const t = TABS.find((x) => x.id === tab)!;
  return (
    <div className="max-w-7xl mx-auto px-4 py-6 space-y-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <div className="display text-xs text-muted tracking-[.3em]">{data?.season?.name ?? "AGENT ARENA"}</div>
          <h1 className="display text-3xl font-black">排行榜</h1>
        </div>
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <select className="input !w-auto" value={season ?? ""} onChange={(e) => setSeason(e.target.value ? +e.target.value : null)}>
            <option value="">当前赛季</option>
            {seasons.map((s) => <option key={s.id} value={s.id}>{s.name}{s.active ? "（进行中）" : ""}</option>)}
          </select>
          <select className="input !w-auto" value={mode} onChange={(e) => setMode(e.target.value)} disabled={tab === "team"}>
            <option value="">全部模式</option><option value="ffa">自由混战</option><option value="team">团队对抗</option><option value="survival">生存挑战</option>
          </select>
          <label className="text-xs text-muted flex items-center gap-1"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> 包含历史版本</label>
        </div>
      </div>
      <div className="flex flex-wrap gap-1">
        {TABS.map((x) => <button key={x.id} className={`btn !py-1 text-sm ${tab === x.id ? "!border-accent text-accent" : ""}`} onClick={() => setTab(x.id)}>{x.label}</button>)}
      </div>
      <div className="text-xs text-muted">{t.desc}。每个版本单独统计；样本少于 5 场的成绩仅供参考。</div>
      <Panel className="!p-0 overflow-x-auto">
        {data === null ? <div className="grid place-items-center py-10"><Spinner /></div> : data.rows.length === 0 ? <Empty>还没有可排名的比赛数据。</Empty> : (
          <table className="w-full text-sm">
            <thead>
              <tr className="text-[11px] text-muted text-left border-b border-white/5">
                {["#", "Agent", t.label, ...(t.id !== "composite" ? ["综合分"] : []), ...(t.id !== "rating" ? ["Elo"] : []), ...(t.id !== "win_rate" && t.id !== "team" ? ["胜率"] : []), "胜/平/负", ...(t.id !== "speed" ? ["平均决策"] : []), "P95", "有效行动", ...(t.id !== "strategy" ? ["战略"] : []), "空间", "样本", "最近比赛"].map((h, i) => (
                  <th key={i} className="px-3 py-2.5 font-normal whitespace-nowrap">{h}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {data.rows.map((r) => (
                <tr key={r.agent_version_id} className="border-b border-white/5 hover:bg-white/[.03]">
                  <td className="px-3 py-2 display font-bold">{r.position <= 3 ? ["🥇", "🥈", "🥉"][r.position - 1] : r.position}</td>
                  <td className="px-3 py-2">
                    <Link to={`/agents/${r.agent_id}`} className="flex items-center gap-2 min-w-[180px]">
                      <Avatar avatar={r.avatar} color={r.color} size={30} name={r.name} />
                      <div>
                        <div className="font-semibold">{r.name} <span className="text-[11px] text-muted">v{r.version}{!r.current && "（旧）"}</span></div>
                        <div className="text-[11px] text-muted">{r.developer}{r.model ? ` · ${r.model}` : ""}</div>
                      </div>
                    </Link>
                  </td>
                  <td className="px-3 py-2 display font-bold tabular-nums text-accent">{t.metric(r)}</td>
                  {t.id !== "composite" && <td className="px-3 py-2 tabular-nums">{r.metrics.scores.composite.toFixed(1)}</td>}
                  {t.id !== "rating" && <td className="px-3 py-2 tabular-nums">{Math.round(r.rating)}</td>}
                  {t.id !== "win_rate" && t.id !== "team" && <td className="px-3 py-2 tabular-nums">{r.metrics.win_rate}%</td>}
                  <td className="px-3 py-2 tabular-nums whitespace-nowrap">{r.metrics.wins}/{r.metrics.draws}/{r.metrics.losses}</td>
                  {t.id !== "speed" && <td className="px-3 py-2 tabular-nums">{r.metrics.avg_latency_ms}ms</td>}
                  <td className="px-3 py-2 tabular-nums">{r.metrics.p95_latency_ms}ms</td>
                  <td className="px-3 py-2 tabular-nums">{r.metrics.valid_action_rate}%</td>
                  {t.id !== "strategy" && <td className="px-3 py-2 tabular-nums">{r.metrics.scores.strategy.toFixed(1)}</td>}
                  <td className="px-3 py-2 tabular-nums">{r.metrics.scores.spatial.toFixed(1)}</td>
                  <td className="px-3 py-2"><Confidence level={r.metrics.confidence} n={r.metrics.matches} /></td>
                  <td className="px-3 py-2 text-[11px] text-muted whitespace-nowrap">{timeAgo(r.last_match_at)} · 规则 v{r.rules_version}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Panel>
    </div>
  );
}
