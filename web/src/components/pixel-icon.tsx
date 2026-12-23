/** Icons drawn on a small pixel grid: "#" is a filled pixel. */
const ICONS = {
  chip: [
    "...#.#.#...",
    ".#########.",
    ".#.......#.",
    "##.#####.##",
    ".#.#####.#.",
    "##.#####.##",
    ".#.#####.#.",
    "##.#####.##",
    ".#.......#.",
    ".#########.",
    "...#.#.#...",
  ],
  card: [
    "##............",
    ".#############",
    ".#...........#",
    ".#..##...##..#",
    ".#.#..#.#..#.#",
    ".#.#..#.#..#.#",
    ".#..##...##..#",
    ".#...........#",
    ".#############",
    ".#..####.###..",
  ],
  heat: [
    "...###...",
    "..#...#..",
    "..#.#.#..",
    "..#.#.#..",
    "..#.#.#..",
    "..#.#.#..",
    "..#.#.#..",
    ".#..#..#.",
    "#..###..#",
    "#.#####.#",
    "#..###..#",
    ".#.....#.",
    "..#####..",
  ],
  mic: [
    "...###...",
    "...###...",
    "...###...",
    "...###...",
    "#..###..#",
    "#..###..#",
    ".#.....#.",
    "..#####..",
    "....#....",
    "..#####..",
  ],
  micOff: [
    "#..###...",
    ".#.###...",
    "..#.##...",
    "...#.#...",
    "#..##.#.#",
    "#..###.##",
    ".#.....#.",
    "..#####.#",
    "....#....",
    "..#####..",
  ],
  minus: [".......", ".......", ".......", "#######", ".......", ".......", "......."],
  plus: ["...#...", "...#...", "...#...", "#######", "...#...", "...#...", "...#..."],
} as const satisfies Record<string, readonly string[]>;

export type IconName = keyof typeof ICONS;

const path = (rows: readonly string[]) =>
  rows
    .flatMap((row, y) =>
      [...row.matchAll(/#+/g)].map((run) => `M${run.index} ${y}h${run[0].length}v1h-${run[0].length}z`),
    )
    .join("");

export const PixelIcon = ({ name, className }: { name: IconName; className?: string }) => {
  const rows = ICONS[name];
  return (
    <svg
      viewBox={`0 0 ${rows[0].length} ${rows.length}`}
      style={{ aspectRatio: `${rows[0].length} / ${rows.length}` }}
      className={className}
      shapeRendering="crispEdges"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d={path(rows)} />
    </svg>
  );
};
