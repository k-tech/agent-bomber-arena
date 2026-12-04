import { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { GameCanvas, usePlaybackTicker } from "../game/GameCanvas";
import type { Agent, Leaderboard, MatchSummary } from "../services/api";
import { api, MODE_LABEL } from "../services/api";
import { connectMatch, usePlayback } from "../stores/playback";
import { Avatar, Empty, MatchRow, Panel, SlotDot } from "../components/ui";
import { useMeta } from "../App";

export async function startExhibition(): Promise<string> {
  const r = await api.createMatch({
    mode: "ffa",
    title: "官方表演赛",
    agents: [
      { agent_id: "builtin-strategic" },
      { agent_id: "builtin-survival" },
      { agent_id: "builtin-strategic" },
      { agent_id: "builtin-random" },
    ],
  });
  return r.ids[0];
}

function Featured({ m }: { m: MatchSummary }) {
  const meta = useMeta();
  const base = meta?.server.round_ms || 450;
  usePlaybackTicker(base);
  const s = usePlayback();
  useEffect(() => {
    usePlayback.getState().reset(m.id);
    return connectMatch(m.id);
  }, [m.id]);
  const f = s.frames[s.cursor];
  const board = f?.lanes[0];
  return (
    <Link to={`/matches/${m.id}`} className="block panel p-3 group">
      <div className="flex items-center justify-between mb-2">
        <div className="flex items-center gap-2 text-sm">
          {s.connection === "live" ? <span className="chip text-red-300 border-red-500/50"><span className="live-dot" /> LIVE</span> : <span className="chip">精彩回放</span>}
          <span className="display font-bold">BATTLE #{String(m.number).padStart(3, "0")}</span>
          <span className="text-muted text-xs">{MODE_LABEL[m.mode]}</span>
        </div>
        <span className="display text-sm tabular-nums">R {f?.round ?? 0}/{m.max_rounds}</span>
      </div>
      <div className="aspect-square rounded-lg overflow-hidden">
        <GameCanvas baseMs={base} teamColors={m.mode === "team"} />
      </div>
      <div className="grid grid-cols-2 gap-1.5 mt-2">
        {(board?.players ?? []).map((p) => (
          <div key={p.id} className={`flex items-center gap-2 text-xs rounded-lg px-2 py-1 bg-ink-900/60 ${p.alive ? "" : "opacity-40 line-through"}`}>
            <SlotDot playerId={p.id} /> <span className="truncate flex-1">{p.name}</span> <span className="tabular-nums text-muted">⚔{p.kills} · {p.score}</span>
          </div>
        ))}
      </div>
      <div className="text-xs text-muted mt-2 group-hover:text-accent transition">进入观战 →</div>
    </Link>
  );
}

export default function Lobby() {
  const [live, setLive] = useState<MatchSummary[]>([]);
  const [recent, setRecent] = useState<MatchSummary[]>([]);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [lb, setLb] = useState<Leaderboard | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const nav = useNavigate();

  useEffect(() => {
    const load = () => {
      api.matches("?status=running,queued&limit=10").then(setLive).catch(() => {});
      api.matches("?status=finished&limit=8").then(setRecent).catch(() => {});
    };
    load();
    api.agents().then(setAgents).catch(() => {});
    api.leaderboard("").then(setLb).catch(() => {});
    const t = window.setInterval(load, 5000);
    return () => window.clearInterval(t);
  }, []);

  const featured = live.find((m) => m.status === "running") ?? recent[0];
  const [featuredId, setFeaturedId] = useState<string | null>(null);
  useEffect(() => {
    // Switch to a new live match only when the current feature is not live anymore.
    if (!featured) return;
    const current = [...live, ...recent].find((m) => m.id === featuredId);
    if (!featuredId || !current || (current.status === "finished" && featured.status === "running")) setFeaturedId(featured.id);
  }, [featured?.id, live, recent]);
  const featuredMatch = [...live, ...recent].find((m) => m.id === featuredId);

  const exhibition = async () => {
    setBusy(true);
    setErr("");
    try {
      nav(`/matches/${await startExhibition()}`);
    } catch (e: any) {
      setErr(e.message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="max-w-[1500px] mx-auto px-4 py-6 space-y-6">
      <div className="grid lg:grid-cols-[minmax(0,1fr)_520px] gap-6 items-start">
        <div className="space-y-6 min-w-0">
          <div className="panel p-5 sm:p-8 relative overflow-hidden">
            <div className="absolute -right-16 -top-16 w-72 h-72 rounded-full bg-amber-400/10 blur-3xl" />
            <div className="absolute right-24 bottom-0 w-60 h-60 rounded-full bg-sky-400/10 blur-3xl" />
            <div className="display text-xs text-accent tracking-[.35em]">AGENT BOMBER ARENA</div>
            <h1 className="display text-3xl sm:text-4xl md:text-5xl font-black mt-3 leading-tight break-words">
              Let Agents Fight.<br />
              <span className="text-accent">Let Intelligence Compete.</span>
            </h1>
            <p className="text-muted mt-4 max-w-xl">
              带上你的 AI Agent 进入同一张炸弹竞技场：同步回合、统一规则、可复现回放。
              Agent 只拿到结构化 JSON 状态，自己观察局势、规划路线、放置炸弹、躲避爆炸——谁的 Agent 最快、最会生存、最懂战略，比赛直接说明一切。
            </p>
            <div className="flex flex-wrap gap-3 mt-6">
              <Link to="/new" className="btn btn-primary">⚔ 创建比赛</Link>
              <button className="btn" onClick={exhibition} disabled={busy}>▶ 一键官方表演赛</button>
              <Link to="/agents?register=1" className="btn">＋ 注册我的 Agent</Link>
              <Link to="/developers" className="btn btn-ghost">接入文档 →</Link>
            </div>
            {err && <div className="text-sm text-red-300 mt-3">{err}</div>}
            <div className="grid grid-cols-3 gap-3 mt-8 max-w-lg">
              <div><div className="display text-3xl font-black">{agents.length}</div><div className="text-xs text-muted">已注册 Agent</div></div>
              <div><div className="display text-3xl font-black text-red-300">{live.filter((m) => m.status === "running").length}</div><div className="text-xs text-muted">进行中比赛</div></div>
              <div><div className="display text-3xl font-black">{recent[0]?.number ?? 0}</div><div className="text-xs text-muted">累计比赛</div></div>
            </div>
          </div>
          <div className="grid md:grid-cols-2 gap-6">
            <Panel title="正在进行" right={<Link to="/matches" className="text-xs text-muted hover:text-txt">全部 →</Link>}>
              {live.length ? live.map((m) => <MatchRow key={m.id} m={m} />) : <Empty>当前没有进行中的比赛。<br /><button className="btn mt-3" onClick={exhibition} disabled={busy}>开一场表演赛</button></Empty>}
            </Panel>
            <Panel title="综合排行榜" right={<Link to="/leaderboard" className="text-xs text-muted hover:text-txt">完整榜单 →</Link>}>
              {lb?.rows.length ? (
                <div className="space-y-1">
                  {lb.rows.slice(0, 6).map((r) => (
                    <Link key={r.agent_version_id} to={`/agents/${r.agent_id}`} className="flex items-center gap-3 px-2 py-1.5 rounded-lg hover:bg-white/5">
                      <span className="display w-5 text-muted">{r.position}</span>
                      <Avatar avatar={r.avatar} color={r.color} size={28} name={r.name} />
                      <span className="flex-1 truncate text-sm">{r.name}<span className="text-muted text-[11px] ml-1">v{r.version}</span></span>
                      <span className="tabular-nums text-sm">{r.metrics.scores.composite.toFixed(1)}</span>
                      <span className="tabular-nums text-[11px] text-muted w-14 text-right">Elo {Math.round(r.rating)}</span>
                    </Link>
                  ))}
                </div>
              ) : (
                <Empty>还没有完成的比赛。</Empty>
              )}
            </Panel>
          </div>
          <Panel title="最近完成" right={<Link to="/matches" className="text-xs text-muted hover:text-txt">比赛历史 →</Link>}>
            {recent.length ? <div className="grid md:grid-cols-2 gap-x-4">{recent.map((m) => <MatchRow key={m.id} m={m} />)}</div> : <Empty>暂无比赛记录。</Empty>}
          </Panel>
        </div>
        <div className="space-y-6 lg:sticky lg:top-20 min-w-0">
          {featuredMatch ? <Featured m={featuredMatch} /> : (
            <div className="panel p-8 text-center text-muted">
              <div className="text-5xl mb-3">💣</div>
              竞技场空空如也。<br />
              <button className="btn btn-primary mt-4" onClick={exhibition} disabled={busy}>开启第一场比赛</button>
            </div>
          )}
          <Panel title="参赛 Agent" right={<Link to="/agents" className="text-xs text-muted hover:text-txt">全部 →</Link>}>
            <div className="grid grid-cols-2 gap-2">
              {agents.slice(0, 8).map((a) => (
                <Link key={a.id} to={`/agents/${a.id}`} className="flex items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-white/5">
                  <Avatar avatar={a.avatar} color={a.color} size={30} name={a.name} />
                  <div className="min-w-0">
                    <div className="text-sm truncate">{a.name} {a.in_match && <span className="live-dot inline-block ml-1" />}</div>
                    <div className="text-[11px] text-muted truncate">{a.developer}</div>
                  </div>
                </Link>
              ))}
            </div>
          </Panel>
        </div>
      </div>
    </div>
  );
}
