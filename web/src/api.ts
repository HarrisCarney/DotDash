/** What the dashboard reads from `GET /api/state`. Any reading can be null. */
export type PanelState = {
  fps: number | null;
  cpu: number | null;
  cpuT: number | null;
  gpu: number | null;
  gpuT: number | null;
  micOff: boolean | null;
  mute: boolean | null;
  vol: number | null;
  apps: string[];
  riva: "ok" | "nogame" | "closed" | "denied";
};

export type Action = "mic" | "mute" | "volup" | "voldown" | "launch";

/** Thrown when the PC does not accept this device's key. */
export class KeyError extends Error {}

// The key arrives in the address after "#" and is remembered on this device.
let key = location.hash.slice(1);
try {
  if (key) localStorage.setItem("k", key);
  else key = localStorage.getItem("k") ?? "";
} catch {
  // Private browsing can refuse storage; the key in the address still works.
}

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

export const sendAction = async (
  a: Action,
  i = -1,
): Promise<PanelState | { error: string }> =>
  (await request("/api/do", { a, i })).json();

export const readIcon = async (i: number): Promise<Blob> =>
  (await request(`/api/icon?i=${i}`)).blob();
