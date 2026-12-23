// Copies the built page to where Deck.cs serves it from.
import { readFileSync, writeFileSync } from "node:fs";

const from = new URL("../dist/index.html", import.meta.url);
const to = new URL("../../app/panel.html", import.meta.url);
const html = readFileSync(from, "utf8").replace(
  /<!doctype html>/i,
  "<!DOCTYPE html>\n<!-- Built from web/ with `npm run build`. Edit the files there, not this one. -->",
);
writeFileSync(to, html);
console.log(`app/panel.html written, ${Math.round(html.length / 1024)} KB`);
