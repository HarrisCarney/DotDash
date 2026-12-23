import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";

import { Loader } from "@/components/dithercn/loader";

import type { Setup } from "./api";
import { Button, Icon, SwitchRow } from "./parts";
import type { AskWindows } from "./use-setup";

const about = ({ cpuTemp, cpuTempDriver }: Pick<Setup, "cpuTemp" | "cpuTempDriver">) => {
  if (cpuTempDriver === "off")
    return cpuTemp === "afterburner" ? "Afterburner shows it already, so you don’t need this." : "Optional. Shows it without Afterburner, using a small driver.";
  if (cpuTemp === "afterburner") return "On. While Afterburner is running, its reading is used.";
  if (cpuTemp === "dotdash") return "On. Dotdash reads it through PawnIO.";
  return cpuTempDriver === "failed" ? "On, but not working." : "On. Waiting for the first reading.";
};

/** What someone should know before a driver is installed. */
const Before = ({ asking, onTurnOn, onClose, onGone }: { asking: boolean; onTurnOn: () => void; onClose: () => void; onGone: () => void }) => {
  const box = useRef<HTMLElement>(null);
  const gone = useRef(onGone);
  useLayoutEffect(() => {
    const here = box.current!;
    here.querySelector("h3")!.focus();
    // Hand the keyboard back, unless it has moved on in the meantime.
    return () => void (here.contains(document.activeElement) && gone.current());
  }, []);
  return (
    <section className="before" ref={box} aria-labelledby="before-title">
      <h3 id="before-title" tabIndex={-1}>
        Before you turn it on
      </h3>
      <ul className="reasons calm">
        <li>
          <b>It’s optional.</b>
          <span>You don’t need it while Afterburner is running.</span>
        </li>
        <li>
          <b>It installs a small driver called PawnIO,</b>
          <span>because only a driver can read this sensor.</span>
        </li>
        <li>
          <b>Anti-cheat:</b>
          <span>
            FACEIT has refused to start games while PawnIO was installed, more than once, until PawnIO updates fixed it. We found no confirmed bans, but no anti-cheat
            company has said it is safe either.
          </span>
        </li>
        <li>
          <b>Changed your mind?</b>
          <span>Turning it off here removes Dotdash’s part. PawnIO itself can be uninstalled in Windows, like an app.</span>
        </li>
      </ul>
      <div className="actions">
        <Button main off={asking} onClick={onTurnOn}>
          Turn on
        </Button>
        <Button off={asking} onClick={onClose}>
          Not now
        </Button>
      </div>
      {!asking && <p className="small">Windows will ask if Dotdash may make changes to your device. After you choose Yes, it can take a minute.</p>}
    </section>
  );
};

/** Dotdash's own CPU temperature. It installs a driver, so the switch only explains it, and a button turns it on. */
export const CpuTemp = ({ cpuTemp, cpuTempDriver, askWindows }: Pick<Setup, "cpuTemp" | "cpuTempDriver"> & { askWindows: AskWindows }) => {
  const [open, setOpen] = useState(false);
  /** What Windows is being asked for. */
  const [asking, setAsking] = useState<"on" | "off" | null>(null);
  const [wrong, setWrong] = useState("");
  const row = useRef<HTMLDivElement>(null);
  const on = cpuTempDriver === "on" || cpuTempDriver === "failed";

  // Whatever went wrong before, it works now.
  useEffect(() => {
    if (cpuTemp === "dotdash") setWrong("");
  }, [cpuTemp]);

  const ask = async (to: "on" | "off") => {
    setAsking(to);
    setWrong("");
    const problem = await askWindows("cputemp", { on: to === "on" });
    setWrong(problem ?? "");
    if (!problem) setOpen(false);
    setAsking(null);
  };

  let news: ReactNode = null;
  if (asking)
    news = (
      <p className="small waiting">
        <Loader variant="dots" size="sm" cell={2} role="presentation" label="" />
        <span>
          <b>Windows is asking you now. Choose Yes.</b> If you don’t see it, look for a shield on the taskbar.
          {asking === "on" && " After that, installing can take a minute."}
        </span>
      </p>
    );
  else if (wrong || (cpuTempDriver === "failed" && cpuTemp === null))
    news = (
      <p className="hint">
        <Icon name="alert" className="warn" />
        <span>{wrong || "Dotdash can’t get a reading. Restart your PC, and if that doesn’t help, turn this off and on again."}</span>
      </p>
    );

  return (
    <div className="cpu-temp" ref={row}>
      <SwitchRow
        label="CPU temperature"
        about={about({ cpuTemp, cpuTempDriver })}
        on={on}
        busy={asking !== null}
        expanded={on ? undefined : open}
        onChange={(to) => (to ? setOpen(!open) : void ask("off"))}
      />
      {open && (asking === "on" || !on) && (
        <Before
          asking={asking !== null}
          onTurnOn={() => void ask("on")}
          onClose={() => {
            setOpen(false);
            setWrong("");
          }}
          onGone={() => row.current?.querySelector<HTMLElement>("[role=switch]")?.focus()}
        />
      )}
      <div role="status">{news}</div>
    </div>
  );
};
