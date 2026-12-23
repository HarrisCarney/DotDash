import { useCallback, useEffect, useRef, useState } from "react";

import { KeyError, readFound, readSetup, send } from "./api";
import type { Found, Setup } from "./api";

const NO_ANSWER = "That didn’t save, because Dotdash isn’t answering. Try again in a moment.";

export type Problem = "lost" | "key" | null;
/** Sends a change and shows it straight away. Resolves to what went wrong, or null. */
export type Change = (what: string, body: unknown, shown?: Partial<Setup>) => Promise<string | null>;

/** For what needs Windows' administrator prompt. Resolves once it is answered and done, to what went wrong, or null. */
export type AskWindows = (what: "permission" | "cputemp", body?: unknown) => Promise<string | null>;

/** Reads the setup every two seconds, and sends changes one at a time. */
export const useSetup = () => {
  const [setup, setSetup] = useState<Setup | null>(null);
  const [problem, setProblem] = useState<Problem>(null);
  /** False while a change is on its way, when what is shown may be ahead of the server. */
  const [settled, setSettled] = useState(true);
  const server = useRef<Setup | null>(null);
  const waiting = useRef(0);
  const changes = useRef(0);
  const queue = useRef<Promise<unknown>>(Promise.resolve());

  const accept = useCallback((next: Setup) => {
    // An update has replaced the program, and with it this page.
    if (server.current && server.current.version !== next.version) location.reload();
    server.current = next;
    if (waiting.current === 0) setSetup(next);
  }, []);

  useEffect(() => {
    let timer = 0;
    let stopped = false;
    let fails = 0;
    const tick = async () => {
      const before = changes.current;
      try {
        const next = await readSetup();
        if (stopped) return;
        fails = 0;
        setProblem(null);
        // A reply from before a change would undo it on screen.
        if (before === changes.current) accept(next);
      } catch (error) {
        if (stopped) return;
        fails++;
        if (error instanceof KeyError) setProblem("key");
        else if (fails > 1 || !server.current) setProblem("lost");
      }
      timer = window.setTimeout(tick, 2000);
    };
    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [accept]);

  const change = useCallback<Change>(
    (what, body, shown = {}) => {
      waiting.current++;
      changes.current++;
      setSettled(false);
      setSetup((now) => now && { ...now, ...shown });
      const result = queue.current.then(async () => {
        let wrong: string | null = null;
        try {
          const next = await send(what, body);
          if ("error" in next) wrong = next.error;
          else server.current = next;
        } catch {
          wrong = NO_ANSWER;
        }
        waiting.current--;
        changes.current++;
        if (waiting.current === 0) {
          setSetup(server.current);
          setSettled(true);
        }
        return wrong;
      });
      queue.current = result;
      return result;
    },
    [],
  );

  /** Nothing else waits for this: the prompt can stay open for a long time. */
  const askWindows = useCallback<AskWindows>(async (what, body = {}) => {
    try {
      const next = await send(what, body, null);
      if ("error" in next) return next.error;
      changes.current++;
      accept(next);
      return null;
    } catch {
      return "Dotdash stopped answering before Windows did.";
    }
  }, [accept]);

  return { setup, problem, settled, change, askWindows };
};

/** The apps on this PC. Looked up once, and again when asked. */
export const useFound = () => {
  const [found, setFound] = useState<Found | null>(null);
  const [looking, setLooking] = useState(true);
  const look = useCallback(async () => {
    setLooking(true);
    try {
      setFound(await readFound());
    } catch {
      setFound((had) => had);
    }
    setLooking(false);
  }, []);
  useEffect(() => void look(), [look]);
  return { found, looking, look };
};

export type FoundApps = ReturnType<typeof useFound>;
