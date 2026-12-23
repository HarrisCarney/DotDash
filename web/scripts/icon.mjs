// Draws the Dotdash icon: a dithered gauge that ends in red, above a dot and a dash.
// `node scripts/icon.mjs` writes server/assets/home-icon.png (home screen) and icon.ico (by the clock, browser tabs).
import { writeFileSync } from "node:fs";
import { crc32, deflateSync } from "node:zlib";

// The dashboard's dark theme.
const TILE = [16, 16, 18, 255];
const AMBER = [247, 201, 75, 255];
const RED = [255, 74, 61, 255];
const WHITE = [255, 255, 255, 255];
const CLEAR = [0, 0, 0, 0];

// The same 4 by 4 Bayer matrix the gauges use.
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const LIMIT = 0.83; // where red starts, as a share of the arc
const FAINTEST = 0.34; // tone at the left end

/** The icon on a `grid` by `grid` grid. Every size is drawn for itself, so its pixels stay whole. */
const draw = (grid, { cut }) => {
  const cells = Array.from({ length: grid * grid }, () => TILE);
  const set = (x, y, color) => (cells[y * grid + x] = color);
  const rect = (x, y, w, h, color) => {
    for (let j = y; j < y + h; j++) for (let i = x; i < x + w; i++) set(i, j, color);
  };

  const margin = Math.round(grid * (cut ? 0.07 : 0.11));
  const outer = grid / 2 - margin;
  const inner = outer * 0.56;
  const bar = Math.round(grid * 0.15);
  const gap = Math.max(1, Math.round(grid * 0.06));
  const base = Math.floor((grid - outer - gap - bar) / 2) + Math.ceil(outer);

  for (let y = 0; y < base; y++) {
    for (let x = 0; x < grid; x++) {
      const dx = x + 0.5 - grid / 2;
      const dy = base - y - 0.5;
      const far = Math.hypot(dx, dy);
      if (far < inner || far > outer) continue;
      const along = 0.5 + Math.atan2(dx, dy) / Math.PI;
      const tone = FAINTEST + (1.12 - FAINTEST) * (along / LIMIT) ** 1.1;
      if (along > LIMIT) set(x, y, RED);
      else if (tone > (BAYER[(y % 4) * 4 + (x % 4)] + 0.5) / 16) set(x, y, AMBER);
    }
  }
  const space = Math.max(2, Math.round(grid * 0.08));
  rect(margin, base + gap, bar, bar, WHITE);
  rect(margin + bar + space, base + gap, grid - margin * 2 - bar - space, bar, WHITE);

  // Stepped corners, like the tiles. iPads round the corners themselves, so they get a full square.
  if (cut) {
    const steps = grid < 24 ? [1] : grid < 40 ? [3, 1, 1] : [5, 3, 2, 1, 1];
    steps.forEach((width, y) => {
      for (const row of [y, grid - 1 - y]) {
        rect(0, row, width, 1, CLEAR);
        rect(grid - width, row, width, 1, CLEAR);
      }
    });
  }
  return { size: grid, cells };
};

const enlarge = ({ size, cells }, by) => ({
  size: size * by,
  cells: Array.from({ length: (size * by) ** 2 }, (_, i) => {
    const x = i % (size * by);
    const y = (i - x) / (size * by);
    return cells[Math.floor(y / by) * size + Math.floor(x / by)];
  }),
});

const png = ({ size, cells }) => {
  const rows = Buffer.alloc(size * (size * 4 + 1));
  cells.forEach((color, i) => rows.set(color, Math.floor(i / size) * (size * 4 + 1) + 1 + (i % size) * 4));
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    out.set(body, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.from([0, 0, 0, 0, 0, 0, 0, 0, 8, 6, 0, 0, 0]);
  head.writeUInt32BE(size, 0);
  head.writeUInt32BE(size, 4);
  const start = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([start, chunk("IHDR", head), chunk("IDAT", deflateSync(rows, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
};

/** The bitmap format older icon readers expect: bottom row first, then a mask. */
const bitmap = ({ size, cells }) => {
  const maskRow = Math.ceil(size / 32) * 4;
  const out = Buffer.alloc(40 + size * size * 4 + maskRow * size);
  out.writeUInt32LE(40, 0);
  out.writeInt32LE(size, 4);
  out.writeInt32LE(size * 2, 8);
  out.writeUInt16LE(1, 12);
  out.writeUInt16LE(32, 14);
  cells.forEach(([r, g, b, a], i) => {
    const x = i % size;
    const row = size - 1 - Math.floor(i / size);
    out.set([b, g, r, a], 40 + (row * size + x) * 4);
    if (!a) out[40 + size * size * 4 + row * maskRow + (x >> 3)] |= 0x80 >> (x & 7);
  });
  return out;
};

const ico = (images) => {
  const files = images.map((image) => (image.size < 256 ? bitmap(image) : png(image)));
  const head = Buffer.alloc(6 + images.length * 16);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(images.length, 4);
  let at = head.length;
  images.forEach(({ size }, i) => {
    const entry = 6 + i * 16;
    head[entry] = head[entry + 1] = size % 256;
    head.writeUInt16LE(1, entry + 4);
    head.writeUInt16LE(32, entry + 6);
    head.writeUInt32LE(files[i].length, entry + 8);
    head.writeUInt32LE(at, entry + 12);
    at += files[i].length;
  });
  return Buffer.concat([head, ...files]);
};

const app = (name) => new URL(`../../server/assets/${name}`, import.meta.url);
writeFileSync(app("home-icon.png"), png(enlarge(draw(36, { cut: false }), 5)));
writeFileSync(app("icon.ico"), ico([...[16, 20, 24, 32, 40, 48].map((size) => draw(size, { cut: true })), enlarge(draw(32, { cut: true }), 8)]));
console.log("server/assets: home-icon.png and icon.ico written");
