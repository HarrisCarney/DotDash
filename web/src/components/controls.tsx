import { useEffect, useState } from "react";
import type { CSSProperties } from "react";

import type { Action, PanelState } from "../api";
import { loadPicture } from "../app-picture";
import type { AppPicture } from "../app-picture";
import type { Slider } from "../use-panel";
import { Fader } from "./fader";
import { PixelIcon } from "./pixel-icon";

type SoundProps = {
  state: PanelState;
  sliders: readonly Slider[];
  act: (action: Action, detail?: { v: number }) => Promise<void>;
  /** A finger landed on a slider, or left. */
  onHold: (on: boolean) => void;
};

/** The microphone, and the volume: of the PC, or of the game and the voice chat while playing. */
export const Sound = ({ state, sliders, act, onHold }: SoundProps) => {
  const { micOff, mute, vol, mix } = state;
  const each = {
    vol: { label: "PC volume", name: "PC", value: vol },
    gamevol: { label: `${mix.game?.name} volume`, name: "Game", value: mix.game?.vol ?? null },
    chatvol: { label: `${mix.chat?.name} volume`, name: mix.chat?.name ?? "Chat", value: mix.chat?.vol ?? null },
  };
  return (
    <section id="ctl" aria-label="Sound">
      <button type="button" id="mic" className={micOff ? "key off" : "key"} onClick={() => void act("mic")}>
        <PixelIcon name={micOff ? "micOff" : "mic"} />
        <span>{micOff === null ? "No mic" : micOff ? "Mic off" : "Mic on"}</span>
      </button>
      <div id="vol" className={mute ? "tile off" : "tile"}>
        <button type="button" id="mute" aria-label={mute ? "Unmute the PC" : "Mute the PC"} onClick={() => void act("mute")}>
          <PixelIcon name={mute ? "soundOff" : "sound"} />
          <span>{mute ? "Muted" : "Volume"}</span>
        </button>
        <div className="faders">
          {sliders.map((which) => (
            <Fader
              key={which}
              {...each[which]}
              // On its own it is what the button beside it already says.
              name={sliders.length > 1 ? each[which].name : undefined}
              off={which === "vol" && mute === true}
              onChange={(v) => act(which, { v })}
              onHold={onHold}
            />
          ))}
        </div>
      </div>
    </section>
  );
};

/** A key that is the app's picture. The name only shows when there is no picture. */
const AppButton = ({ name, index, onLaunch }: { name: string; index: number; onLaunch: () => void }) => {
  const [picture, setPicture] = useState<AppPicture | "loading" | "none">("loading");
  useEffect(() => {
    let url = "";
    let gone = false;
    loadPicture(index)
      .then((loaded) => {
        url = loaded.url;
        if (gone) URL.revokeObjectURL(url);
        else setPicture(loaded);
      })
      .catch(() => {
        if (!gone) setPicture("none");
      });
    return () => {
      gone = true;
      URL.revokeObjectURL(url);
    };
  }, [index]);
  const found = typeof picture === "object" ? picture : null;
  return (
    <button
      type="button"
      className="key"
      aria-label={name}
      onClick={onLaunch}
      style={found?.tint ? ({ "--tint": found.tint } as CSSProperties) : undefined}
    >
      {found && <img src={found.url} alt="" draggable={false} className={found.tiny ? "ico tiny" : found.tint ? "ico" : undefined} />}
      {picture === "none" && <span>{name}</span>}
    </button>
  );
};

export const Apps = ({ apps, onLaunch }: { apps: string[]; onLaunch: (i: number, name: string) => void }) => (
  <section id="apps" aria-label="Apps">
    {apps.map((name, i) => (
      // The list is only identified by position on the server, so a changed list reloads its pictures.
      <AppButton key={`${i}/${apps.join("|")}`} name={name} index={i} onLaunch={() => onLaunch(i, name)} />
    ))}
    {apps.length === 0 && <p>Pick your games and apps on the setup page on your PC.</p>}
  </section>
);
