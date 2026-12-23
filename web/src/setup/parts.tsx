import { Switch as RadixSwitch } from "radix-ui";
import { useId } from "react";
import type { ComponentProps, ReactNode } from "react";

import { fillStyle } from "@/lib/dither";
import { cn } from "@/lib/utils";

/** Small pixel icons, drawn as on the dashboard: "#" is a filled pixel. */
const ICONS = {
  check: [".........", ".......##", "......##.", "##...##..", ".##.##...", "..###....", "...#.....", "........."],
  alert: ["..###..", "..###..", "..###..", "..###..", "...#...", ".......", "..###..", "..###.."],
  none: ["........", "........", "........", ".######.", ".######.", "........", "........", "........"],
  up: ["...#...", "..###..", ".#####.", "#######"],
  down: ["#######", ".#####.", "..###..", "...#..."],
  close: ["##...##", "###.###", ".#####.", "..###..", ".#####.", "###.###", "##...##"],
  plus: ["...#...", "...#...", "...#...", "#######", "...#...", "...#...", "...#..."],
  grip: ["##.##", "##.##", ".....", "##.##", "##.##", ".....", "##.##", "##.##"],
} as const satisfies Record<string, readonly string[]>;

export const Icon = ({ name, className }: { name: keyof typeof ICONS; className?: string }) => {
  const rows = ICONS[name];
  const path = rows
    .flatMap((row, y) => [...row.matchAll(/#+/g)].map((run) => `M${run.index} ${y}h${run[0].length}v1h-${run[0].length}z`))
    .join("");
  return (
    <svg
      viewBox={`0 0 ${rows[0].length} ${rows.length}`}
      width={rows[0].length * 2}
      height={rows.length * 2}
      className={cn("icon", className)}
      shapeRendering="crispEdges"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d={path} />
    </svg>
  );
};

/** One section of the page. */
export const Tile = ({
  title,
  about,
  side,
  className,
  children,
  ...props
}: Omit<ComponentProps<"section">, "title"> & { title: string; about?: ReactNode; side?: ReactNode }) => {
  const id = useId();
  return (
    <section className={cn("tile", className)} aria-labelledby={id} {...props}>
      <div className="tile-head">
        <h2 id={id} tabIndex={-1}>
          {title}
        </h2>
        {side}
      </div>
      {about && <p className="about">{about}</p>}
      {children}
    </section>
  );
};

type ButtonProps = ComponentProps<"button"> & {
  /** The one thing to do in its section. */
  main?: boolean;
  /** Greyed out, but still reachable, so the keyboard does not lose its place. */
  off?: boolean;
};

export const Button = ({ main = false, off = false, className, onClick, ...props }: ButtonProps) => (
  <button
    type="button"
    className={cn("button", main && "main", className)}
    aria-disabled={off || undefined}
    onClick={(event) => {
      if (off) event.preventDefault();
      else onClick?.(event);
    }}
    {...props}
  />
);

/** A flat switch. The track fills with dither towards the thumb when it is on. */
export const SwitchRow = ({
  label,
  about,
  on,
  busy = false,
  expanded,
  onChange,
}: {
  label: string;
  about: string;
  on: boolean;
  /** It cannot be changed just now, but the keyboard keeps its place. */
  busy?: boolean;
  /** For a switch that first opens an explanation: whether that is open. */
  expanded?: boolean;
  onChange: (on: boolean) => void;
}) => {
  const id = useId();
  return (
    <div className="row">
      <label htmlFor={id}>
        <b>{label}</b>
        <span>{about}</span>
      </label>
      <RadixSwitch.Root id={id} className="switch" checked={on} aria-disabled={busy || undefined} aria-expanded={expanded} onCheckedChange={(to) => busy || onChange(to)}>
        <span className="switch-fill" aria-hidden="true">
          <span style={fillStyle("gradient", { color: "--ok", cell: 2, edge: "right", from: 1, length: 24, to: 6 / 16 })} />
        </span>
        <RadixSwitch.Thumb className="switch-thumb" />
      </RadixSwitch.Root>
    </div>
  );
};
