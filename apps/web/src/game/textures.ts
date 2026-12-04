// Procedural pixel-art textures (original designs, generated at boot: no external assets).
import Phaser from "phaser";

export const TILE = 48;
const PX = 3; // 16x16 sprites drawn at 3x

type Pal = Record<string, number>;

function pix(scene: Phaser.Scene, key: string, rows: string[], pal: Pal, scale = PX) {
  if (scene.textures.exists(key)) return;
  const g = scene.make.graphics({ x: 0, y: 0 }, false);
  rows.forEach((row, y) => {
    [...row].forEach((ch, x) => {
      const c = pal[ch];
      if (c === undefined) return;
      g.fillStyle(c, 1);
      g.fillRect(x * scale, y * scale, scale, scale);
    });
  });
  g.generateTexture(key, rows[0].length * scale, rows.length * scale);
  g.destroy();
}

const FLOOR_A = [
  "aaaaaaaaaaaaaaab",
  "accccccccccccccb",
  "acaaaaaaaaaaaacb",
  "acaaaaaaaaaaaacb",
  "acaaaaaaaaaaaacb",
  "acaaaaadaaaaaacb",
  "acaaaaaaaaaaaacb",
  "acaaaaaaaaaaaacb",
  "acaaaaaaaaaaaacb",
  "acaaaaaaaaaadacb",
  "acaaaaaaaaaaaacb",
  "acaadaaaaaaaaacb",
  "acaaaaaaaaaaaacb",
  "acaaaaaaaaaaaacb",
  "accccccccccccccb",
  "bbbbbbbbbbbbbbbb",
];

const WALL = [
  "hhhhhhhhhhhhhhhs",
  "hlllllllllllllms",
  "hlmmmmmmmmmmmmms",
  "hlmrmmmmmmmmrmms",
  "hlmmmmmmmmmmmmms",
  "hlmmmmmmmmmmmmms",
  "hlmmmmkkkkmmmmms",
  "hlmmmmkddkmmmmms",
  "hlmmmmkddkmmmmms",
  "hlmmmmkkkkmmmmms",
  "hlmmmmmmmmmmmmms",
  "hlmmmmmmmmmmmmms",
  "hlmrmmmmmmmmrmms",
  "hlmmmmmmmmmmmmms",
  "hmmmmmmmmmmmmmms",
  "ssssssssssssssss",
];

const BRICK = [
  "................",
  ".oooooooooooooo.",
  ".oyyyyyyyyyyyyo.",
  ".oywwwwwwwwwwyo.",
  ".oyw.......wwyo.",
  ".oywwwwwwwwwwyo.",
  ".oyyyyyyyyyyyyo.",
  ".oottttttttttoo.",
  ".oyyyyyyyyyyyyo.",
  ".oywwwwwwwwwwyo.",
  ".oyw.......wwyo.",
  ".oywwwwwwwwwwyo.",
  ".oyyyyyyyyyyyyo.",
  ".oooooooooooooo.",
  "..dddddddddddd..",
  "................",
];

const BOMB = [
  "................",
  "...........ff...",
  "..........f..f..",
  ".........kk.....",
  "......kkkkkk....",
  ".....kkkkkkkk...",
  "....kkhhkkkkkk..",
  "....khhkkkkkkk..",
  "....khkkkkkkkk..",
  "....kkkkkrrkkk..",
  "....kkkkrrrrkk..",
  "....kkkkkrrkkk..",
  ".....kkkkkkkk...",
  "......kkkkkk....",
  ".......ssss.....",
  "................",
];

// Robot body (untinted) and accent layer (tinted with the player colour).
const BOT_BODY = [
  "................",
  "................",
  "................",
  "....bbbbbbbb....",
  "...b........b...",
  "...b.w....w.b...",
  "...b........b...",
  "...bbbbbbbbbb...",
  "....dbbbbbbd....",
  "...dd......dd...",
  "...d........d...",
  ".....bbbbbb.....",
  ".....bb..bb.....",
  ".....kk..kk.....",
  "....kkk..kkk....",
  "................",
];
const BOT_ACCENT = [
  ".......aa.......",
  ".......a........",
  "......aaaa......",
  "................",
  "....vvvvvvvv....",
  "....v.vvvv.v....",
  "....vvvvvvvv....",
  "................",
  "................",
  ".....aaaaaa.....",
  "....aaaaaaaa....",
  "................",
  "................",
  "................",
  "................",
  "................",
];

