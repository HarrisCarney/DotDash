/** The setup half of docs/api.md. */
export type AppItem = { name: string; target: string };
export type SoundApp = { exe: string; name: string };
export type FpsState = "ok" | "nogame" | "permission" | "signout" | "error";

export type Setup = {
  version: string;
  pair: { named: string | null; address: string };
  connected: boolean;
  /** Windows treats this network as a public place, so its firewall keeps devices out. */
  publicNetwork: boolean;
  apps: AppItem[];
  fps: FpsState;
  fpsSource: "windows" | "rivatuner" | null;
  game: string | null;
  cpuTemp: "afterburner" | "dotdash" | null;
  /** Dotdash's own reading, which needs a driver. `failed`: turned on, but no reading. */
  cpuTempDriver: "unsupported" | "off" | "on" | "failed";
  gpu: string | null;
  mic: boolean;
  chat: SoundApp & { running: boolean };
  startup: boolean;
  updates: {
    automatic: boolean;
    state: "unavailable" | "current" | "checking" | "downloading" | "ready" | "failed";
    available: string | null;
    checked: number | null;
  };
};

export type Found = { apps: AppItem[]; sound: SoundApp[] };

export const MAX_APPS = 24;

/** This page was opened without the key, or with an old one. */
export class KeyError extends Error {}

// The key arrives in the address after "#". Remembering it lets a bookmark of this page work too.
const readKey = () => {
  const given = location.hash.slice(1);
  try {
    if (given) localStorage.setItem("k", given);
    return given || (localStorage.getItem("k") ?? "");
  } catch {
    return given;
  }
};

const request = async <T>(path: string, body: unknown, seconds: number | null): Promise<T> => {
  const response = await fetch(path, {
    method: body === undefined ? "GET" : "POST",
    headers: { "X-Key": readKey() },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: seconds === null ? undefined : AbortSignal.timeout(seconds * 1000),
  });
  if (response.status === 401) throw new KeyError();
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.json();
};

export const readSetup = () => request<Setup>("/api/setup", undefined, 5);
/** Goes through the Start menu and the game folders, so it can take a while. */
export const readFound = () => request<Found>("/api/setup/found", undefined, 60);
/** `seconds: null` waits as long as it takes: Windows' own question stays open until it is answered. */
export const send = (what: string, body: unknown, seconds: number | null = 10) =>
  request<Setup | { error: string }>(`/api/setup/${what}`, body, seconds);
