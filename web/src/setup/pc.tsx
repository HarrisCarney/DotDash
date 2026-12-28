import { useState } from "react";

import { Loader } from "@/components/dithercn/loader";

import type { Setup } from "./api";
import { CpuTemp } from "./cpu-temp";
import { Button, SwitchRow, Tile } from "./parts";
import type { AskWindows, Change } from "./use-setup";

const ago = (seconds: number) => {
  const of = (n: number, unit: string) => `${n} ${unit}${n === 1 ? "" : "s"} ago`;
  if (seconds < 90) return "just now";
  if (seconds < 3570) return of(Math.round(seconds / 60), "minute");
  if (seconds < 84600) return of(Math.round(seconds / 3600), "hour");
  return of(Math.round(seconds / 86400), "day");
};

const words = ({ state, available, checked }: Setup["updates"]) => {
  switch (state) {
    case "checking":
      return "Checking for a new version…";
    case "downloading":
      return available ? `Downloading version ${available}…` : "Downloading the new version…";
    case "ready":
      return `Version ${available ?? "the next one"} is ready, and installs when your game ends.`;
    case "failed":
      if (available) return `Version ${available} didn’t install, so Dotdash went on with this one. You can also download it from GitHub and run it.`;
      return "Couldn’t check for a new version. Dotdash tries again by itself, so there’s nothing you need to do.";
    default:
      if (available) return `Version ${available} is out.`;
      return checked === null ? "Not checked for a new version yet." : `Up to date. Checked ${ago(checked)}.`;
  }
};

type PcProps = { setup: Setup; change: Change; askWindows: AskWindows };

export const Pc = ({ setup: { version, startup, updates, cpuTemp, cpuTempDriver }, change, askWindows }: PcProps) => {
  const [wrong, setWrong] = useState("");
  const set = async (...what: Parameters<Change>) => {
    setWrong("");
    setWrong((await change(...what)) ?? "");
  };
  const busy = updates.state === "checking" || updates.state === "downloading";
  const known = updates.state !== "unavailable";
  return (
    <Tile id="pc" title="This PC">
      <SwitchRow
        label="Start with Windows"
        about="Dotdash is ready as soon as you sign in."
        on={startup}
        onChange={(on) => void set("startup", { on }, { startup: on })}
      />
      {known && (
        <SwitchRow
          label="Update automatically"
          about="New versions install by themselves, but never during a game."
          on={updates.automatic}
          onChange={(automatic) => void set("updates", { automatic }, { updates: { ...updates, automatic } })}
        />
      )}
      {cpuTempDriver !== "unsupported" && <CpuTemp cpuTemp={cpuTemp} cpuTempDriver={cpuTempDriver} askWindows={askWindows} />}
      <div className="row">
        <div>
          <b>Version {version}</b>
          {known && <span role="status">{words(updates)}</span>}
        </div>
        {known && updates.state !== "ready" && (
          <Button off={busy} onClick={() => void set("update-now", {}, { updates: { ...updates, state: "checking" } })}>
            {updates.available && !busy ? "Install now" : "Check now"}
            {busy && <Loader variant="dots" size="sm" cell={2} role="presentation" label="" />}
          </Button>
        )}
      </div>
      {wrong && (
        <p className="wrong" role="alert">
          {wrong}
        </p>
      )}
    </Tile>
  );
};
