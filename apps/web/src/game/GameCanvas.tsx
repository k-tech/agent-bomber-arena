import Phaser from "phaser";
import { useEffect, useRef } from "react";
import { usePlayback } from "../stores/playback";
import { ArenaScene } from "./ArenaScene";

/** Phaser board bound to the playback store. High-frequency rendering stays in Phaser. */
export function GameCanvas({ baseMs, teamColors = false, className = "" }: { baseMs: number; teamColors?: boolean; className?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const base = useRef(baseMs);
  base.current = baseMs;
  const sceneRef = useRef<ArenaScene | null>(null);

  useEffect(() => {
    if (sceneRef.current) sceneRef.current.teamColors = teamColors;
  }, [teamColors]);

  useEffect(() => {
    const scene = new ArenaScene();
    scene.teamColors = teamColors;
    sceneRef.current = scene;
    const game = new Phaser.Game({
      type: Phaser.AUTO,
      parent: ref.current!,
      width: 720,
      height: 720,
      backgroundColor: "#0b1020",
      pixelArt: true,
      banner: false,
      audio: { noAudio: true },
      scale: { mode: Phaser.Scale.FIT, autoCenter: Phaser.Scale.CENTER_BOTH },
      scene,
    });
    let lastCursor = -1;
    let lastToken = -1;
    let lastLane = -1;
    let lastLen = 0;
    const draw = () => {
      const s = usePlayback.getState();
      const f = s.frames[s.cursor];
      if (!f) return;
      const lane = Math.min(s.lane, f.lanes.length - 1);
      const animate = s.seekToken === lastToken && s.lane === lastLane && s.cursor === lastCursor + 1;
      const prev = s.frames[s.cursor - 1]?.lanes[lane] ?? null;
      scene.show(f.lanes[lane], prev, base.current / s.speed, animate);
      lastCursor = s.cursor;
      lastToken = s.seekToken;
      lastLane = s.lane;
    };
    draw();
    const unsub = usePlayback.subscribe((s) => {
      if (s.cursor !== lastCursor || s.seekToken !== lastToken || s.lane !== lastLane || (lastLen === 0 && s.frames.length > 0)) {
        lastLen = s.frames.length;
        draw();
      }
    });
    return () => {
      unsub();
      sceneRef.current = null;
      game.destroy(true);
    };
  }, []);

  return <div ref={ref} className={`w-full h-full ${className}`} />;
}

/** Advances the playback cursor at `baseMs / speed` per round. */
export function usePlaybackTicker(baseMs: number) {
  useEffect(() => {
    let timer: number;
    const tick = () => {
      const s = usePlayback.getState();
      let wait = baseMs / s.speed;
      if (s.playing && s.cursor < s.frames.length - 1) {
        s.advance();
        // Following a live match and lagging behind: catch up a little faster.
        const behind = s.frames.length - 1 - (s.cursor + 1);
        if (s.following && s.connection === "live" && behind > 1) wait = wait / 2;
      }
      timer = window.setTimeout(tick, Math.max(40, wait));
    };
    timer = window.setTimeout(tick, baseMs);
    return () => window.clearTimeout(timer);
  }, [baseMs]);
}
