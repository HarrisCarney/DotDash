import { useEffect, useRef, useState } from "react";
import type { KeyboardEvent, PointerEvent } from "react";

import { getThresholdMap } from "@/lib/dither";

import { useSize } from "../use-size";

/*
 * dithercn's Dither Slider for a thumb. The fill is the same Bayer ramp, worked out cell by cell: solid at the thumb and
 * sparser away from it. The thumb is flat. Dragging starts from wherever the finger lands and never jumps; a tap moves the
 * thumb to it.
 */

const CELL = 3;
/** In cells, biggest first. The first one that leaves room above and below is used. */
const SIZES = [
  { track: 10, tall: 16, wide: 6 },
  { track: 8, tall: 12, wide: 6 },
  { track: 5, tall: 8, wide: 5 },
];
const RAMP = { solid: 2, length: 44, floor: 3 / 16 };
/** Pixels a finger may wander and still be a tap. */
const SLOP = 4;
/** Milliseconds to trust the finger over the PC after the last change. */
const SETTLE = 2500;

const clamp = (value: number) => Math.min(100, Math.max(0, Math.round(value)));

/** The inked cells left of the thumb, as one path in cell units. `end` is the first column that is not filled. */
const rampPath = (rows: number, end: number) => {
  const { size, thresholds } = getThresholdMap("bayer4");
  const level = (away: number) =>
    away < RAMP.solid ? 1 : Math.max(RAMP.floor, 1 - ((away - RAMP.solid + 0.5) / RAMP.length) * (1 - RAMP.floor));
  let path = "";
  for (let y = 0; y < rows; y++) {
    // One cell off each corner at the start of the track.
    const from = y === 0 || y === rows - 1 ? 1 : 0;
    let open = -1;
    for (let x = from; x <= end; x++) {
      const on = x < end && level(end - 1 - x) > thresholds[(y % size) * size + (x % size)];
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
  /** Beside the slider, unless something else already names it. */
  name?: string;
  /** 0 to 100, as the PC last reported it. Null when there is nothing to set. */
  value: number | null;
  /** What it sets is muted. */
  off?: boolean;
  /** Called as the finger moves, one at a time: the next one waits for this one. */
  onChange: (value: number) => Promise<void>;
  /** A finger landed on it, or left. */
  onHold: (on: boolean) => void;
};

export const Fader = ({ label, name, value, off, onChange, onHold }: FaderProps) => {
  const [box, room] = useSize();
  // What the finger set. It wins over the PC's value, which is up to a second old, until the PC agrees.
  const [held, setHeld] = useState<number | null>(null);
  const [dragging, setDragging] = useState(false);
  const wanted = useRef<number | null>(null);
  const sending = useRef(false);
  const grip = useRef<{ id: number; x: number; y: number; from: number; moved: boolean; strayed: boolean } | null>(null);

  const now = held ?? value ?? 0;
  const { track, tall, wide } = SIZES.find((size) => room && size.tall * CELL + 12 <= room.height) ?? SIZES[SIZES.length - 1];
  const cols = room ? Math.floor(room.width / CELL) : 0;
  const travel = (cols - wide) * CELL;
  const thumb = Math.round((cols - wide) * (now / 100));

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
    if (grip.current || event.button !== 0 || value === null) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    grip.current = { id: event.pointerId, x: event.clientX, y: event.clientY, from: now, moved: false, strayed: false };
    setDragging(true);
    onHold(true);
  };
  const move = (event: PointerEvent<HTMLDivElement>) => {
    const held = grip.current;
    if (held?.id !== event.pointerId || travel <= 0) return;
    if (!held.moved) {
      const by = event.clientX - held.x;
      // Up or down is not a tap, and not a drag either.
      if (Math.abs(event.clientY - held.y) > SLOP * 3) held.strayed = true;
      if (Math.abs(by) < SLOP) return;
      held.moved = true;
      held.x += Math.sign(by) * SLOP;
    }
    set(clamp(held.from + ((event.clientX - held.x) / travel) * 100));
  };
  const up = (event: PointerEvent<HTMLDivElement>) => {
    const held = grip.current;
    if (held?.id !== event.pointerId) return;
    if (!held.moved && !held.strayed && event.type === "pointerup" && travel > 0) {
      const box = event.currentTarget.querySelector("svg")!.getBoundingClientRect();
      set(clamp(((event.clientX - box.left - (wide * CELL) / 2) / travel) * 100));
    }
    grip.current = null;
    setDragging(false);
    onHold(false);
  };
  const press = (event: KeyboardEvent) => {
    const step = { ArrowUp: 2, ArrowRight: 2, ArrowDown: -2, ArrowLeft: -2, PageUp: 10, PageDown: -10, Home: -100, End: 100 }[event.key];
    if (!step || value === null) return;
    event.preventDefault();
    set(clamp(now + step));
  };

  return (
    <div
      className={`fader${name ? "" : " alone"}${off ? " off" : ""}${dragging ? " held" : ""}`}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-disabled={value === null || undefined}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={now}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onLostPointerCapture={up}
      onKeyDown={press}
    >
      {name && <span aria-hidden="true">{name}</span>}
      <div className="fader-track" ref={box}>
        {cols > wide && (
          <svg aria-hidden="true" width={cols * CELL} height={tall * CELL} viewBox={`0 0 ${cols} ${tall}`} shapeRendering="crispEdges">
            <g transform={`translate(0 ${Math.floor((tall - track) / 2)})`}>
              <path d={notched(0, 0, cols, track)} className="fader-rail" />
              {value !== null && <path d={rampPath(track, thumb - 1)} className="fader-ramp" />}
            </g>
            {value !== null && (
              <>
                <path d={notched(thumb - 1, 0, wide + 2, tall)} className="fader-gap" />
                <path d={notched(thumb, 0, wide, tall)} />
              </>
            )}
          </svg>
        )}
      </div>
      <b aria-hidden="true">{value === null ? "–" : now}</b>
    </div>
  );
};
