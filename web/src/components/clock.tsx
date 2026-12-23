import { useEffect, useState } from "react";

import { Sky } from "./sky";

/** The time, updated as each minute starts. */
const useNow = () => {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    let timer = 0;
    const tick = () => {
      clearTimeout(timer);
      setNow(new Date());
      timer = window.setTimeout(tick, 60_000 - (Date.now() % 60_000) + 50);
    };
    tick();
    // Timers stop while the screen is off.
    document.addEventListener("visibilitychange", tick);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, []);
  return now;
};

// 12 or 24 hours, and the order of the date, are the device's own.
const TIME = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const DATE = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" });

/** What the big tile shows while no game is running. */
export const Clock = () => {
  const now = useNow();
  const parts = TIME.formatToParts(now);
  const find = (type: Intl.DateTimeFormatPartTypes) => parts.find((part) => part.type === type)?.value;
  const half = find("dayPeriod");
  return (
    <div className={half ? "tile halves" : "tile"} id="clock">
      <Sky hours={now.getHours() + now.getMinutes() / 60} />
      <div className="clock-now">
        <time dateTime={now.toISOString()}>
          {find("hour")}
          <i>:</i>
          {find("minute")}
          {half && <small>{half}</small>}
        </time>
        <div className="date">{DATE.format(now)}</div>
      </div>
    </div>
  );
};
