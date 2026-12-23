// The built pages with made-up readings, for looking at them without the server: `node scripts/mock.mjs [port] [mode]`.
// Modes: game, hot, menu (over 1000 FPS), nochat, loading (a game without FPS), noperm, signout, idle, noab (no CPU temperature), quiet (a game without sound), nosound (no speakers),
// long (long names, just started). Join them with a comma: idle,noab. Switch with /mode/<name>, or open a page with ?mode=<name> to have several at once.
// For the setup page: POST /test/set merges fields into its reply ({ "refuse": "words" } makes the permission question fail, { "status": 500 } everything), /test/sent lists what the page has sent.
import { existsSync, readFileSync } from "node:fs";
import http from "node:http";

const port = Number(process.argv[2] ?? 8899);
let mode = process.argv[3] ?? "game";
const assets = new URL("../../server/assets/", import.meta.url);
const files = {
  "/": ["panel.html", "text/html; charset=utf-8"],
  "/setup": ["setup.html", "text/html; charset=utf-8"],
  "/outfit.woff2": ["outfit.woff2", "font/woff2"],
  "/home-icon.png": ["home-icon.png", "image/png"],
  "/icon.ico": ["icon.ico", "image/x-icon"],
};
const started = Date.now();
let polls = 0;
const vol = { all: 46, game: 80, chat: 60 };
const sound = { micOff: false, mute: false };
const setup = {
  version: "0.1.0",
  pair: { named: "http://panel.local/#example-key-0123456789abcdef", address: "http://192.168.1.20:8765/#example-key-0123456789abcdef" },
  connected: false,
  publicNetwork: false,
  apps: ["Notepad", "Paint", "Browser"].map((name) => ({ name, target: `C:\\Apps\\${name}.lnk` })),
  cpuTempDriver: "off",
  gpu: "NVIDIA GeForce RTX 5070",
  mic: true,
  chat: { exe: "Discord.exe", name: "Discord", running: true },
  startup: false,
  updates: { automatic: true, state: "current", available: null, checked: 3600 },
};
let allowed = false;
let forced = {};
const sent = [];

const state = (mode) => {
  polls++;
  const is = (name) => mode.split(",").includes(name);
  const hot = is("hot");
  const playing = !is("idle");
  const frames = playing && !is("loading") && !is("noperm");
  const fps = is("menu") ? 1240 + (polls % 9) : 138 + Math.round(12 * Math.sin(polls / 3));
  const game = is("long") ? "The Witcher 3: Wild Hunt - Complete Edition (DirectX 12)" : "Cyberpunk 2077";
  const chat = is("long") ? "TeamSpeak 3 Client" : "Discord";
  const seconds = (is("long") ? 5 : 5040) + Math.round((Date.now() - started) / 1000);
  return {
    fps: frames ? fps : null, low: frames ? Math.round(fps * 0.7) : null, ms: frames ? 1000 / fps : null,
    fpsState: is("noperm") ? "permission" : frames ? "ok" : "nogame",
    game: playing ? { name: game, seconds } : null,
    cpu: hot ? 100 : 37, cpuT: is("noab") ? null : hot ? 104 : 62, gpu: hot ? 99 : 81, gpuT: hot ? 94 : 58,
    ram: 14.2, ramMax: 32, vram: 6.1, vramMax: 12, watts: 180,
    micOff: hot || sound.micOff, mute: hot || sound.mute, vol: is("nosound") ? null : hot ? 100 : vol.all,
    mix: { game: playing && !is("quiet") ? { name: game, vol: vol.game } : null, chat: is("nochat") ? null : { name: chat, vol: vol.chat } },
    apps: setup.apps.map((app) => app.name),
  };
};
const setupState = (mode) => {
  const has = (name) => mode.split(",").includes(name);
  const ok = !has("noperm") || allowed;
  const now = state(mode);
  const fps = has("signout") || (has("noperm") && allowed) ? "signout" : ok ? now.fpsState : "permission";
  return { ...setup, fps, fpsSource: ok && now.fps ? "windows" : null, game: now.game?.name ?? null, cpuTemp: now.cpuT ? "afterburner" : setup.cpuTempDriver === "on" ? "dotdash" : null, ...forced };
};
const act = ({ a, v }) => {
  if (a === "mic") sound.micOff = !sound.micOff;
  if (a === "mute") sound.mute = !sound.mute;
  if (a === "volup") vol.all = Math.min(100, vol.all + 4);
  if (a === "voldown") vol.all = Math.max(0, vol.all - 4);
  if (a === "vol") {
    vol.all = v;
    if (v > 0) sound.mute = false;
  }
  if (a === "gamevol") vol.game = v;
  if (a === "chatvol") vol.chat = v;
};
const change = (what, body, mode) => {
  if (what === "apps") setup.apps = body;
  if (what === "chat") setup.chat = { ...setup.chat, exe: body.exe, name: body.exe.replace(/\.exe$/i, "") };
  if (what === "startup") setup.startup = body.on;
  if (what === "updates") setup.updates.automatic = body.automatic;
  if (what === "permission") {
    if (forced.refuse) return { error: forced.refuse };
    allowed = true;
  }
  if (what === "cputemp") {
    if (forced.refuse) return { error: forced.refuse };
    setup.cpuTempDriver = body.on ? "on" : "off";
  }
  if (what === "update-now") setup.updates = { ...setup.updates, state: "current", checked: 0 };
  return setupState(mode);
};

http
  .createServer(async (request, response) => {
    const path = new URL(request.url, "http://x").pathname;
    const json = (value) => {
      response.setHeader("content-type", "application/json");
      response.end(JSON.stringify(value));
    };
    // Pages opened with ?mode= say so in the Referer of what they ask for.
    const own = new URL(request.headers.referer ?? "http://x").searchParams.get("mode") ?? mode;
    let body = "";
    for await (const part of request) body += part;
    if (path.startsWith("/mode/")) return json((mode = path.slice(6)));
    if ((path === "/api/state" || path === "/api/do") && !request.headers["x-key"]) return response.writeHead(401).end();
    if (path === "/api/state") return json(state(own));
    if (path === "/api/do") return act(JSON.parse(body)), json(state(own));
    if (path.startsWith("/api/setup") && forced.status) return (response.statusCode = forced.status), response.end("No");
    if (path === "/api/setup") return json(setupState(own));
    if (path === "/api/setup/found")
      return setTimeout(() => json({
        apps: ["Blender", "Cyberpunk 2077", "Firefox", "Notepad", "Paint", "Spotify", "Steam", "Valheim"].map((name) => ({ name, target: `C:\\Found\\${name}.lnk` })),
        sound: [["Discord.exe", "Discord"], ["chrome.exe", "Google Chrome"], ["Spotify.exe", "Spotify"]].map(([exe, name]) => ({ exe, name })),
      }), 900);
    if (path === "/test/set") return json((forced = { ...forced, ...JSON.parse(body) }));
    if (path === "/test/sent") return json(sent);
    if (path.startsWith("/api/setup/")) {
      const what = path.slice(11);
      const value = JSON.parse(body || "{}");
      sent.push([what, value]);
      const reply = change(what, value, own);
      return setTimeout(() => json(reply), what === "permission" || what === "cputemp" ? 1500 : 0);
    }
    const file = files[path];
    if (!file || !existsSync(new URL(file[0], assets))) return (response.statusCode = 404), response.end("Not found");
    response.setHeader("content-type", file[1]);
    response.end(readFileSync(new URL(file[0], assets)));
  })
  .listen(port, "127.0.0.1", () => console.log(`http://127.0.0.1:${port} (${mode})`));
