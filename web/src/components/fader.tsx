import { useEffect, useRef, useState } from "react";
import type { KeyboardEvent, PointerEvent } from "react";

import { cssColor, getThresholdMap } from "@/lib/dither";
import type { DitherColor } from "@/lib/dither";

import { useSize } from "../use-size";

/*
 * dithercn's Dither Slider, standing up. The fill is the same Bayer ramp, worked out cell by cell: solid at the thumb
 * and sparser below it. The thumb is flat. Dragging starts from wherever the finger lands and never jumps; a tap moves
 * the thumb to it.
 */

const CELL = 3;
/** In cells. The narrow one is for phones. */
const SIZES = { wide: { track: 10, width: 16 }, narrow: { track: 8, width: 12 } };
const THUMB = 6;
const RAMP = { solid: 2, length: 44, floor: 3 / 16 };
/** Pixels a finger may wander and still be a tap. */
const SLOP = 4;
/** Milliseconds to trust the finger over the PC after the last change. */
const SETTLE = 2500;

const clamp = (value: number) => Math.min(100, Math.max(0, Math.round(value)));

/** The inked cells below the thumb, as one path in cell units. `top` is the first row under it. */
const rampPath = (track: number, rows: number, top: number) => {
  const { size, thresholds } = getThresholdMap("bayer4");
  let path = "";
  for (let y = Math.max(0, top); y < rows; y++) {
    const away = y - top;
    const level = away < RAMP.solid ? 1 : Math.max(RAMP.floor, 1 - ((away - RAMP.solid + 0.5) / RAMP.length) * (1 - RAMP.floor));
    // One cell off each corner at the foot of the track.
    const inset = y === rows - 1 ? 1 : 0;
    let open = -1;
    for (let x = inset; x <= track - inset; x++) {
      const on = x < track - inset && level > thresholds[(y % size) * size + (x % size)];
      if (on && open < 0) open = x;
      else if (!on && open >= 0) {
        path += `M${open} ${y}h${x - open}v1h${open - x}z`;
        open = -1;
      }
    }
  }
  return path;
};

/** A rectangle without its corner cells. */
const notched = (x: number, y: number, width: number, height: number) =>
  `M${x + 1} ${y}h${width - 2}v1h1v${height - 2}h-1v1h${2 - width}v-1h-1v${2 - height}h1z`;

export type FaderProps = {
  /** Said by screen readers. */
  label: string;
  /** 0 to 100, as the PC last reported it. */
  value: number;
  /** Under the slider. */
  name: string;
  color?: DitherColor;
  /** Called as the finger moves, one at a time: the next one waits for this one. */
  onChange: (value: number) => Promise<void>;
};

export const Fader = ({ label, value, name, color = "ink", onChange }: FaderProps) => {
  const [box, room] = useSize();
  // What the finger set. It wins over the PC's value, which is up to a second old, until the PC agrees.
  const [held, setHeld] = useState<number | null>(null);
  const [dragging, setDragging] = useState(false);
  const wanted = useRef<number | null>(null);
  const sending = useRef(false);
  const grip = useRef<{ id: number; y: number; from: number; moved: boolean } | null>(null);

  const now = held ?? value;
  const rows = room ? Math.floor(room.height / CELL) : 0;
  const { track, width } = SIZES[room && room.width < 60 ? "narrow" : "wide"];
  const travel = (rows - THUMB) * CELL;
  const thumb = Math.round((rows - THUMB) * (1 - now / 100));

  const send = async () => {
    if (sending.current) return;
    sending.current = true;
    // Only the newest value matters, so the ones in between are skipped while the PC is busy.
    while (wanted.current !== null) {
      const next = wanted.current;
      wanted.current = null;
      await Promise.all([onChange(next), new Promise((done) => setTimeout(done, 60))]);
    }
    sending.current = false;
  };
  const set = (next: number) => {
    if (next === now) return;
    setHeld(next);
    wanted.current = next;
    void send();
  };

  useEffect(() => {
    if (held === null || dragging) return;
    if (held === value) return setHeld(null);
    const timer = setTimeout(() => setHeld(null), SETTLE);
    return () => clearTimeout(timer);
  }, [held, value, dragging]);

  const down = (event: PointerEvent<HTMLDivElement>) => {
    if (grip.current || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    grip.current = { id: event.pointerId, y: event.clientY, from: now, moved: false };
    setDragging(true);
  };
  const move = (event: PointerEvent<HTMLDivElement>) => {
    const held = grip.current;
    if (held?.id !== event.pointerId || travel <= 0) return;
    if (!held.moved) {
      const by = event.clientY - held.y;
      if (Math.abs(by) < SLOP) return;
      held.moved = true;
      held.y += Math.sign(by) * SLOP;
    }
    set(clamp(held.from + ((held.y - event.clientY) / travel) * 100));
  };
  const up = (event: PointerEvent<HTMLDivElement>) => {
    const held = grip.current;
    if (held?.id !== event.pointerId) return;
    if (!held.moved && event.type === "pointerup" && travel > 0) {
      const box = event.currentTarget.querySelector("svg")!.getBoundingClientRect();
      set(clamp(100 - ((event.clientY - box.top - (THUMB * CELL) / 2) / travel) * 100));
    }
    grip.current = null;
    setDragging(false);
  };
  const press = (event: KeyboardEvent) => {
    const step = { ArrowUp: 2, ArrowRight: 2, ArrowDown: -2, ArrowLeft: -2, PageUp: 10, PageDown: -10, Home: -100, End: 100 }[event.key];
    if (!step) return;
    event.preventDefault();
    set(clamp(now + step));
  };

  const ink = cssColor(color);
  return (
    <div
      className={dragging ? "fader held" : "fader"}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-orientation="vertical"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={now}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onKeyDown={press}
    >
      <b aria-hidden="true">{now}</b>
      <div className="fader-track" ref={box}>
        {rows > THUMB && (
          <svg
            aria-hidden="true"
            width={width * CELL}
            height={rows * CELL}
            viewBox={`0 0 ${width} ${rows}`}
            shapeRendering="crispEdges"
          >
            <g transform={`translate(${(width - track) / 2} 0)`}>
              <path d={notched(0, 0, track, rows)} style={{ fill: `color-mix(in oklab, ${ink} 14%, transparent)` }} />
              <path d={rampPath(track, rows, thumb + THUMB + 1)} style={{ fill: ink }} />
            </g>
            <path d={notched(0, thumb - 1, width, THUMB + 2)} className="fader-gap" />
            <path d={notched(0, thumb, width, THUMB)} style={{ fill: ink }} />
          </svg>
        )}
      </div>
      <span aria-hidden="true">{name}</span>
    </div>
  );
};
