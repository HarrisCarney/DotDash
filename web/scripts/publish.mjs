// Copies the built pages to where the server takes them from.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

const assets = new URL("../../server/assets/", import.meta.url);
mkdirSync(assets, { recursive: true });
for (const [from, to] of [["dist/index.html", "panel.html"], ["dist-setup/setup.html", "setup.html"]]) {
  const html = readFileSync(new URL(`../${from}`, import.meta.url), "utf8").replace(
    /<!doctype html>/i,
    "<!DOCTYPE html>\n<!-- Built from web/ with `npm run build`. Edit the files there, not this one. -->",
  );
  writeFileSync(new URL(to, assets), html);
  console.log(`server/assets/${to} written, ${Math.round(html.length / 1024)} KB`);
}
