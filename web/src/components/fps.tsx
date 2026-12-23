import { useMemo } from "react";

import { LineChart } from "@/components/dithercn/line-chart";

import { HISTORY } from "../use-panel";
import { useSize } from "../use-size";

/** The band covers the lowest and highest FPS within this many seconds either side. */
const AROUND = 1;

const SERIES = [{ label: "FPS", value: "fps", range: { low: "low", high: "high" }, color: "--ok" }] as const;
const FORMAT = { maximumFractionDigits: 0 } as const;

export type FpsProps = {
  value: number | null;
  /** One reading a second while a game runs, oldest first. */
  history: readonly number[];
  /** Why there is no reading. */
  note?: string;
};

/** The big FPS number and the last minute of it as a line. */
export const Fps = ({ value, history, note }: FpsProps) => {
  const [box, room] = useSize();
  const data = useMemo(() => {
    const start = history.length < HISTORY ? `${history.length} s ago` : "1 min ago";
    return history.map((fps, i) => {
        const near = history.slice(Math.max(0, i - AROUND), i + AROUND + 1);
        // Only the two ends are labelled. The rest would be noise.
        const when = i === history.length - 1 ? "now" : i === 0 ? start : "";
        return { fps, low: Math.min(...near), high: Math.max(...near), when };
      });
  }, [history]);
  const chart = data.length > 1;
  return (
    <div className={chart ? "tile charted" : "tile"} id="fps">
      <div className="tile-in">
        <div className="fps-now">
          <div className="label">FPS</div>
          <div className={value === null ? "value none" : "value"}>{value ?? "–"}</div>
          {note && !chart && <div className="note">{note}</div>}
        </div>
        {chart && (
          <div className="chart" ref={box}>
            {room && (
              <LineChart data={data} x="when" series={SERIES} height={room.height} zero format={FORMAT} interactive={false} />
            )}
          </div>
        )}
      </div>
    </div>
  );
};
