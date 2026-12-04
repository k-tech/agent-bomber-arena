import { create } from "zustand";
import type { Frame, MatchSummary } from "../services/api";

export type Connection = "idle" | "connecting" | "live" | "replay" | "reconnecting" | "closed";

interface PlaybackState {
  matchId: string | null;
  summary: MatchSummary | null;
  frames: Frame[];
  /** Index into `frames` currently displayed. */
  cursor: number;
  playing: boolean;
  speed: number;
  /** Auto-advance to the newest frame while live. */
  following: boolean;
  ended: boolean;
  lane: number;
  connection: Connection;
  /** Bumped on seeks so the renderer redraws without animation. */
  seekToken: number;
  reset: (id: string) => void;
  setSummary: (s: MatchSummary) => void;
  addFrame: (f: Frame) => boolean;
  setConnection: (c: Connection) => void;
  setEnded: (e: boolean) => void;
  seek: (i: number) => void;
  step: (d: number) => void;
  advance: () => void;
  setPlaying: (p: boolean) => void;
  setSpeed: (s: number) => void;
  goLive: () => void;
  setLane: (l: number) => void;
}

export const usePlayback = create<PlaybackState>((set, get) => ({
  matchId: null,
  summary: null,
  frames: [],
  cursor: 0,
  playing: true,
  speed: 1,
  following: true,
  ended: false,
  lane: 0,
  connection: "idle",
  seekToken: 0,
  reset: (id) =>
    set({ matchId: id, summary: null, frames: [], cursor: 0, playing: true, speed: 1, following: true, ended: false, lane: 0, connection: "connecting", seekToken: 0 }),
  setSummary: (s) => set({ summary: s }),
  addFrame: (f) => {
    const { frames } = get();
    const last = frames.length ? frames[frames.length - 1].round : -1;
    if (f.round <= last) return true; // duplicate after resync
    if (f.round !== last + 1) return false; // gap: caller must resync
    set({ frames: [...frames, f] });
    return true;
  },
  setConnection: (c) => set({ connection: c }),
  setEnded: (e) => set({ ended: e }),
  seek: (i) => {
    const n = get().frames.length;
    if (!n) return;
    const c = Math.max(0, Math.min(n - 1, i));
    set({ cursor: c, following: c === n - 1 && get().connection === "live", seekToken: get().seekToken + 1 });
  },
  step: (d) => {
    get().setPlaying(false);
    get().seek(get().cursor + d);
  },
  advance: () => {
    const { cursor, frames } = get();
    if (cursor < frames.length - 1) set({ cursor: cursor + 1 });
  },
  setPlaying: (p) => set({ playing: p, following: p ? get().following : false }),
  setSpeed: (s) => set({ speed: s }),
  goLive: () => {
    const n = get().frames.length;
    set({ following: true, playing: true, cursor: Math.max(0, n - 1), seekToken: get().seekToken + 1 });
  },
  setLane: (l) => set({ lane: l, seekToken: get().seekToken + 1 }),
}));

/** Connects to the live feed with automatic reconnect + resync from the last round. */
export function connectMatch(id: string): () => void {
  let ws: WebSocket | null = null;
  let closed = false;
  let retry = 0;
  let timer: number | undefined;
  const st = usePlayback.getState;

  const open = () => {
    const frames = st().frames;
    const from = frames.length ? frames[frames.length - 1].round + 1 : 0;
    const proto = location.protocol === "https:" ? "wss" : "ws";
    ws = new WebSocket(`${proto}://${location.host}/ws/matches/${id}?from=${from}`);
    st().setConnection(frames.length ? "reconnecting" : "connecting");
    ws.onmessage = (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.type === "hello") {
        retry = 0;
        st().setSummary(msg.match);
        st().setConnection(msg.live ? "live" : "replay");
        if (!msg.live) usePlayback.setState({ following: false });
      } else if (msg.type === "frame") {
        const ok = st().addFrame(msg.frame);
        if (!ok) ws?.close(); // gap -> reconnect resyncs from the last good round
        else if (st().following && st().connection === "live") {
          // Stay close to the head while following live.
          const s = st();
          if (s.frames.length - 1 - s.cursor > 3) usePlayback.setState({ cursor: s.frames.length - 2 });
        }
      } else if (msg.type === "end") {
        if (msg.match) st().setSummary(msg.match);
        st().setEnded(true);
        closed = true;
        ws?.close();
      } else if (msg.type === "error") {
        closed = true;
        st().setConnection("closed");
      }
    };
    ws.onclose = () => {
      if (closed) {
        if (st().connection === "live") st().setConnection("closed");
        return;
      }
      st().setConnection("reconnecting");
      retry = Math.min(retry + 1, 6);
      timer = window.setTimeout(open, 300 * 2 ** retry);
    };
  };
  open();
  return () => {
    closed = true;
    window.clearTimeout(timer);
    ws?.close();
  };
}
