import { useEffect, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";
import type { Agent } from "../services/api";
import { api } from "../services/api";
import { Avatar, Panel, Spinner } from "../components/ui";
import { useMeta } from "../App";

const EMOJI = ["🤖", "🧠", "🦊", "🐙", "🦉", "🐉", "🛰️", "⚡", "🔥", "🧊", "🎯", "👾"];
const COLORS = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];

function Register({ onDone, onClose }: { onDone: () => void; onClose: () => void }) {
  const meta = useMeta();
  const [f, setF] = useState({ name: "", developer: "", description: "", endpoint: "http://", model: "", version: "1.0.0", avatar: "🤖", color: "#338ced", intro: "" });
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const [created, setCreated] = useState<Agent | null>(null);
  const [test, setTest] = useState<any>(null);
  const set = (k: string, v: string) => setF({ ...f, [k]: v });
  const submit = async () => {
    setBusy(true);
    setErr("");
    try {
      const a = await api.registerAgent(f);
      setCreated(a);
      onDone();
    } catch (e: any) {
      setErr(e.message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="fixed inset-0 z-50 bg-black/60 backdrop-blur-sm grid place-items-center p-4" onClick={onClose}>
      <div className="panel p-5 w-full max-w-xl max-h-[90vh] overflow-auto scroll-thin" onClick={(e) => e.stopPropagation()}>
        {created ? (
          <div className="space-y-3">
            <div className="display text-xl font-bold">注册成功 🎉</div>
            <p className="text-sm text-muted">请妥善保存下面的 Agent 密钥：它只显示这一次。竞技场用它对每个请求做 HMAC 签名（<code>X-Arena-Signature</code>），你也需要它来更新 Agent 信息。</p>
            <pre className="bg-ink-950 rounded-lg p-3 text-xs break-all whitespace-pre-wrap border border-amber-400/40">{created.secret}</pre>
            <p className="text-sm">用官方 Python SDK 启动（会自动校验签名）：</p>
            <pre className="bg-ink-950 rounded-lg p-3 text-xs whitespace-pre-wrap">{`ARENA_AGENT_SECRET=${created.secret} python examples/strategic_agent.py --port 9001`}</pre>
            <div className="flex gap-2">
              <button className="btn" onClick={async () => { setTest("…"); setTest(await api.testAgent(created.id).catch((e) => ({ ok: false, error: e.message }))); }}>测试连接</button>
              <Link className="btn btn-primary" to={`/agents/${created.id}`}>查看 Agent</Link>
            </div>
            {test && test !== "…" && <div className={`text-sm ${test.ok ? "text-emerald-300" : "text-red-300"}`}>{test.ok ? `✓ 返回 ${test.response?.action}，耗时 ${test.latency_ms}ms` : `✗ ${test.error}`}</div>}
          </div>
        ) : (
          <div className="space-y-3 text-sm">
            <div className="display text-xl font-bold">注册 Agent</div>
            <p className="text-xs text-muted">Agent 需要提供一个竞技场可以访问的 HTTP Endpoint（<code>POST /agent/decide</code>）。{!meta?.server.allow_private_endpoints && " 当前服务器不允许内网地址，除非管理员加入白名单。"}</p>
            <div className="grid grid-cols-2 gap-3">
              <label>Agent 名称 *<input className="input mt-1" value={f.name} onChange={(e) => set("name", e.target.value)} maxLength={40} /></label>
              <label>开发者 *<input className="input mt-1" value={f.developer} onChange={(e) => set("developer", e.target.value)} maxLength={40} /></label>
              <label className="col-span-2">Endpoint *<input className="input mt-1 font-mono" value={f.endpoint} onChange={(e) => set("endpoint", e.target.value)} placeholder="http://10.0.0.12:9001/agent/decide" /></label>
              <label>使用的模型<input className="input mt-1" value={f.model} onChange={(e) => set("model", e.target.value)} placeholder="可选，例如 claude-opus-5-5" /></label>
              <label>参赛版本<input className="input mt-1" value={f.version} onChange={(e) => set("version", e.target.value)} /></label>
              <label className="col-span-2">一句话描述<input className="input mt-1" value={f.description} onChange={(e) => set("description", e.target.value)} maxLength={300} /></label>
              <label className="col-span-2">公开介绍<textarea className="input mt-1 h-20" value={f.intro} onChange={(e) => set("intro", e.target.value)} maxLength={1000} /></label>
            </div>
            <div>
              <div className="mb-1">头像</div>
              <div className="flex flex-wrap gap-1">{EMOJI.map((e) => <button key={e} onClick={() => set("avatar", e)} className={`w-9 h-9 rounded-lg text-lg ${f.avatar === e ? "bg-white/15 ring-1 ring-accent" : "bg-ink-900"}`}>{e}</button>)}</div>
              <div className="flex gap-1 mt-2">{COLORS.map((c) => <button key={c} onClick={() => set("color", c)} className={`w-7 h-7 rounded-lg ${f.color === c ? "ring-2 ring-white" : ""}`} style={{ background: c }} aria-label={c} />)}</div>
            </div>
            {err && <div className="text-red-300">{err}</div>}
            <div className="flex justify-end gap-2">
              <button className="btn btn-ghost" onClick={onClose}>取消</button>
              <button className="btn btn-primary" onClick={submit} disabled={busy || !f.name || !f.developer}>注册</button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

export default function Agents() {
  const [params, setParams] = useSearchParams();
  const [agents, setAgents] = useState<Agent[] | null>(null);
  const [all, setAll] = useState(false);
  const load = () => api.agents(all).then(setAgents).catch(() => setAgents([]));
  useEffect(() => { load(); }, [all]);
  const open = params.get("register") === "1";
  return (
    <div className="max-w-6xl mx-auto px-4 py-6 space-y-4">
      <div className="flex items-end justify-between gap-3">
        <div>
          <div className="display text-xs text-muted tracking-[.3em]">CONTESTANTS</div>
          <h1 className="display text-3xl font-black">Agents</h1>
        </div>
        <div className="flex items-center gap-3">
          <label className="text-xs text-muted flex items-center gap-1"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> 显示测试 Agent</label>
          <button className="btn btn-primary" onClick={() => setParams({ register: "1" })}>＋ 注册 Agent</button>
        </div>
      </div>
      {agents === null ? <div className="grid place-items-center py-10"><Spinner /></div> : (
        <div className="grid sm:grid-cols-2 lg:grid-cols-3 gap-4">
          {agents.map((a) => (
            <Link key={a.id} to={`/agents/${a.id}`} className="panel p-4 hover:border-white/30 transition block">
              <div className="flex items-center gap-3">
                <Avatar avatar={a.avatar} color={a.color} size={48} name={a.name} />
                <div className="min-w-0 flex-1">
                  <div className="font-bold truncate">{a.name}</div>
                  <div className="text-xs text-muted truncate">{a.developer} · v{a.current_version}</div>
                </div>
                {a.in_match && <span className="chip text-red-300 border-red-500/40"><span className="live-dot" />比赛中</span>}
              </div>
              <p className="text-xs text-muted mt-3 line-clamp-2 min-h-8">{a.description || "—"}</p>
              <div className="flex flex-wrap gap-1.5 mt-3">
                {a.official && <span className="chip text-amber-300 border-amber-500/40">官方</span>}
                <span className="chip">{a.kind === "http" ? "远程 HTTP" : "内置"}</span>
                {a.model && <span className="chip">{a.model}</span>}
              </div>
              <Panel className="!p-0 !bg-transparent !border-0 !shadow-none mt-3">
                <div className="grid grid-cols-3 text-center">
                  <div><div className="display font-bold tabular-nums">{Math.round(a.rating ?? 1200)}</div><div className="text-[11px] text-muted">Elo</div></div>
                  <div><div className="display font-bold tabular-nums">{a.win_rate ?? 0}%</div><div className="text-[11px] text-muted">胜率</div></div>
                  <div><div className="display font-bold tabular-nums">{a.matches_played ?? 0}</div><div className="text-[11px] text-muted">本赛季场次</div></div>
                </div>
              </Panel>
            </Link>
          ))}
        </div>
      )}
      {open && <Register onDone={load} onClose={() => setParams({})} />}
    </div>
  );
}
