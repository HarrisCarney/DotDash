import { Gauge } from "@/components/dithercn/gauge";
import type { DitherColor } from "@/lib/dither";

import { useSize } from "../use-size";
import { PixelIcon } from "./pixel-icon";
import type { IconName } from "./pixel-icon";

export type StatProps = {
  id: string;
  label: string;
  /** 0 to 100, or null when there is no reading. */
  value: number | null;
  unit: string;
  color: DitherColor;
  /** Too high: the arc turns hatched as well, so it does not depend on colour alone. */
  alarm?: boolean;
  icon: IconName;
  iconClass: string;
};

/** One reading on a gauge that fills its tile, with the number inside the arc. */
export const Stat = ({ id, label, value, unit, color, alarm = false, icon, iconClass }: StatProps) => {
  const [box, room] = useSize();
  const size = room ? Math.min(room.width, room.height * 2) : 0;
  return (
    <div className="tile stat" id={id}>
      <div className="tile-in">
        <div className="gauge-box" ref={box}>
          {size > 0 && (
            <Gauge
              size={size}
              value={value ?? 0}
              label={label}
              unit={unit}
              showRange={false}
              color={color}
              fill={alarm ? "hatched" : "gradient"}
              {...(value === null && { "aria-valuetext": "no reading" })}
              style={{ ["--gauge" as string]: `${size}px` }}
              center={
                <div className={value === null ? "value none" : "value"} aria-hidden="true">
                  {value ?? "–"}
                  <small>{unit}</small>
                </div>
              }
            />
          )}
        </div>
        <div className="label">
          <PixelIcon name={icon} className={iconClass} />
          {label}
        </div>
      </div>
    </div>
  );
};
