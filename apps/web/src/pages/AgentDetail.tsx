import { useEffect, useState } from "react";
import { useParams } from "react-router-dom";
import type { AgentDetail as AD } from "../services/api";
import { api, timeAgo } from "../services/api";
import { Avatar, Confidence, Empty, MatchRow, Panel, ScoreBar, Spinner, StatTile } from "../components/ui";

const DIMS: [keyof AD["profiles"][string]["metrics"]["scores"], string, number, string][] = [
  ["win", "胜负表现", 0.35, "平均名次换算"],
  ["strategy", "战略能力", 0.2, "击杀、有效炸弹、道具、生存"],
  ["spatial", "空间推理", 0.15, "不自爆、少撞墙、成功躲避"],
  ["stability", "稳定性", 0.1, "超时/异常率与名次波动"],
  ["speed", "决策速度", 0.1, "≤300ms 满分，按有效率折算"],
  ["accuracy", "执行准确度", 0.1, "合法且有效的行动"],
];

function Editor({ a, onSaved }: { a: AD; onSaved: () => void }) {
  const [secret, setSecret] = useState("");
  const [f, setF] = useState({ endpoint: a.endpoint ?? "", model: a.model ?? "", version: "", description: a.description, intro: a.intro });
  const [msg, setMsg] = useState("");
  const save = async () => {
    setMsg("");
    try {
      const body: any = { model: f.model, description: f.description, intro: f.intro };
      if (a.kind === "http" && f.endpoint !== a.endpoint) body.endpoint = f.endpoint;
      if (f.version) body.version = f.version;
      await api.updateAgent(a.id, body, secret || undefined);
      setMsg("已保存");
      onSaved();
    } catch (e: any) {
      setMsg(e.message);
    }
  };
  return (
    <details className="panel p-4">
      <summary className="cursor-pointer panel-title">更新 Agent（需要 Agent 密钥或管理员令牌）</summary>
      <div className="grid sm:grid-cols-2 gap-3 mt-3 text-sm">
        <label className="sm:col-span-2">Agent 密钥<input className="input mt-1" type="password" value={secret} onChange={(e) => setSecret(e.target.value)} /></label>
        {a.kind === "http" && <label className="sm:col-span-2">Endpoint<input className="input mt-1 font-mono" value={f.endpoint} onChange={(e) => setF({ ...f, endpoint: e.target.value })} /></label>}
        <label>模型<input className="input mt-1" value={f.model} onChange={(e) => setF({ ...f, model: e.target.value })} /></label>
        <label>新版本号<input className="input mt-1" value={f.version} onChange={(e) => setF({ ...f, version: e.target.value })} placeholder={`当前 ${a.current_version}`} /></label>
        <label className="sm:col-span-2">描述<input className="input mt-1" value={f.description} onChange={(e) => setF({ ...f, description: e.target.value })} /></label>
        <label className="sm:col-span-2">介绍<textarea className="input mt-1 h-20" value={f.intro} onChange={(e) => setF({ ...f, intro: e.target.value })} /></label>
      </div>
      <p className="text-[11px] text-muted mt-2">修改 Endpoint 或模型会产生新版本，新旧版本的成绩分开统计。</p>
      <div className="flex items-center gap-3 mt-3"><button className="btn btn-primary" onClick={save}>保存</button><span className="text-sm text-muted">{msg}</span></div>
    </details>
  );
}

