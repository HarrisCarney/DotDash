import { useCallback, useEffect, useRef, useState } from "react";

import { KeyError, readState, sendAction } from "./api";
import type { Action, PanelState } from "./api";

/** Seconds of FPS kept for the chart. */
export const HISTORY = 60;
/** A gap this long means the game has closed. Shorter ones, such as loading screens, are skipped. */
const GAME_OVER = 5;

/** Polls the PC once a second and sends button presses to it, in order. */
export const usePanel = () => {
  const [state, setState] = useState<PanelState | null>(null);
  const [history, setHistory] = useState<readonly number[]>([]);
  const [lost, setLost] = useState(false);
  const [message, setMessage] = useState("");
  const hide = useRef(0);
  const queue = useRef<Promise<void>>(Promise.resolve());

  const say = useCallback((text: string, stay = false) => {
    clearTimeout(hide.current);
    setMessage(text);
    if (text && !stay) hide.current = window.setTimeout(() => setMessage(""), 3000);
  }, []);

  useEffect(() => {
    let timer = 0;
    let fails = 0;
    let stopped = false;
    let gap = 0;
    const tick = async () => {
      try {
        const next = await readState();
        if (stopped) return;
        if (fails > 0) say("");
        fails = 0;
        setLost(false);
        setState(next);
        const { fps } = next;
        gap = fps === null ? gap + 1 : 0;
        if (fps !== null) setHistory((h) => [...h, fps].slice(-HISTORY));
        else if (gap >= GAME_OVER) setHistory((h) => (h.length ? [] : h));
      } catch (error) {
        if (stopped) return;
        fails++;
        if (error instanceof KeyError) {
          setLost(true);
          say("Scan the code on your PC’s setup page to connect", true);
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

  const act = useCallback(
    (action: Action, index?: number) => {
      queue.current = queue.current.then(async () => {
        try {
          const next = await sendAction(action, index);
          if ("error" in next) say(next.error);
          else setState(next);
        } catch {
          say("Your PC did not respond");
        }
      });
    },
    [say],
  );

  return { state, history, lost, message, say, act };
};
