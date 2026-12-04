// Phaser scene: renders one board frame and animates the transition from the previous one.
// The scene is a pure viewer; it never changes match state.
import Phaser from "phaser";
import type { BoardFrame, GameEvent, PlayerFrame } from "../services/api";
import { colorOf } from "../services/api";
import { makeTextures, TILE } from "./textures";

const key = (x: number, y: number) => `${x},${y}`;
const hex = (c: string) => parseInt(c.slice(1), 16);
const ITEM_ICON: Record<string, string> = {
  bomb_up: "icon_bomb_up", fire_up: "icon_fire_up", speed_up: "icon_speed_up", shield: "icon_shield", radar: "icon_radar",
};
const ITEM_POP: Record<string, string> = { bomb_up: "+1 炸弹", fire_up: "+1 火力", speed_up: "加速", shield: "护盾", radar: "雷达" };

interface PlayerSprite {
  root: Phaser.GameObjects.Container;
  body: Phaser.GameObjects.Image;
  accent: Phaser.GameObjects.Image;
  shield: Phaser.GameObjects.Image;
  label: Phaser.GameObjects.Text;
  alive: boolean;
  bob?: Phaser.Tweens.Tween;
}

export class ArenaScene extends Phaser.Scene {
  private w = 0;
  private h = 0;
  private blocks = new Map<string, { kind: string; img: Phaser.GameObjects.Image }>();
  private floor: Phaser.GameObjects.Image[] = [];
  private bombs = new Map<number, Phaser.GameObjects.Container>();
  private items = new Map<string, Phaser.GameObjects.Container>();
  private players = new Map<string, PlayerSprite>();
  private zoneGfx!: Phaser.GameObjects.Graphics;
  private sparks!: Phaser.GameObjects.Particles.ParticleEmitter;
  private debris!: Phaser.GameObjects.Particles.ParticleEmitter;
  private smoke!: Phaser.GameObjects.Particles.ParticleEmitter;
  private ready = false;
  private pending: (() => void) | null = null;
  public teamColors = false;

  constructor() {
    super("arena");
  }

  create() {
    makeTextures(this);
    this.zoneGfx = this.add.graphics().setDepth(1.5);
    this.sparks = this.add.particles(0, 0, "spark", {
      speed: { min: 60, max: 260 }, lifespan: { min: 250, max: 600 }, scale: { start: 1.4, end: 0 },
      tint: [0xffe066, 0xff9f1c, 0xff4d1a, 0xffffff], emitting: false, blendMode: "ADD",
    }).setDepth(9);
    this.debris = this.add.particles(0, 0, "spark", {
      speed: { min: 40, max: 160 }, lifespan: { min: 300, max: 700 }, gravityY: 400, scale: { start: 1.6, end: 0.4 },
      tint: [0xb7792f, 0xd99a48, 0x5b3a1e], emitting: false,
    }).setDepth(8);
    this.smoke = this.add.particles(0, 0, "puff", {
      speed: { min: 10, max: 40 }, lifespan: 700, scale: { start: 0.6, end: 1.6 }, alpha: { start: 0.35, end: 0 },
      tint: 0x8f9bb8, emitting: false,
    }).setDepth(8);
    this.ready = true;
    this.pending?.();
    this.pending = null;
  }

  private cx(x: number) {
    return x * TILE + TILE / 2;
  }
  private cy(y: number) {
    return y * TILE + TILE / 2;
  }

  private playerColor(p: PlayerFrame) {
    if (this.teamColors && p.team !== null) return p.team === 0 ? "#338ced" : "#e76624";
    return colorOf(p.id);
  }

  /** Draws `board`; animates from `prev` when `animate`. */
  show(board: BoardFrame, prev: BoardFrame | null, duration: number, animate: boolean) {
    if (!this.ready) {
      this.pending = () => this.show(board, prev, duration, animate);
      return;
    }
    if (board.width !== this.w || board.height !== this.h) {
      this.rebuildFloor(board.width, board.height);
      animate = false;
    }
    if (!animate) this.clearDynamic();
    const d = Math.max(60, duration);
    this.syncBlocks(board, animate, d);
    this.syncItems(board, animate, d);
    this.syncBombs(board, animate);
    this.syncPlayers(board, animate, d);
    this.drawZone(board);
    if (animate) this.playEvents(board.events, board, d);
  }

