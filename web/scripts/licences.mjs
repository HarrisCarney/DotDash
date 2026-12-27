// Collects the licence notices of the libraries inside Dotdash.exe into server/crates/install/libraries.txt, which each
// release carries in Licences.txt. Run it after adding or updating a library: node web/scripts/licences.mjs
// It needs `npm install` in web/ and cargo. It stops when a library has no licence file, or one not seen before.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const web = fileURLToPath(new URL("..", import.meta.url));
const server = join(web, "../server");
const target = join(server, "crates/install/libraries.txt");

// Written out by hand in licences.txt, beside the target.
const already = ["qrcode-generator", "curve25519-dalek", "ed25519-dalek", "subtle"];
const known = ["MIT", "MIT OR Apache-2.0", "Apache-2.0 OR MIT", "MIT/Apache-2.0", "Unlicense OR MIT", "0BSD", "(MIT OR Apache-2.0) AND Unicode-3.0"];

const cargo = (...args) => execFileSync("cargo", args, { cwd: server, encoding: "utf8", maxBuffer: 1 << 28 });

function webLibraries() {
  const { packages } = JSON.parse(readFileSync(join(web, "package-lock.json"), "utf8"));
  return Object.entries(packages)
    // Types are gone after the build. Tailwind is a build tool, but its base styles end up in the pages.
    .filter(([path, it]) => path === "node_modules/tailwindcss" || (path && !it.dev && !it.optional && !/@types\/|\/csstype$/.test(path)))
    .map(([path, it]) => ({ name: path.split("node_modules/").pop(), version: it.version, licence: it.license, folder: join(web, path) }));
}

function rustLibraries() {
  const inside = new Set(
    cargo("tree", "--locked", "-e", "normal", "--target", "x86_64-pc-windows-msvc", "--prefix", "none", "-p", "dotdash", "-p", "cputemp-service", "--format", "{p}")
      .split("\n")
      .map((line) => line.split(" ").slice(0, 2).join(" ").trim()),
  );
  return JSON.parse(cargo("metadata", "--locked", "--format-version", "1"))
    .packages.filter((it) => it.source && inside.has(`${it.name} v${it.version}`))
    .map((it) => ({ name: it.name, version: it.version, licence: it.license, folder: dirname(it.manifest_path) }));
}

/** Under a choice of licences, Dotdash uses the MIT one. */
function notices({ name, licence, folder }) {
  if (!known.includes(licence)) throw new Error(`${name} has a licence not seen before: ${licence}`);
  const files = existsSync(folder) ? readdirSync(folder).filter((file) => /^licen[sc]e/i.test(file)) : [];
  const chosen = files.filter((file) => /mit/i.test(file)).slice(0, 1);
  if (!chosen.length) chosen.push(...files.filter((file) => !/apache|unicode|thirdparty/i.test(file)).slice(0, 1));
  if (licence.includes("Unicode")) chosen.push(...files.filter((file) => /unicode/i.test(file)));
  if (chosen.length !== (licence.includes("Unicode") ? 2 : 1)) throw new Error(`${name} has no licence file in ${folder}`);
  return chosen.map((file) => readFileSync(join(folder, file), "utf8").replace(/\r/g, "").trim());
}

const byText = new Map();
for (const library of [...webLibraries(), ...rustLibraries()]) {
  if (already.includes(library.name)) continue;
  for (const text of notices(library)) {
    // Only the line breaks differ between many of them.
    const key = text.replace(/\s+/g, " ");
    if (!byText.has(key)) byText.set(key, { text, names: new Set() });
    byText.get(key).names.add(`${library.name} ${library.version}`);
  }
}

const parts = [...byText.values()].map(({ text, names }) => `== ${[...names].sort().join(", ")}\n\n${text}\n`);
writeFileSync(target, `Libraries inside Dotdash.exe, and their licences. Collected by web/scripts/licences.mjs.\n\n\n${parts.join("\n\n")}`);
console.log(`${target}: ${parts.length} notices`);
