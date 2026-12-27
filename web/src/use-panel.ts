import { useCallback, useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { KeyError, readState, sendAction } from "./api";
import type { Action, PanelState } from "./api";
import { steady } from "./steady";

/** Seconds of FPS kept for the chart. */
export const HISTORY = 60;

/** A volume slider, by the action it sends. */
export type Slider = "vol" | "gamevol" | "chatvol";

/** What is on screen. Readings come and go; this only changes when they mean it. */
export type Layout = {
  /** A game is running: FPS instead of the clock. */
  playing: boolean;
  /** The PC's volume. While playing, the game's and the voice chat's; the PC's stands in for one that has no sound. */
  sliders: readonly Slider[];
  /** Something on the PC reports the processor's temperature. */
  cpuTemp: boolean;
};

export type View = { state: PanelState; layout: Layout; history: readonly number[] };

const slidersFor = (playing: boolean, game: boolean, chat: boolean): Slider[] =>
  playing && (game || chat) ? [game ? "gamevol" : "vol", chat ? "chatvol" : "vol"] : ["vol"];

/** Fades from one layout to the next, where the browser can. */
const fade = (change: () => void) => {
  if (!document.startViewTransition || document.hidden || matchMedia("(prefers-reduced-motion: reduce)").matches) change();
  else document.startViewTransition(() => flushSync(change));
};

/** `next`, with what the layout still shows filled in from before if this one reading missed it. */
const fill = (next: PanelState, before: PanelState | undefined, layout: Layout): PanelState => ({
  ...next,
  game: next.game ?? (layout.playing ? (before?.game ?? null) : null),
  mix: {
    game: next.mix.game ?? (layout.sliders.includes("gamevol") ? (before?.mix.game ?? null) : null),
    chat: next.mix.chat ?? (layout.sliders.includes("chatvol") ? (before?.mix.chat ?? null) : null),
  },
});

/** Polls the PC once a second and sends button presses to it, in order. */
export const usePanel = () => {
  const [view, setView] = useState<View | null>(null);
  const [lost, setLost] = useState(false);
  const [message, setMessage] = useState("");
  const hide = useRef(0);
  const queue = useRef<Promise<void>>(Promise.resolve());
  const fingers = useRef(0);

  const say = useCallback((text: string, stay = false) => {
    clearTimeout(hide.current);
    setMessage(text);
    if (text && !stay) hide.current = window.setTimeout(() => setMessage(""), 3000);
  }, []);

  useEffect(() => {
    let timer = 0;
    let fails = 0;
    let stopped = false;
    let shown: Layout | null = null;
    const playing = steady(2, 2);
    const gameVolume = steady(2, 3);
    const chatVolume = steady(2, 3);
    const cpuTemp = steady(2, 6);

    const show = (next: PanelState) => {
      const isPlaying = playing(next.game !== null);
      const wanted: Layout = {
        playing: isPlaying,
        sliders: slidersFor(isPlaying, gameVolume(next.mix.game !== null), chatVolume(next.mix.chat !== null)),
        cpuTemp: cpuTemp(next.cpuT !== null),
      };
      // Nothing moves under a finger on a slider. The change comes with the first reading after it lets go.
      const layout = shown && fingers.current > 0 ? shown : wanted;
      const change = () =>
        setView((before) => {
          const state = fill(next, before?.state, layout);
          // The chart belongs to one run of one game. Loading screens have no frames and are skipped.
          const same = state.game !== null && state.game.name === before?.state.game?.name;
          const past = same ? before.history : [];
          return { state, layout, history: next.fps === null || !state.game ? past : [...past, next.fps].slice(-HISTORY) };
        });
      if (shown && JSON.stringify(shown) !== JSON.stringify(layout)) fade(change);
      else change();
      shown = layout;
    };

    const tick = async () => {
      try {
        const next = await readState();
        if (stopped) return;
        if (fails > 0) say("");
        fails = 0;
        setLost(false);
        show(next);
      } catch (error) {
        if (stopped) return;
        fails++;
        if (error instanceof KeyError) {
          setLost(true);
          say("Type the whole address from your PC’s setup page, or scan the code there", true);
        } else if (fails > 1) {
          setLost(true);
          say("Lost your PC. Is Dotdash running?", true);
        }
      }
      timer = window.setTimeout(tick, 1000);
    };
    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [say]);

  /** Sends a button press after the ones before it. Resolves when the PC has answered. */
  const act = useCallback(
    (action: Action, detail?: { i?: number; v?: number }) => {
      queue.current = queue.current.then(async () => {
        try {
          const next = await sendAction(action, detail);
          if ("error" in next) say(next.error);
          else setView((before) => before && { ...before, state: fill(next, before.state, before.layout) });
        } catch {
          say("Your PC did not respond");
        }
      });
      return queue.current;
    },
    [say],
  );

  /** Tells the layout that a finger landed on a slider, or left. */
  const hold = useCallback((on: boolean) => {
    fingers.current += on ? 1 : -1;
  }, []);

  return { view, lost, message, say, act, hold };
};
