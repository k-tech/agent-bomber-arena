import { createContext, lazy, Suspense, useContext, useEffect, useState } from "react";
import { NavLink, Route, Routes } from "react-router-dom";
import type { Meta } from "./services/api";
import { api } from "./services/api";
import { Spinner } from "./components/ui";
import Lobby from "./pages/Lobby";
import Matches from "./pages/Matches";
import NewMatch from "./pages/NewMatch";
import Agents from "./pages/Agents";
import AgentDetail from "./pages/AgentDetail";
import LeaderboardPage from "./pages/Leaderboard";
import Developers from "./pages/Developers";

const Watch = lazy(() => import("./pages/Watch"));

const MetaCtx = createContext<Meta | null>(null);
export const useMeta = () => useContext(MetaCtx);

function AdminToken({ meta }: { meta: Meta | null }) {
  const [open, setOpen] = useState(false);
  const [tok, setTok] = useState(localStorage.getItem("arena_admin_token") ?? "");
  if (!meta?.server.admin_required) return null;
  return (
    <div className="relative">
      <button className="btn btn-ghost !px-2 !py-1 text-xs" onClick={() => setOpen(!open)}>
        🔑 {localStorage.getItem("arena_admin_token") ? "管理员" : "访客"}
      </button>
      {open && (
        <div className="absolute right-0 top-10 panel p-3 w-72 z-50 space-y-2">
          <div className="text-xs text-muted">此竞技场开启了管理员令牌。创建/开始/取消比赛需要令牌。</div>
          <input className="input" type="password" value={tok} onChange={(e) => setTok(e.target.value)} placeholder="ARENA_ADMIN_TOKEN" />
          <button className="btn btn-primary w-full" onClick={() => { tok ? localStorage.setItem("arena_admin_token", tok) : localStorage.removeItem("arena_admin_token"); setOpen(false); }}>保存</button>
        </div>
      )}
    </div>
  );
}

export default function App() {
  const [meta, setMeta] = useState<Meta | null>(null);
  useEffect(() => {
    api.meta().then(setMeta).catch(() => {});
  }, []);
  const link = ({ isActive }: { isActive: boolean }) =>
    `px-3 py-1.5 rounded-lg text-sm whitespace-nowrap shrink-0 transition ${isActive ? "bg-white/10 text-txt" : "text-muted hover:text-txt"}`;
  return (
    <MetaCtx.Provider value={meta}>
      <div className="min-h-full flex flex-col">
        <header className="sticky top-0 z-40 border-b border-white/5 bg-ink-950/80 backdrop-blur">
          <div className="max-w-[1500px] mx-auto px-4 h-14 flex items-center gap-2 sm:gap-4">
            <NavLink to="/" className="flex items-center gap-2 sm:mr-2 shrink-0">
              <img src="/favicon.svg" className="w-7 h-7" alt="" />
              <span className="hidden sm:inline display font-black tracking-[.2em] text-sm whitespace-nowrap">AGENT<span className="text-accent"> ARENA</span></span>
            </NavLink>
            <nav className="flex gap-1 overflow-x-auto scroll-thin min-w-0">
              <NavLink to="/" end className={link}>大厅</NavLink>
              <NavLink to="/matches" className={link}>比赛</NavLink>
              <NavLink to="/agents" className={link}>Agents</NavLink>
              <NavLink to="/leaderboard" className={link}>排行榜</NavLink>
              <NavLink to="/developers" className={link}>开发者</NavLink>
            </nav>
            <div className="flex-1 hidden sm:block" />
            <AdminToken meta={meta} />
            <NavLink to="/new" className="btn btn-primary !py-1.5 text-sm whitespace-nowrap shrink-0">⚔<span className="hidden sm:inline"> 创建比赛</span></NavLink>
          </div>
        </header>
        <main className="flex-1">
          <Suspense fallback={<div className="p-10 grid place-items-center"><Spinner /></div>}>
            <Routes>
              <Route path="/" element={<Lobby />} />
              <Route path="/matches" element={<Matches />} />
              <Route path="/matches/:id" element={<Watch />} />
              <Route path="/new" element={<NewMatch />} />
              <Route path="/agents" element={<Agents />} />
              <Route path="/agents/:id" element={<AgentDetail />} />
              <Route path="/leaderboard" element={<LeaderboardPage />} />
              <Route path="/developers" element={<Developers />} />
              <Route path="*" element={<div className="p-10 text-center text-muted">页面不存在</div>} />
            </Routes>
          </Suspense>
        </main>
        <footer className="text-center text-[11px] text-muted py-6">
          Agent Bomber Arena · 协议 v{meta?.protocol_version ?? "-"} · 规则 v{meta?.rules_version ?? "-"} · Let Agents Fight. Let Intelligence Compete.
        </footer>
      </div>
    </MetaCtx.Provider>
  );
}
