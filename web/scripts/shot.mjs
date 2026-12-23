// Pictures of the pages in Chrome: `node scripts/shot.mjs <mock port> <out folder> "name|/path|width|height|dark or light|mode"...`
import { spawn } from "node:child_process"; import fs from "node:fs";
const [port, out, ...jobs] = process.argv.slice(2);
const dbg = 9333 + Math.floor(Math.random() * 500);
const chrome = spawn("C:/Program Files/Google/Chrome/Application/chrome.exe", ["--headless=new", "--disable-gpu", "--no-first-run", `--remote-debugging-port=${dbg}`, `--user-data-dir=${out}/profile-${dbg}`, "about:blank"], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let page; for (let i = 0; i < 60 && !page; i++) { await sleep(250); try { page = (await (await fetch(`http://127.0.0.1:${dbg}/json`)).json()).find((t) => t.type === "page"); } catch {} }
const ws = new WebSocket(page.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
let id = 0; const wait = new Map(); ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id) { wait.get(d.id)?.(d.result ?? d.error); wait.delete(d.id); } };
const send = (method, params = {}) => new Promise((r) => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
await send("Page.enable");
for (const job of jobs) {
  const [name, path, w, h, scheme, mode] = job.split("|");
  await fetch(`http://127.0.0.1:${port}/mode/${mode}`);
  await send("Emulation.setDeviceMetricsOverride", { width: +w, height: +h, deviceScaleFactor: 2, mobile: true });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
  await send("Page.navigate", { url: `http://127.0.0.1:${port}${path}` });
  await sleep(+(process.env.WAIT ?? 3000));
  const m = await send("Runtime.evaluate", { returnByValue: true, expression: `JSON.stringify([...document.querySelectorAll('.stat')].map(s=>{const v=s.querySelector('.value'),u=v?.querySelector('small'),r=e=>{const b=e.getBoundingClientRect();return [b.left,b.top,b.right,b.bottom].map(Math.round)};return {id:s.id,tile:r(s),value:v&&r(v),unit:u&&r(u),font:v&&getComputedStyle(v).fontSize+' '+getComputedStyle(v).fontFamily}}))` });
  console.log(name, m.result?.value);
  const { data } = await send("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(`${out}/${name}.png`, Buffer.from(data, "base64"));
}
ws.close(); chrome.kill();
