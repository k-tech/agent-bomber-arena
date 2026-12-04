import { useEffect, useMemo, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { GameCanvas, usePlaybackTicker } from "../game/GameCanvas";
import type { Decision, Frame, GameEvent, MatchSummary, Participant, PlayerFrame, Statistics } from "../services/api";
import { api, CAUSE_LABEL, colorOf, MODE_LABEL, TEAM_COLORS } from "../services/api";
import { ACTION_ICON, describe } from "../services/format";
import { connectMatch, usePlayback } from "../stores/playback";
import { Avatar, Panel, SlotDot, Spinner, StatusBadge } from "../components/ui";
import { useMeta } from "../App";

interface Agg {
  n: number; valid: number; lat: number; tokens: number; cost: number; last?: Decision; strategies: Record<string, number>;
}

function aggregate(frames: Frame[], upto: number): Record<string, Agg> {
  const out: Record<string, Agg> = {};
  for (let i = 0; i <= upto && i < frames.length; i++) {
    for (const d of frames[i].decisions) {
      const a = (out[d.player_id] ??= { n: 0, valid: 0, lat: 0, tokens: 0, cost: 0, strategies: {} });
      a.n++;
      if (d.status === "ok") a.valid++;
      a.lat += d.latency_ms;
      a.tokens += (d.usage?.input_tokens ?? 0) + (d.usage?.output_tokens ?? 0);
      a.cost += d.usage?.cost_usd ?? 0;
      a.last = d;
      if (d.strategy) a.strategies[d.strategy] = (a.strategies[d.strategy] ?? 0) + 1;
    }
  }
  return out;
}

export default function Watch() {
  const { id = "" } = useParams();
  const meta = useMeta();
  const baseMs = meta?.server.round_ms || 450;
  const s = usePlayback();
  usePlaybackTicker(baseMs);

  useEffect(() => {
    usePlayback.getState().reset(id);
    return connectMatch(id);
  }, [id]);

  const frame = s.frames[s.cursor];
  const lane = frame ? Math.min(s.lane, frame.lanes.length - 1) : 0;
  const board = frame?.lanes[lane];
  const summary = s.summary;
  const parts = summary?.participants ?? [];
  const nameOf = (pid?: string | null) => parts.find((p) => p.player_id === pid)?.name ?? pid ?? "?";
  const agg = useMemo(() => aggregate(s.frames, s.cursor), [s.frames, s.cursor]);
  const isTeam = summary?.mode === "team";

  // Key events for the scrubber and the feed.
  const keyEvents = useMemo(() => {
    const out: { idx: number; e: GameEvent }[] = [];
    s.frames.forEach((f, idx) =>
      f.lanes.forEach((l, li) => {
        if (li !== lane) return;
        l.events.forEach((e) => {
          if (["player_killed", "player_forfeited", "player_quit", "zone_shrunk"].includes(e.type)) out.push({ idx, e });
        });
      }),
    );
    return out;
  }, [s.frames, lane]);

  const feed = useMemo(() => {
    const out: { round: number; text: string; tone: string; pid?: string }[] = [];
    for (let i = Math.max(0, s.cursor - 40); i <= s.cursor && i < s.frames.length; i++) {
      for (const e of s.frames[i].lanes[lane]?.events ?? []) {
        const d = describe(e, nameOf);
        if (d && e.type !== "bomb_placed") out.push({ round: e.round, text: d.text, tone: d.tone, pid: e.player_id });
      }
    }
    return out.slice(-14).reverse();
  }, [s.frames, s.cursor, lane, parts]);

  if (!frame || !board) {
    return (
      <div className="max-w-7xl mx-auto p-6">
        <Header summary={summary} round={0} maxRounds={summary?.max_rounds ?? 0} connection={s.connection} />
        <div className="panel p-10 mt-4 grid place-items-center gap-3 text-muted">
          {summary?.status === "created" ? (
            <>
              <div>比赛已创建，尚未开始。</div>
              <button className="btn btn-primary" onClick={() => api.startMatch(id).then(() => location.reload())}>开始比赛</button>
            </>
          ) : summary && ["cancelled", "aborted"].includes(summary.status) && !s.frames.length ? (
            <div>比赛{summary.status === "cancelled" ? "已取消" : "已中止"}。</div>
          ) : (
            <><Spinner /><div>正在连接比赛…</div></>
          )}
        </div>
      </div>
    );
  }

  const atEnd = s.cursor === s.frames.length - 1;
  const showEnd = s.ended && atEnd && frame.finished;
  const alive = board.players.filter((p) => p.alive).length;
  const zoneIn = board.zone.enabled && board.zone.next_shrink_round !== null ? board.zone.next_shrink_round - board.round : null;

  return (
    <div className="max-w-[1500px] mx-auto px-4 py-4">
      <Header summary={summary} round={frame.round} maxRounds={frame.max_rounds} connection={s.connection} />
      <div className="grid grid-cols-1 xl:grid-cols-[minmax(0,1fr)_400px] gap-4 mt-4">
        <div className="space-y-3 min-w-0">
          {frame.lanes.length > 1 && (
            <div className="flex flex-wrap gap-2">
              {frame.lanes.map((l, i) => {
                const p = l.players[0];
                return (
                  <button key={i} onClick={() => s.setLane(i)} className={`btn !py-1 text-xs ${i === lane ? "!border-accent text-accent" : ""}`}>
                    <SlotDot playerId={p.id} /> {p.name} {p.alive ? "" : "✖"}
                  </button>
                );
              })}
            </div>
          )}
          <div className="panel p-2 relative">
            <div className="aspect-square max-h-[78vh] mx-auto">
              <GameCanvas baseMs={baseMs} teamColors={isTeam} />
            </div>
            {showEnd && summary && <EndOverlay summary={summary} />}
          </div>
          <PlaybackBar keyEvents={keyEvents} nameOf={nameOf} />
          <MetricsStrip parts={parts} agg={agg} board={board.players} />
        </div>
        <div className="space-y-4 min-w-0">
          <Panel title="Match Information">
            <div className="grid grid-cols-3 gap-2 text-center">
              <Info label="回合" value={`${frame.round}/${frame.max_rounds}`} />
              <Info label="存活" value={`${alive}/${board.players.length}`} />
              <Info label="缩圈" value={zoneIn === null ? (board.zone.enabled ? "已停止" : "关闭") : zoneIn <= 0 ? "本回合" : `${zoneIn} 回合后`} warn={zoneIn !== null && zoneIn <= 3} />
            </div>
          </Panel>
          <Panel title="Player Status">
            <div className="space-y-2">
              {board.players.map((p) => (
                <PlayerCard key={p.id} p={p} part={parts.find((x) => x.player_id === p.id)} agg={agg[p.id]} team={isTeam} />
              ))}
            </div>
          </Panel>
          <Panel title="Recent Events">
            <div className="space-y-1.5 max-h-72 overflow-auto scroll-thin text-sm">
              {feed.length === 0 && <div className="text-muted text-xs">暂无事件</div>}
              {feed.map((f, i) => (
                <div key={i} className="flex gap-2 items-start">
                  <span className="text-[11px] text-muted tabular-nums w-9 shrink-0 pt-0.5">R{f.round}</span>
                  {f.pid && <span className="pt-1.5"><SlotDot playerId={f.pid} /></span>}
                  <span className={f.tone === "kill" ? "text-red-300" : f.tone === "item" ? "text-amber-200" : f.tone === "warn" ? "text-sky-200" : "text-txt"}>{f.text}</span>
                </div>
              ))}
            </div>
          </Panel>
        </div>
      </div>
    </div>
  );
}

function Header({ summary, round, maxRounds, connection }: { summary: MatchSummary | null; round: number; maxRounds: number; connection: string }) {
  const live = connection === "live";
  return (
    <div className="panel px-5 py-3 flex flex-wrap items-center gap-4 justify-between">
      <div>
        <div className="display text-xs text-muted">AGENT ARENA</div>
        <div className="display text-2xl font-black tracking-widest">
          {live ? <span className="text-red-400">LIVE </span> : <span className="text-accent-2">REPLAY </span>}
          BATTLE #{String(summary?.number ?? 0).padStart(3, "0")}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 text-sm text-muted">
        {summary && <span className="chip">{MODE_LABEL[summary.mode]}</span>}
        {summary && <StatusBadge status={summary.status} />}
        {summary?.replay_verified && <span className="chip text-emerald-300 border-emerald-500/30" title="重放结果与实时比赛的状态哈希一致">✓ 回放已校验</span>}
        <span className="chip">规则 v{summary?.rules_version ?? "-"}</span>
        <span className="chip">种子 {summary?.seed ?? "-"}</span>
        {connection === "reconnecting" && <span className="chip text-amber-300 border-amber-500/40">重新连接中…</span>}
        <span className="display text-lg text-txt tabular-nums">R {round}<span className="text-muted">/{maxRounds}</span></span>
      </div>
    </div>
  );
}

function Info({ label, value, warn }: { label: string; value: string; warn?: boolean }) {
  return (
    <div className="rounded-lg bg-ink-900/60 py-2">
      <div className="text-[11px] text-muted">{label}</div>
      <div className={`display font-bold tabular-nums ${warn ? "text-red-300" : ""}`}>{value}</div>
    </div>
  );
}

function PlayerCard({ p, part, agg, team }: { p: PlayerFrame; part?: Participant; agg?: Agg; team: boolean }) {
  const color = team && p.team !== null ? TEAM_COLORS[p.team] : colorOf(p.id);
  const last = agg?.last;
  return (
    <div className={`rounded-xl border px-3 py-2 transition ${p.alive ? "border-white/10 bg-ink-900/50" : "border-white/5 bg-ink-900/20 opacity-55"}`} style={{ borderLeft: `3px solid ${color}` }}>
      <div className="flex items-center gap-2">
        <Avatar avatar={part?.avatar} color={part?.color} size={28} name={p.name} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5 text-sm font-semibold truncate">
            <span className="text-[10px] px-1 rounded text-white" style={{ background: color }}>P{parseInt(p.id.replace(/\D/g, ""), 10)}</span>
            <span className="truncate">{p.name}</span>
            {team && p.team !== null && <span className="text-[10px] text-muted">队{p.team + 1}</span>}
          </div>
          <div className="text-[11px] text-muted truncate">
            {p.alive ? (last ? <>最近：<b className="text-txt">{ACTION_ICON[last.action] ?? ""} {last.action}</b> · {last.latency_ms}ms{last.status !== "ok" && <span className="text-amber-300"> · {last.status}</span>}</> : "等待决策") : <>✖ {CAUSE_LABEL[p.death_cause ?? ""] ?? "出局"} · R{p.death_round}</>}
          </div>
        </div>
        <div className="text-right">
          <div className="display tabular-nums font-bold">{p.score}</div>
          <div className="text-[10px] text-muted">分</div>
        </div>
      </div>
      <div className="flex gap-3 mt-1.5 text-[11px] text-muted tabular-nums">
        <span title="击杀">⚔ {p.kills}</span>
        <span title="炸弹（使用中/上限）">💣 {p.active_bombs}/{p.bomb_capacity}</span>
        <span title="爆炸范围">🔥 {p.bomb_range}</span>
        <span title="速度">⚡ {p.speed}</span>
        <span title="护盾">🛡 {p.shield}</span>
        <span title="道具">✦ {p.stats.items_collected}</span>
      </div>
      {p.alive && last?.reasoning && <div className="mt-1 text-[11px] text-sky-200/80 truncate" title={last.reasoning}>“{last.reasoning}”</div>}
    </div>
  );
}

function PlaybackBar({ keyEvents, nameOf }: { keyEvents: { idx: number; e: GameEvent }[]; nameOf: (id?: string | null) => string }) {
  const s = usePlayback();
  const n = s.frames.length;
  const liveHead = s.connection === "live" && !s.ended;
  const behind = n - 1 - s.cursor;
  return (
    <div className="panel px-3 py-2.5 flex flex-wrap items-center gap-3">
      <div className="flex items-center gap-1">
        <button className="btn !px-2.5 !py-1.5" onClick={() => s.step(-1)} title="上一回合">⏮</button>
        <button className="btn btn-primary !px-3 !py-1.5 w-20" onClick={() => s.setPlaying(!s.playing)}>{s.playing ? "⏸ 暂停" : "▶ 播放"}</button>
        <button className="btn !px-2.5 !py-1.5" onClick={() => s.step(1)} title="下一回合">⏭</button>
      </div>
      <div className="flex items-center gap-1">
        {[0.5, 1, 2, 4].map((v) => (
          <button key={v} className={`btn !px-2 !py-1 text-xs ${s.speed === v ? "!border-accent text-accent" : ""}`} onClick={() => s.setSpeed(v)}>{v}x</button>
        ))}
      </div>
      <div className="relative flex-1 min-w-[200px] h-8 flex items-center">
        <input type="range" min={0} max={Math.max(0, n - 1)} value={s.cursor} onChange={(e) => { s.setPlaying(false); s.seek(+e.target.value); }} className="w-full accent-amber-400" aria-label="跳转回合" />
        {keyEvents.map(({ idx, e }, i) => (
          <button key={i} onClick={() => { s.setPlaying(false); s.seek(idx); }} className="absolute top-0 w-2 h-2 -ml-1 rounded-full bg-red-400 hover:scale-150 transition"
            style={{ left: `${(idx / Math.max(1, n - 1)) * 100}%` }} title={`R${e.round} ${describe(e, nameOf)?.text ?? e.type}`} />
        ))}
      </div>
      <span className="text-xs text-muted tabular-nums">回合 {s.frames[s.cursor]?.round ?? 0}</span>
      {liveHead && (
        <button className={`btn !py-1 text-xs ${s.following && behind <= 2 ? "!border-red-500/60 text-red-300" : ""}`} onClick={s.goLive}>
          <span className="live-dot" /> {s.following && behind <= 2 ? "直播中" : `回到直播 (-${behind})`}
        </button>
      )}
    </div>
  );
}

function MetricsStrip({ parts, agg, board }: { parts: Participant[]; agg: Record<string, Agg>; board: PlayerFrame[] }) {
  return (
    <div className="panel overflow-x-auto scroll-thin">
      <table className="w-full text-sm">
        <thead>
          <tr className="text-[11px] text-muted text-left">
            <th className="px-3 py-2 font-normal">Agent</th>
            <th className="px-3 py-2 font-normal">Speed · 平均决策</th>
            <th className="px-3 py-2 font-normal">Strategy · 主策略</th>
            <th className="px-3 py-2 font-normal">Accuracy · 有效行动</th>
            <th className="px-3 py-2 font-normal">Cost · Token / 成本</th>
          </tr>
        </thead>
        <tbody>
          {board.map((p) => {
            const a = agg[p.id];
            const part = parts.find((x) => x.player_id === p.id);
            const top = a ? Object.entries(a.strategies).sort((x, y) => y[1] - x[1])[0]?.[0] : undefined;
            return (
              <tr key={p.id} className="border-t border-white/5">
                <td className="px-3 py-1.5 whitespace-nowrap"><span className="inline-flex items-center gap-2"><SlotDot playerId={p.id} />{p.name}{part?.model && <span className="text-[10px] text-muted">{part.model}</span>}</span></td>
                <td className="px-3 py-1.5 tabular-nums">{a ? `${(a.lat / a.n).toFixed(0)} ms` : "—"}</td>
                <td className="px-3 py-1.5">{top ?? "—"}</td>
                <td className="px-3 py-1.5 tabular-nums">{a ? `${((a.valid / a.n) * 100).toFixed(1)}%` : "—"}</td>
                <td className="px-3 py-1.5 tabular-nums">{a && a.tokens ? `${a.tokens.toLocaleString()} tok` : "—"}{a && a.cost ? ` · $${a.cost.toFixed(4)}` : ""}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function EndOverlay({ summary }: { summary: MatchSummary }) {
  const [stats, setStats] = useState<Statistics | null>(null);
  const [hidden, setHidden] = useState(false);
  const [tab, setTab] = useState<"rank" | "report">("rank");
  useEffect(() => {
    api.statistics(summary.id).then(setStats).catch(() => {});
  }, [summary.id, summary.status]);
  if (hidden) return <button className="btn absolute top-4 right-4" onClick={() => setHidden(false)}>🏆 查看结算</button>;
  const players = stats?.statistics.players ?? [];
  const champs = summary.participants.filter((p) => p.rank === 1);
  const title = summary.status === "cancelled" ? "比赛已取消" : summary.draw ? "平局" : summary.winning_team !== null ? `队伍 ${summary.winning_team + 1} 获胜` : "冠军";
  return (
    <div className="absolute inset-2 rounded-xl bg-ink-950/88 backdrop-blur-sm p-3 sm:p-5 overflow-auto scroll-thin">
      <div className="flex justify-between items-start">
        <div>
          <div className="display text-xs text-accent tracking-[.3em]">MATCH COMPLETE</div>
          <div className="display text-3xl font-black mt-1">{title}</div>
          <div className="flex flex-wrap gap-3 mt-3">
            {champs.map((c) => (
              <div key={c.player_id} className="flex items-center gap-2 rounded-xl px-3 py-2 bg-amber-400/10 border border-amber-400/40">
                <Avatar avatar={c.avatar} color={c.color} size={40} name={c.name} />
                <div>
                  <div className="font-bold">{c.name}</div>
                  <div className="text-[11px] text-muted">{c.developer}{c.model ? ` · ${c.model}` : ""}</div>
                </div>
                <span className="text-2xl">🏆</span>
              </div>
            ))}
          </div>
        </div>
        <div className="flex gap-2 shrink-0">
          <button className="btn whitespace-nowrap" onClick={() => { usePlayback.getState().seek(0); usePlayback.getState().setPlaying(true); }}>↺ 重播</button>
          <button className="btn" onClick={() => setHidden(true)}>✕</button>
        </div>
      </div>
      <div className="flex gap-2 mt-5">
        <button className={`btn !py-1 text-xs ${tab === "rank" ? "!border-accent text-accent" : ""}`} onClick={() => setTab("rank")}>最终排名</button>
        <button className={`btn !py-1 text-xs ${tab === "report" ? "!border-accent text-accent" : ""}`} onClick={() => setTab("report")}>战报 & 精彩时刻</button>
      </div>
      {tab === "rank" ? (
        <div className="overflow-x-auto mt-3">
          <table className="w-full text-sm">
            <thead>
              <tr className="text-[11px] text-muted text-left">
                {["#", "Agent", "击杀", "存活回合", "道具", "有效行动率", "平均决策", "P95", "Token", "成本"].map((h) => <th key={h} className="px-2 py-1.5 font-normal whitespace-nowrap">{h}</th>)}
              </tr>
            </thead>
            <tbody>
              {[...players].sort((a, b) => (a.rank ?? 99) - (b.rank ?? 99)).map((p) => (
                <tr key={p.player_id} className="border-t border-white/5">
                  <td className="px-2 py-1.5 display font-bold">{p.rank}</td>
                  <td className="px-2 py-1.5 whitespace-nowrap"><span className="inline-flex items-center gap-2"><SlotDot playerId={p.player_id} />{p.name}{!p.alive && p.death_cause && <span className="text-[10px] text-muted">{CAUSE_LABEL[p.death_cause]}</span>}</span></td>
                  <td className="px-2 py-1.5 tabular-nums">{p.kills}</td>
                  <td className="px-2 py-1.5 tabular-nums">{p.survival_rounds}</td>
                  <td className="px-2 py-1.5 tabular-nums">{p.items_collected ?? 0}</td>
                  <td className="px-2 py-1.5 tabular-nums">{p.valid_action_rate}%</td>
                  <td className="px-2 py-1.5 tabular-nums">{p.avg_latency_ms} ms</td>
                  <td className="px-2 py-1.5 tabular-nums">{p.p95_latency_ms} ms</td>
                  <td className="px-2 py-1.5 tabular-nums">{p.tokens ? p.tokens.toLocaleString() : "—"}</td>
                  <td className="px-2 py-1.5 tabular-nums">{p.cost_usd ? `$${p.cost_usd.toFixed(4)}` : "—"}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {!stats && <div className="py-4"><Spinner /></div>}
        </div>
      ) : (
        <div className="grid md:grid-cols-2 gap-4 mt-3">
          <pre className="whitespace-pre-wrap text-sm bg-ink-900/70 rounded-xl p-3 border border-white/5 font-sans">{stats?.statistics.report ?? "生成中…"}</pre>
          <div className="space-y-1.5">
            {(stats?.statistics.highlights ?? []).map((h, i) => (
              <button key={i} className="flex w-full text-left gap-2 text-sm rounded-lg px-2 py-1 hover:bg-white/5" disabled={h.round === null}
                onClick={() => { const st = usePlayback.getState(); const idx = st.frames.findIndex((f) => f.round === h.round); if (idx >= 0) { setHidden(true); st.setPlaying(false); st.seek(idx); } }}>
                <span className="text-[11px] text-muted w-10 shrink-0 pt-0.5">{h.round !== null ? `R${h.round}` : ""}</span>
                <span>{h.text}</span>
              </button>
            ))}
          </div>
        </div>
      )}
      <div className="mt-4 text-[11px] text-muted">
        战报完全由比赛事件生成。 <Link className="underline" to={`/leaderboard`}>查看排行榜 →</Link>
      </div>
    </div>
  );
}