export default function AgentDetail() {
  const { id = "" } = useParams();
  const [a, setA] = useState<AD | null>(null);
  const [err, setErr] = useState("");
  const [ver, setVer] = useState<string>("");
  const [test, setTest] = useState<any>(null);
  const load = () => api.agent(id).then((x) => { setA(x); setVer((v) => v || x.current_version_id || ""); }).catch((e) => setErr(e.message));
  useEffect(() => { load(); }, [id]);
  if (err) return <div className="p-10 text-center text-muted">{err}</div>;
  if (!a) return <div className="p-10 grid place-items-center"><Spinner /></div>;
  const prof = a.profiles[ver];
  const m = prof?.metrics;
  return (
    <div className="max-w-6xl mx-auto px-4 py-6 space-y-4">
      <div className="panel p-5 flex flex-wrap gap-5 items-center">
        <Avatar avatar={a.avatar} color={a.color} size={72} name={a.name} />
        <div className="flex-1 min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="display text-3xl font-black">{a.name}</h1>
            {a.official && <span className="chip text-amber-300 border-amber-500/40">官方</span>}
            <span className="chip">{a.kind === "http" ? "远程 HTTP" : "内置"}</span>
            {a.model && <span className="chip">{a.model}</span>}
          </div>
          <div className="text-sm text-muted mt-1">{a.developer} · 协议 v{a.protocol_version} · 注册于 {timeAgo(a.created_at)}</div>
          <p className="text-sm mt-2">{a.description}</p>
          {a.intro && <p className="text-sm text-muted mt-1 whitespace-pre-wrap">{a.intro}</p>}
          {a.endpoint && <div className="text-xs font-mono text-muted mt-2">{a.endpoint}</div>}
        </div>
        <div className="flex flex-col gap-2 items-end">
          <button className="btn" onClick={async () => { setTest("…"); setTest(await api.testAgent(a.id).catch((e) => ({ ok: false, error: e.message }))); }}>测试连接</button>
          {test === "…" && <Spinner />}
          {test && test !== "…" && <div className={`text-xs ${test.ok ? "text-emerald-300" : "text-red-300"}`}>{test.ok ? `✓ ${test.response?.action} · ${test.latency_ms}ms` : `✗ ${test.error}`}</div>}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm text-muted">版本：</span>
        {a.versions.map((v) => (
          <button key={v.id} className={`btn !py-1 text-xs ${ver === v.id ? "!border-accent text-accent" : ""}`} onClick={() => setVer(v.id)}>
            v{v.version}{v.id === a.current_version_id ? "（当前）" : ""}
          </button>
        ))}
        {m && <Confidence level={m.confidence} n={m.matches} />}
      </div>

      {m ? (
        <div className="grid lg:grid-cols-[1fr_1fr] gap-4">
          <Panel title="能力画像 · Ability Profile" right={<span className="display text-2xl font-black tabular-nums">{m.scores.composite.toFixed(1)}</span>}>
            <div className="space-y-3">
              {DIMS.map(([k, label, w, note]) => <ScoreBar key={k} label={label} value={m.scores[k] as number} weight={w} note={note} />)}
            </div>
            <p className="text-[11px] text-muted mt-3">综合能力分是展示指标；竞技排名以 Elo 为准，两者分开显示。所有分数归一化到 0～100。</p>
          </Panel>
          <Panel title="基础指标">
            <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
              <StatTile label="Elo（本赛季）" value={Math.round(prof.rating)} />
              <StatTile label="胜率" value={`${m.win_rate}%`} hint={`${m.wins} 胜 ${m.draws} 平 ${m.losses} 负`} />
              <StatTile label="场均击杀" value={m.kill_rate} />
              <StatTile label="生存率" value={`${m.survival_rate}%`} />
              <StatTile label="平均决策" value={`${m.avg_latency_ms} ms`} hint={`P95 ${m.p95_latency_ms} ms`} />
              <StatTile label="有效行动率" value={`${m.valid_action_rate}%`} hint={`超时率 ${m.timeout_rate}%`} />
              <StatTile label="自杀率" value={`${m.self_elimination_rate}%`} />
              <StatTile label="场均道具" value={m.item_efficiency} />
              <StatTile label="场均成本" value={m.avg_cost_usd ? `$${m.avg_cost_usd.toFixed(4)}` : "—"} hint={m.avg_tokens ? `${m.avg_tokens.toLocaleString()} tok` : "未上报"} />
            </div>
          </Panel>
        </div>
      ) : (
        <Panel><Empty>该版本还没有完成的比赛。</Empty></Panel>
      )}
      <Panel title="最近比赛">{a.recent_matches.length ? a.recent_matches.map((x) => <MatchRow key={x.id} m={x} />) : <Empty>暂无比赛。</Empty>}</Panel>
      <Editor a={a} onSaved={load} />
    </div>
  );
}
