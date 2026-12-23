import type { ReactNode } from "react";

import type { Setup } from "./api";
import { Icon, Tile } from "./parts";

const fpsWords = ({ fps, fpsSource, game }: Pick<Setup, "fps" | "fpsSource" | "game">) => {
  if (fps === "ok") return `${game ? `Counting frames in ${game}.` : "Counting frames."}${fpsSource === "rivatuner" ? " RivaTuner is helping." : ""}`;
  if (fps === "nogame") return game ? `Waiting for ${game} to draw its first frames.` : "Ready. It shows up when you start a game.";
  if (fps === "permission") return "Needs “Finish setup” first.";
  if (fps === "signout") return "Starts once you’ve signed out and back in.";
  return "Couldn’t count frames. Quit Dotdash from its icon by the clock and start it again.";
};

const tempWords = ({ cpuTemp, cpuTempDriver }: Pick<Setup, "cpuTemp" | "cpuTempDriver">) => {
  if (cpuTemp === "afterburner") return "Comes from Afterburner.";
  if (cpuTemp === "dotdash") return "Read by Dotdash.";
  if (cpuTempDriver === "failed") return "Turned on, but there’s no reading. See “This PC”.";
  if (cpuTempDriver === "on") return "Waiting for the first reading.";
  return `Windows doesn’t offer it, so it only appears while Afterburner is running${cpuTempDriver === "off" ? ", or if you turn it on under “This PC”" : ""}.`;
};

/** Good, needs something, or simply not there. The shape says it as well as the colour. */
const Item = ({ name, is, children }: { name: string; is: "good" | "warn" | "none"; children: ReactNode }) => (
  <li>
    <Icon name={is === "good" ? "check" : is === "warn" ? "alert" : "none"} className={is} />
    <span>
      <b>{name}</b> {children}
    </span>
  </li>
);

export const Working = ({ setup }: { setup: Setup }) => (
  <Tile id="working" title="What’s working">
    <ul className="works">
      <Item name="FPS" is={setup.fps === "ok" || setup.fps === "nogame" ? "good" : "warn"}>
        {fpsWords(setup)}
      </Item>
      <Item name="Graphics card" is={setup.gpu ? "good" : "none"}>
        {setup.gpu ?? "Not found, so its gauges stay empty."}
      </Item>
      <Item name="CPU temperature" is={setup.cpuTemp ? "good" : setup.cpuTempDriver === "failed" ? "warn" : "none"}>
        {tempWords(setup)}
      </Item>
      <Item name="Microphone" is={setup.mic ? "good" : "none"}>
        {setup.mic ? "Found." : "None found, so the mic key does nothing."}
      </Item>
    </ul>
  </Tile>
);
