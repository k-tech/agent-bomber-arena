import type { ReactNode } from "react";
import { Link } from "react-router-dom";
import type { MatchSummary } from "../services/api";
import { colorOf, MODE_LABEL, STATUS_LABEL, timeAgo } from "../services/api";

export function Avatar({ avatar, color, size = 36, name }: { avatar?: string | null; color?: string | null; size?: number; name?: string }) {
  const c = color ?? "#3b4766";
  return (
    <div
      className="grid place-items-center rounded-xl shrink-0 select-none"
      style={{ width: size, height: size, background: `linear-gradient(135deg, ${c}55, ${c}22)`, border: `1px solid ${c}88`, fontSize: size * 0.5 }}
      aria-hidden
    >
      {avatar || (name ? name.slice(0, 1).toUpperCase() : "🤖")}
    </div>
  );
}

export function SlotDot({ playerId, color }: { playerId: string; color?: string }) {
  return <span className="inline-block w-2.5 h-2.5 rounded-sm shrink-0" style={{ background: color ?? colorOf(playerId) }} />;
}

export function StatusBadge({ status }: { status: string }) {
  if (status === "running" || status === "queued")
    return (
      <span className="chip border-red-500/50 text-red-300">
        <span className="live-dot" /> {status === "running" ? "LIVE" : "排队中"}
      </span>
    );
  const cls = status === "finished" ? "text-emerald-300 border-emerald-500/30" : status === "created" ? "text-sky-300 border-sky-500/30" : "text-muted";
  return <span className={`chip ${cls}`}>{STATUS_LABEL[status] ?? status}</span>;
}

export function Panel({ title, right, children, className = "" }: { title?: ReactNode; right?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={`panel p-4 ${className}`}>
      {(title || right) && (
        <div className="flex items-center justify-between mb-3 gap-2">
          <h2 className="panel-title">{title}</h2>
          {right}
        </div>
      )}
      {children}
    </section>
  );
}

export function StatTile({ label, value, hint }: { label: string; value: ReactNode; hint?: ReactNode }) {
  return (
    <div className="rounded-xl bg-ink-900/70 border border-white/5 px-3 py-2.5">
      <div className="text-[11px] text-muted">{label}</div>
      <div className="display text-xl font-bold mt-0.5 tabular-nums">{value}</div>
      {hint && <div className="text-[11px] text-muted mt-0.5">{hint}</div>}
    </div>
  );
}

/** Horizontal 0..100 score bar: one hue, value label in text ink. */
export function ScoreBar({ label, value, weight, note }: { label: string; value: number; weight?: number; note?: string }) {
  const v = Math.max(0, Math.min(100, value));
  return (
    <div className="group" title={`${label}: ${v.toFixed(1)} / 100${note ? ` · ${note}` : ""}`}>
      <div className="flex justify-between text-xs mb-1">
        <span className="text-txt">
          {label}
          {weight !== undefined && <span className="text-muted ml-1">×{Math.round(weight * 100)}%</span>}
        </span>
        <span className="tabular-nums text-txt">{v.toFixed(1)}</span>
      </div>
      <div className="h-2 rounded-full bg-ink-700 overflow-hidden">
        <div className="h-full rounded-full bg-[#338ced] group-hover:bg-[#519ced] transition-all" style={{ width: `${v}%` }} />
      </div>
    </div>
  );
}

export function Confidence({ level, n }: { level: string; n: number }) {
  const map: Record<string, [string, string]> = {
    none: ["无数据", "text-muted"],
    low: ["样本不足", "text-amber-300 border-amber-500/40"],
    medium: ["中等置信", "text-sky-300 border-sky-500/40"],
    high: ["高置信", "text-emerald-300 border-emerald-500/40"],
  };
  const [t, c] = map[level] ?? map.none;
  return <span className={`chip ${c}`} title={`基于 ${n} 场比赛`}>{t} · {n} 场</span>;
}

export function Empty({ children }: { children: ReactNode }) {
  return <div className="text-sm text-muted py-6 text-center">{children}</div>;
}

export function MatchRow({ m }: { m: MatchSummary }) {
  const winner = m.participants.find((p) => p.rank === 1 && !m.draw && m.status === "finished");
  return (
    <Link to={`/matches/${m.id}`} className="flex items-center gap-3 rounded-xl px-3 py-2.5 hover:bg-white/5 transition border border-transparent hover:border-white/10">
      <div className="display text-sm text-muted w-14">#{String(m.number).padStart(3, "0")}</div>
      <div className="flex -space-x-2">
        {m.participants.slice(0, 8).map((p) => (
          <div key={p.player_id} className="ring-2 ring-ink-900 rounded-xl">
            <Avatar avatar={p.avatar} color={p.color} size={26} name={p.name} />
          </div>
        ))}
      </div>
      <div className="min-w-0 flex-1">
        <div className="text-sm truncate">{m.title || m.participants.map((p) => p.name).join(" vs ")}</div>
        <div className="text-[11px] text-muted">
          {MODE_LABEL[m.mode]} · {m.status === "finished" ? `${m.final_round} 回合` : timeAgo(m.created_at)}
          {winner && <> · 🏆 {winner.name}</>}
          {m.status === "finished" && m.draw && <> · 平局</>}
          {m.winning_team !== null && m.status === "finished" && <> · 队伍 {m.winning_team + 1} 胜</>}
        </div>
      </div>
      <StatusBadge status={m.status} />
    </Link>
  );
}

export function Spinner() {
  return <div className="w-5 h-5 border-2 border-white/20 border-t-accent rounded-full animate-spin" />;
}