  private rebuildFloor(w: number, h: number) {
    this.w = w;
    this.h = h;
    this.scale.setGameSize(w * TILE, h * TILE);
    this.cameras.main.setBounds(0, 0, w * TILE, h * TILE);
    this.floor.forEach((f) => f.destroy());
    this.floor = [];
    for (let y = 0; y < h; y++)
      for (let x = 0; x < w; x++)
        this.floor.push(this.add.image(this.cx(x), this.cy(y), (x + y) % 2 ? "floor" : "floor2").setDepth(0));
    this.blocks.forEach((b) => b.img.destroy());
    this.blocks.clear();
  }

  private clearDynamic() {
    this.bombs.forEach((b) => b.destroy());
    this.bombs.clear();
    this.items.forEach((i) => i.destroy());
    this.items.clear();
    this.players.forEach((p) => p.root.destroy());
    this.players.clear();
    this.children.list.filter((c) => c.getData && c.getData("fx")).forEach((c) => c.destroy());
  }

  private syncBlocks(board: BoardFrame, animate: boolean, d: number) {
    const zoneCells = new Set<string>();
    for (const e of board.events) if (e.type === "zone_shrunk") for (const c of e.data.cells) zoneCells.add(key(c[0], c[1]));
    for (let y = 0; y < board.height; y++) {
      const row = board.tiles[y];
      for (let x = 0; x < board.width; x++) {
        const ch = row[x];
        const k = key(x, y);
        const cur = this.blocks.get(k);
        const want = ch === "#" ? "wall" : ch === "+" ? "brick" : null;
        if (cur?.kind === want || (want === "wall" && cur?.kind === "zonewall")) continue;
        if (cur) {
          const img = cur.img;
          this.blocks.delete(k);
          if (animate && cur.kind === "brick") {
            this.debris.explode(14, this.cx(x), this.cy(y));
            this.tweens.add({ targets: img, scale: 0.2, alpha: 0, angle: 25, duration: d * 0.5, onComplete: () => img.destroy() });
          } else img.destroy();
        }
        if (want) {
          const isZone = zoneCells.has(k) || (want === "wall" && this.isInsideBorder(x, y, board) && this.outsideZone(x, y, board));
          const tex = isZone ? "zonewall" : want;
          const img = this.add.image(this.cx(x), this.cy(y), tex).setDepth(4 + y * 0.001);
          this.blocks.set(k, { kind: isZone ? "zonewall" : want, img });
          if (animate && isZone) {
            img.y -= TILE * 1.5;
            img.alpha = 0;
            this.tweens.add({ targets: img, y: this.cy(y), alpha: 1, duration: d * 0.6, ease: "Bounce.easeOut" });
          }
        }
      }
    }
  }

  private isInsideBorder(x: number, y: number, b: BoardFrame) {
    return x > 0 && y > 0 && x < b.width - 1 && y < b.height - 1;
  }
  /** Cells swallowed by the closing zone (outside the current safe rectangle). */
  private outsideZone(x: number, y: number, b: BoardFrame) {
    const [ax, ay] = b.zone.safe_min;
    const [bx, by] = b.zone.safe_max;
    return x < ax || y < ay || x > bx || y > by;
  }

  private syncItems(board: BoardFrame, animate: boolean, d: number) {
    const want = new Map(board.items.map((i) => [key(i.position[0], i.position[1]) + ":" + i.type, i]));
    for (const [k, c] of this.items) {
      if (!want.has(k)) {
        this.items.delete(k);
        if (animate) this.tweens.add({ targets: c, y: c.y - 20, alpha: 0, scale: 1.4, duration: d * 0.5, onComplete: () => c.destroy() });
        else c.destroy();
      }
    }
    for (const [k, it] of want) {
      if (this.items.has(k)) continue;
      const [x, y] = it.position;
      const c = this.add.container(this.cx(x), this.cy(y), [
        this.add.image(0, 0, "item_base"),
        this.add.image(0, 0, ITEM_ICON[it.type] ?? "icon_radar"),
      ]).setDepth(2);
      this.tweens.add({ targets: c, y: c.y - 3, duration: 700, yoyo: true, repeat: -1, ease: "Sine.easeInOut" });
      if (animate) {
        c.setScale(0);
        this.tweens.add({ targets: c, scale: 0.85, duration: d * 0.5, ease: "Back.easeOut" });
      } else c.setScale(0.85);
      this.items.set(k, c);
    }
  }

