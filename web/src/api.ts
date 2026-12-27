/** A program with its own volume, 0 to 100. */
export type AppVolume = { name: string; vol: number };

/** What the dashboard reads from `GET /api/state`; docs/api.md has the rest. Any reading can be null. */
export type PanelState = {
  fps: number | null;
  /** Why there is no FPS, if there is none. */
  fpsState: "ok" | "nogame" | "permission" | "signout" | "error";
  /** The running game, and how long it has been running. */
  game: { name: string; seconds: number } | null;
  cpu: number | null;
  cpuT: number | null;
  gpu: number | null;
  gpuT: number | null;
  micOff: boolean | null;
  mute: boolean | null;
  vol: number | null;
  mix: { game: AppVolume | null; chat: AppVolume | null };
  apps: string[];
};

export type Action = "mic" | "mute" | "vol" | "gamevol" | "chatvol" | "launch";

/** Thrown when the PC does not accept this device's key. */
export class KeyError extends Error {}

let key = "";
/** The key arrives in the address after "#" and is remembered on this device. */
const takeKey = () => {
  key = location.hash.slice(1) || key;
  try {
    if (key) localStorage.setItem("k", key);
    else key = localStorage.getItem("k") ?? "";
  } catch {
    // Private browsing can refuse storage; the key in the address still works.
  }
};
takeKey();
// Typing the whole address while this page is open changes only the part after "#", and the browser doesn't load it again.
addEventListener("hashchange", takeKey);

const request = async (path: string, body?: unknown): Promise<Response> => {
  const abort = new AbortController();
  const timeout = setTimeout(() => abort.abort(), 4000);
  try {
    const response = await fetch(path, {
      method: body ? "POST" : "GET",
      headers: { "X-Key": key },
      body: body ? JSON.stringify(body) : undefined,
      signal: abort.signal,
    });
    if (response.status === 401) throw new KeyError();
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    // Read the body before the timeout is cleared, so a stalled reply still gives up.
    return new Response(await response.blob(), { headers: response.headers });
  } finally {
    clearTimeout(timeout);
  }
};

export const readState = async (): Promise<PanelState> =>
  (await request("/api/state?panel=1")).json();

/** `i`: which app to launch. `v`: the volume to set. */
export const sendAction = async (
  a: Action,
  { i = -1, v }: { i?: number; v?: number } = {},
): Promise<PanelState | { error: string }> => (await request("/api/do", { a, i, v })).json();

export const readIcon = async (i: number): Promise<Blob> =>
  (await request(`/api/icon?i=${i}`)).blob();
