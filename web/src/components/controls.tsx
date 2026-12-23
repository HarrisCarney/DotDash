import { useEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";

import type { PanelState } from "../api";
import { loadPicture } from "../app-picture";
import type { AppPicture } from "../app-picture";
import { PixelIcon } from "./pixel-icon";

/** Taps once, or repeats while held. */
const HoldButton = ({ label, icon, onPress }: { label: string; icon: "minus" | "plus"; onPress: () => void }) => {
  const timer = useRef(0);
  const stop = () => {
    clearTimeout(timer.current);
    clearInterval(timer.current);
  };
  useEffect(() => stop, []);
  return (
    <button
      type="button"
      aria-label={label}
      onClick={onPress}
      onPointerDown={() => {
        stop();
        timer.current = window.setTimeout(() => {
          timer.current = window.setInterval(onPress, 160);
        }, 380);
      }}
      onPointerUp={stop}
      onPointerCancel={stop}
      onPointerLeave={stop}
    >
      <PixelIcon name={icon} />
    </button>
  );
};

type SoundProps = {
  state: PanelState | null;
  onMic: () => void;
  onMute: () => void;
  onUp: () => void;
  onDown: () => void;
};

export const Sound = ({ state, onMic, onMute, onUp, onDown }: SoundProps) => {
  const micOff = state?.micOff;
  return (
    <section id="ctl" aria-label="Sound">
      <button type="button" id="mic" className={micOff ? "key off" : "key"} onClick={onMic}>
        <PixelIcon name={micOff ? "micOff" : "mic"} />
        <span>{state && micOff == null ? "No mic" : micOff ? "Mic off" : "Mic on"}</span>
      </button>
      <div id="vol" className="key">
        <HoldButton label="Volume down" icon="minus" onPress={onDown} />
        <button type="button" id="lv" className={state?.mute ? "off" : undefined} onClick={onMute}>
          <b>{state?.vol ?? "–"}</b>
          <small>{state?.mute ? "Muted" : "Volume"}</small>
        </button>
        <HoldButton label="Volume up" icon="plus" onPress={onUp} />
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

export const Apps = ({ apps, onLaunch }: { apps: string[] | undefined; onLaunch: (i: number, name: string) => void }) => (
  <section id="apps" aria-label="Apps">
    {apps?.map((name, i) => (
      // The list is only identified by position on the server, so a changed list reloads its pictures.
      <AppButton key={`${i}/${apps.join("|")}`} name={name} index={i} onLaunch={() => onLaunch(i, name)} />
    ))}
    {apps?.length === 0 && <p>Pick your games and apps on the setup page on your PC.</p>}
  </section>
);