  private syncBombs(board: BoardFrame, animate: boolean) {
    const want = new Map(board.bombs.map((b) => [b.id, b]));
    for (const [id, c] of this.bombs) {
      if (!want.has(id)) {
        this.bombs.delete(id);
        c.destroy();
      }
    }
    for (const b of board.bombs) {
      let c = this.bombs.get(b.id);
      if (!c) {
        const img = this.add.image(0, 0, "bomb");
        const ring = this.add.text(0, -TILE * 0.62, "", { fontFamily: "monospace", fontSize: "13px", color: "#ffd166", stroke: "#000", strokeThickness: 3 }).setOrigin(0.5);
        c = this.add.container(this.cx(b.position[0]), this.cy(b.position[1]), [img, ring]).setDepth(3);
        c.setData("img", img);
        c.setData("label", ring);
        if (animate) {
          c.setScale(0.2);
          this.tweens.add({ targets: c, scale: 0.9, duration: 180, ease: "Back.easeOut" });
        } else c.setScale(0.9);
        this.bombs.set(b.id, c);
      }
      const img = c.getData("img") as Phaser.GameObjects.Image;
      (c.getData("label") as Phaser.GameObjects.Text).setText(String(b.fuse));
      const prevTween = c.getData("pulse") as Phaser.Tweens.Tween | undefined;
      prevTween?.remove();
      img.setScale(1);
      const urgent = b.fuse <= 1;
      img.setTint(urgent ? 0xff8080 : 0xffffff);
      const t = this.tweens.add({ targets: img, scale: urgent ? 1.18 : 1.07, duration: urgent ? 110 : 320, yoyo: true, repeat: -1 });
      c.setData("pulse", t);
    }
  }

  private makePlayer(p: PlayerFrame): PlayerSprite {
    const color = hex(this.playerColor(p));
    const shadow = this.add.image(0, TILE * 0.38, "shadow");
    const body = this.add.image(0, 0, "bot_body");
    const accent = this.add.image(0, 0, "bot_accent").setTint(color);
    const shield = this.add.image(0, 0, "shield_ring").setVisible(false);
    const slot = p.id.replace(/\D/g, "").replace(/^0/, "");
    const label = this.add
      .text(0, -TILE * 0.62, `P${slot}`, { fontFamily: "monospace", fontSize: "12px", color: "#ffffff", backgroundColor: this.playerColor(p), padding: { x: 3, y: 1 } })
      .setOrigin(0.5);
    const root = this.add.container(this.cx(p.position[0]), this.cy(p.position[1]), [shadow, body, accent, shield, label]).setDepth(5);
    const bob = this.tweens.add({ targets: [body, accent], y: -2, duration: 380, yoyo: true, repeat: -1, ease: "Sine.easeInOut" });
    return { root, body, accent, shield, label, alive: true, bob };
  }

  private syncPlayers(board: BoardFrame, animate: boolean, d: number) {
    for (const p of board.players) {
      let s = this.players.get(p.id);
      if (!s) {
        s = this.makePlayer(p);
        this.players.set(p.id, s);
        if (!p.alive) {
          s.alive = false;
          s.root.setAlpha(0.18);
          s.body.setTint(0x555555);
          s.bob?.stop();
        }
      }
      const tx = this.cx(p.position[0]);
      const ty = this.cy(p.position[1]);
      s.root.setDepth(5 + p.position[1] * 0.01);
      if (animate && (s.root.x !== tx || s.root.y !== ty)) {
        if (tx !== s.root.x) s.body.setFlipX(tx < s.root.x);
        this.tweens.add({ targets: s.root, x: tx, y: ty, duration: d * 0.55, ease: "Quad.easeInOut" });
      } else {
        s.root.setPosition(tx, ty);
      }
      s.shield.setVisible(p.alive && p.shield > 0);
      if (s.alive && !p.alive) {
        s.alive = false;
        s.bob?.stop();
        if (animate) this.deathFx(s, d);
        else {
          s.root.setAlpha(0.18);
          s.body.setTint(0x555555);
        }
      } else if (!s.alive && p.alive) {
        // Seeking backwards: revive.
        s.alive = true;
        s.root.setAlpha(1).setScale(1).setAngle(0);
        s.body.clearTint();
        s.bob?.restart();
      }
    }
  }