const ITEM_BASE = [
  "................",
  "....oooooooo....",
  "...oiiiiiiiio...",
  "..oiiiiiiiiiio..",
  ".oiiiiiiiiiiiio.",
  ".oiiiiiiiiiiiio.",
  ".oiiiiiiiiiiiio.",
  ".oiiiiiiiiiiiio.",
  ".oiiiiiiiiiiiio.",
  ".oiiiiiiiiiiiio.",
  ".oiiiiiiiiiiiio.",
  ".oiiiiiiiiiiiio.",
  "..oiiiiiiiiiio..",
  "...oiiiiiiiio...",
  "....oooooooo....",
  "................",
];
const ICON_BOMB_UP = [
  "................", "................", "................", ".........w......", "........w.......",
  "......kkkk..ww..", ".....kkkkkk.ww..", ".....khkkkk.....", ".....kkkkkk.....", "......kkkk......",
  "................", "................", "................", "................", "................", "................",
];
const ICON_FIRE = [
  "................", "................", "................", ".......r........", "......rr........",
  "......ryr.r.....", ".....ryyrrr.....", ".....ryyyyr.....", ".....rywwyr.....", "......ryyr......",
  ".......rr.......", "................", "................", "................", "................", "................",
];
const ICON_SPEED = [
  "................", "................", "................", "........yy......", ".......yy.......",
  "......yy........", ".....yyyyyy.....", "........yy......", ".......yy.......", "......yy........",
  ".....y..........", "................", "................", "................", "................", "................",
];
const ICON_SHIELD = [
  "................", "................", "................", ".....cccccc.....", ".....cwwwwc.....",
  ".....cwccwc.....", ".....cwccwc.....", ".....cwwwwc.....", "......cwwc......", ".......cc.......",
  "................", "................", "................", "................", "................", "................",
];
const ICON_RADAR = [
  "................", "................", "................", ".....gggggg.....", "....g......g....",
  "...g..gggg..g...", "......g..g......", "......g.wg......", "........w.......", "................",
  "................", "................", "................", "................", "................", "................",
];

export function makeTextures(scene: Phaser.Scene) {
  pix(scene, "floor", FLOOR_A, { a: 0x1a2236, b: 0x141b2b, c: 0x1e273d, d: 0x232d46 });
  pix(scene, "floor2", FLOOR_A, { a: 0x18202f, b: 0x131926, c: 0x1c2436, d: 0x212a41 });
  pix(scene, "wall", WALL, { h: 0x8b97b3, l: 0x6b7794, m: 0x4a5573, s: 0x262e44, r: 0x9aa6c2, k: 0x313a55, d: 0x3dd6f5 });
  pix(scene, "zonewall", WALL, { h: 0xb35a6b, l: 0x8f3f52, m: 0x6a2a3b, s: 0x2b1019, r: 0xd27a8b, k: 0x3a1420, d: 0xff4d6d });
  pix(scene, "brick", BRICK, { o: 0x5b3a1e, y: 0xb7792f, w: 0xd99a48, t: 0x7a4f24, d: 0x0f1320 });
  pix(scene, "bomb", BOMB, { k: 0x1b1f2e, h: 0x5a6688, r: 0xff3b3b, f: 0xffd166, s: 0x05070d });
  pix(scene, "bot_body", BOT_BODY, { b: 0xe6e9f2, w: 0xffffff, d: 0x9aa3b8, k: 0x3a4257 });
  pix(scene, "bot_accent", BOT_ACCENT, { a: 0xffffff, v: 0xd8d8d8 });
  pix(scene, "item_base", ITEM_BASE, { o: 0x0b1020, i: 0x2a3450 });
  pix(scene, "icon_bomb_up", ICON_BOMB_UP, { k: 0x10131d, h: 0x7f8bad, w: 0xffd166 });
  pix(scene, "icon_fire_up", ICON_FIRE, { r: 0xff5a36, y: 0xffc23d, w: 0xfff3c4 });
  pix(scene, "icon_speed_up", ICON_SPEED, { y: 0x7ef0ff });
  pix(scene, "icon_shield", ICON_SHIELD, { c: 0x38bdf8, w: 0xd6f3ff });
  pix(scene, "icon_radar", ICON_RADAR, { g: 0x4ade80, w: 0xeafff1 });

  // Flame pieces (soft, not pixel-quantised, for a bright plasma look).
  if (!scene.textures.exists("flame")) {
    const g = scene.make.graphics({ x: 0, y: 0 }, false);
    const c = TILE / 2;
    g.fillStyle(0xff4d1a, 0.9); g.fillCircle(c, c, 22);
    g.fillStyle(0xff9f1c, 1); g.fillCircle(c, c, 16);
    g.fillStyle(0xffe066, 1); g.fillCircle(c, c, 10);
    g.fillStyle(0xffffff, 1); g.fillCircle(c, c, 5);
    g.generateTexture("flame", TILE, TILE);
    g.clear();
    g.fillStyle(0xff4d1a, 0.9); g.fillRect(0, 4, TILE, TILE - 8);
    g.fillStyle(0xff9f1c, 1); g.fillRect(0, 10, TILE, TILE - 20);
    g.fillStyle(0xffe066, 1); g.fillRect(0, 16, TILE, TILE - 32);
    g.fillStyle(0xffffff, 1); g.fillRect(0, 21, TILE, 6);
    g.generateTexture("flame_h", TILE, TILE);
    g.destroy();
  }
  if (!scene.textures.exists("spark")) {
    const g = scene.make.graphics({ x: 0, y: 0 }, false);
    g.fillStyle(0xffffff, 1); g.fillRect(0, 0, 4, 4);
    g.generateTexture("spark", 4, 4);
    g.clear();
    g.fillStyle(0xffffff, 1); g.fillCircle(8, 8, 8);
    g.generateTexture("puff", 16, 16);
    g.clear();
    g.lineStyle(3, 0x7dd3fc, 0.9); g.strokeCircle(26, 26, 22);
    g.fillStyle(0x38bdf8, 0.12); g.fillCircle(26, 26, 22);
    g.generateTexture("shield_ring", 52, 52);
    g.clear();
    g.fillStyle(0x000000, 0.35); g.fillEllipse(16, 5, 30, 9);
    g.generateTexture("shadow", 32, 10);
    g.destroy();
  }
}
