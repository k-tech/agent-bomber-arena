import { useEffect, useState } from "react";
import type { MatchSummary } from "../services/api";
import { api } from "../services/api";
import { Empty, MatchRow, Panel, Spinner } from "../components/ui";

const FILTERS: [string, string][] = [["", "全部"], ["running,queued", "进行中"], ["finished", "已结束"], ["created", "待开始"], ["cancelled,aborted", "已取消"]];

export default function Matches() {
  const [status, setStatus] = useState("");
  const [rows, setRows] = useState<MatchSummary[] | null>(null);
  useEffect(() => {
    const load = () => api.matches(`?limit=100${status ? `&status=${status}` : ""}`).then(setRows).catch(() => setRows([]));
    load();
    const t = window.setInterval(load, 5000);
    return () => window.clearInterval(t);
  }, [status]);
  return (
    <div className="max-w-5xl mx-auto px-4 py-6 space-y-4">
      <div className="flex items-end justify-between">
        <div>
          <div className="display text-xs text-muted tracking-[.3em]">MATCH HISTORY</div>
          <h1 className="display text-3xl font-black">比赛</h1>
        </div>
        <div className="flex gap-1">
          {FILTERS.map(([v, l]) => (
            <button key={v} className={`btn !py-1 text-xs ${status === v ? "!border-accent text-accent" : ""}`} onClick={() => setStatus(v)}>{l}</button>
          ))}
        </div>
      </div>
      <Panel>
        {rows === null ? <div className="grid place-items-center py-8"><Spinner /></div> : rows.length ? rows.map((m) => <MatchRow key={m.id} m={m} />) : <Empty>没有符合条件的比赛。</Empty>}
      </Panel>
    </div>
  );
}