  private deathFx(s: PlayerSprite, d: number) {
    const root = s.root;
    s.body.setTintFill(0xffffff);
    s.accent.setTintFill(0xffffff);
    const ghost = this.add.text(root.x, root.y - 10, "✖", { fontSize: "22px", color: "#ff6b6b", stroke: "#000", strokeThickness: 4 }).setOrigin(0.5).setDepth(10);
    ghost.setData("fx", true);
    this.tweens.add({ targets: ghost, y: ghost.y - 34, alpha: 0, duration: 900, onComplete: () => ghost.destroy() });
    this.tweens.add({
      targets: root, angle: 200, scale: 0.6, duration: Math.max(260, d * 0.6), ease: "Quad.easeIn",
      onComplete: () => {
        s.body.clearTint().setTint(0x555555);
        s.accent.clearTint().setTint(0x444444);
        root.setAngle(0).setScale(0.9).setAlpha(0.18);
      },
    });
  }

  private drawZone(board: BoardFrame) {
    const g = this.zoneGfx;
    g.clear();
    const z = board.zone;
    if (!z.enabled || z.next_shrink_round === null) return;
    const left = z.next_shrink_round - board.round;
    if (left > 4 || left < 0) return;
    const [ax, ay] = z.safe_min;
    const [bx, by] = z.safe_max;
    g.fillStyle(0xff2d55, left <= 1 ? 0.32 : 0.16);
    for (let y = ay; y <= by; y++)
      for (let x = ax; x <= bx; x++)
        if (x === ax || x === bx || y === ay || y === by) g.fillRect(x * TILE + 2, y * TILE + 2, TILE - 4, TILE - 4);
  }

  private floatText(x: number, y: number, text: string, color: string) {
    const t = this.add.text(x, y, text, { fontFamily: "sans-serif", fontSize: "14px", fontStyle: "bold", color, stroke: "#000", strokeThickness: 4 }).setOrigin(0.5).setDepth(11);
    t.setData("fx", true);
    this.tweens.add({ targets: t, y: y - 30, alpha: 0, duration: 1000, ease: "Quad.easeOut", onComplete: () => t.destroy() });
  }

  private playEvents(events: GameEvent[], board: BoardFrame, d: number) {
    const flames = new Set(board.flames.map((f) => key(f[0], f[1])));
    if (flames.size) {
      const life = Math.max(260, d * 0.9);
      for (const f of board.flames) {
        const [x, y] = f;
        const h = flames.has(key(x - 1, y)) || flames.has(key(x + 1, y));
        const v = flames.has(key(x, y - 1)) || flames.has(key(x, y + 1));
        const tex = h && v ? "flame" : h || v ? "flame_h" : "flame";
        const img = this.add.image(this.cx(x), this.cy(y), tex).setDepth(7).setBlendMode(Phaser.BlendModes.ADD);
        img.setData("fx", true);
        if (!h && v) img.setAngle(90);
        img.setScale(0.5);
        this.tweens.add({ targets: img, scale: 1.05, duration: life * 0.25, ease: "Quad.easeOut" });
        this.tweens.add({ targets: img, alpha: 0, delay: life * 0.45, duration: life * 0.55, onComplete: () => img.destroy() });
      }
    }
    let shake = 0;
    for (const e of events) {
      switch (e.type) {
        case "bomb_exploded": {
          const [x, y] = e.data.position;
          this.sparks.explode(26, this.cx(x), this.cy(y));
          this.smoke.explode(6, this.cx(x), this.cy(y));
          shake = Math.min(0.012, shake + 0.004);
          break;
        }
        case "item_collected": {
          const p = board.players.find((pl) => pl.id === e.player_id);
          if (p) this.floatText(this.cx(p.position[0]), this.cy(p.position[1]) - 20, ITEM_POP[e.data.item] ?? "+", "#ffd166");
          break;
        }
        case "player_damaged": {
          const [x, y] = e.data.position;
          this.floatText(this.cx(x), this.cy(y) - 20, "护盾破碎!", "#7dd3fc");
          break;
        }
        case "near_miss": {
          const [x, y] = e.data.position;
          const hostile = (e.data.owners ?? []).some((o: string) => o !== e.player_id);
          if (hostile) this.floatText(this.cx(x), this.cy(y) - 24, "极限闪避!", "#a7f3d0");
          break;
        }
        case "zone_shrunk":
          this.cameras.main.flash(250, 120, 20, 40);
          break;
        case "player_killed":
          shake = Math.min(0.016, shake + 0.006);
          break;
      }
    }
    if (shake > 0) this.cameras.main.shake(180, shake);
  }
}
