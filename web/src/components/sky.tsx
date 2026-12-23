import { useEffect, useRef } from "react";

import { getThresholdMap, useDitherColors } from "@/lib/dither";
import type { Rgba } from "@/lib/dither";

import { useSize } from "../use-size";

/** Screen pixels per dither cell. */
const CELL = 3;
const NAMES = ["--sun", "--glow", "--haze", "--night", "--moon"] as const;

const { size: TILE, thresholds } = getThresholdMap("bayer4");
const inked = (tone: number, x: number, y: number) => tone > thresholds[(y % TILE) * TILE + (x % TILE)];

/** The same scattering of stars every night. */
const star = (x: number, y: number) => {
  const s = Math.sin(x * 127.1 + y * 311.7) * 43_758.5453;
  return s - Math.floor(s) > 0.9965;
};

type Scene = { cols: number; rows: number; hours: number; colors: readonly Rgba[]; dark: boolean };

/** The colour of every cell, row by row, or null for bare ground. */
const paint = function* ({ cols, rows, hours, colors: [sun, glow, haze, night, moon], dark }: Scene): Generator<Rgba | null> {
  const day = hours >= 6 && hours < 18;
  // 0 at the left edge, 1 at the right. The sun crosses from 6 to 18, the moon from 18 to 6.
  const along = ((hours + 6) % 12) / 12;
  const height = Math.sin(Math.PI * along);
  const radius = Math.min(rows * 0.2, cols * 0.13, 26);
  const cx = radius + 4 + along * (cols - radius * 2 - 8);
  const cy = rows - radius * 0.2 - height * (rows - radius * 1.5);
  for (let y = 0; y < rows; y++) {
    const low = (y + 0.5) / rows;
    for (let x = 0; x < cols; x++) {
      const dx = x + 0.5 - cx;
      const dy = y + 0.5 - cy;
      const away = (Math.hypot(dx, dy) - radius) / radius;
      if (day) {
        // Strongest around the sun and along the horizon, most of all when the sun is low.
        const tone = 0.75 * Math.exp(-away / 1.4) + (0.15 + 0.5 * (1 - height)) * low ** 2;
        if (away < 0) yield inked(1.1 - 0.5 * (dy / radius), x, y) ? sun : glow;
        else yield inked(tone, x, y) ? (tone > 0.45 ? glow : haze) : null;
      } else {
        const bitten = Math.hypot(dx - radius * 0.5, dy + radius * 0.3) < radius * 0.85;
        const near = Math.exp(-Math.max(0, away) / 1.2);
        // Night is dark in both themes: a glow of faint dots on black, or a deep sky inked onto the light
        // one, solid around the moon so that it stands out.
        const tone = dark ? 0.3 * near + 0.3 * low ** 3 : 0.8 - 0.5 * low ** 2 + 0.7 * near;
        if (away < 0 && !bitten) yield moon;
        else if (away > 0.15 && star(x, y)) yield moon;
        else yield inked(tone, x, y) ? night : null;
      }
    }
  }
};

/** Sun or moon where the time of day puts it. One small picture, drawn again when `hours` changes. */
export const Sky = ({ hours }: { hours: number }) => {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [box, room] = useSize();
  const colors = useDitherColors(canvas, NAMES);
  const cols = room ? Math.ceil(room.width / CELL) : 0;
  const rows = room ? Math.floor(room.height / CELL) : 0;
  useEffect(() => {
    const context = canvas.current?.getContext("2d");
    if (!context || !colors || cols < 1 || rows < 1) return;
    context.canvas.width = cols;
    context.canvas.height = rows;
    const image = context.createImageData(cols, rows);
    const dark = document.documentElement.classList.contains("dark");
    let at = 0;
    for (const color of paint({ cols, rows, hours, colors, dark })) {
      if (color) image.data.set(color.map((part) => part * 255), at);
      at += 4;
    }
    context.putImageData(image, 0, 0);
  }, [hours, cols, rows, colors]);
  return (
    <div className="sky" ref={box}>
      <canvas ref={canvas} aria-hidden="true" style={{ width: cols * CELL, height: rows * CELL }} />
    </div>
  );
};
