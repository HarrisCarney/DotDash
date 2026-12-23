import { useMemo } from "react";

import { LineChart } from "@/components/dithercn/line-chart";

import type { PanelState } from "../api";
import { HISTORY } from "../use-panel";
import { useSize } from "../use-size";

/** The band covers the lowest and highest FPS within this many seconds either side. */
const AROUND = 1;

const SERIES = [{ label: "FPS", value: "fps", range: { low: "low", high: "high" }, color: "--ok" }] as const;
const FORMAT = { maximumFractionDigits: 0 } as const;

/** Below this many pixels the axis labels would run into each other, so the line stands alone. */
const ROOM_FOR_AXES = 96;

/** Why a running game has no FPS. */
const WHY = {
  ok: "",
  nogame: "No frames right now",
  permission: "Finish setup on your PC to see FPS",
  signout: "Sign out of Windows once to see FPS",
  error: "FPS is not available",
} as const satisfies Record<PanelState["fpsState"], string>;

const played = (seconds: number) => {
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  if (minutes < 1) return "Just started";
  return ["Played", hours && `${hours} h`, minutes % 60 && `${minutes % 60} min`].filter(Boolean).join(" ");
};

export type FpsProps = {
  value: number | null;
  state: PanelState["fpsState"];
  /** One reading a second while the game draws frames, oldest first. */
  history: readonly number[];
  /** Since the game started. */
  seconds: number;
};

/** The big FPS number, how long the game has been running, and the last minute of FPS as a line. */
export const Fps = ({ value, state, history, seconds }: FpsProps) => {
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
          <div className="played">{played(seconds)}</div>
          {value === null && !chart && WHY[state] && <div className="note">{WHY[state]}</div>}
        </div>
        {chart && (
          <div className="chart" ref={box}>
            {room && (
              <LineChart
                data={data}
                x="when"
                series={SERIES}
                height={room.height}
                axes={room.height >= ROOM_FOR_AXES}
                zero
                format={FORMAT}
                interactive={false}
              />
            )}
          </div>
        )}
      </div>
    </div>
  );
};
