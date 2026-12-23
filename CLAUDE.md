# Dotdash

Called Side Panel until 2026-12-22; the folder still has that name. A PC dashboard shown in an iPad's browser over home Wi-Fi. It shows FPS, CPU use, GPU use, CPU temp and GPU temp, with mic mute, volume and app launch buttons. It replaces a Stream Deck, so there is no Stream Deck software involved.

## Run it

`Start Dotdash.bat` runs `app/start.ps1` hidden. It compiles the C# files in `app/` with Windows PowerShell's `Add-Type` and serves port 8765, plus port 80 if it is free. Nothing needs installing.

- There is no window. An icon by the clock has the setup page, "Start with Windows" (a shortcut in the Startup folder) and Quit. Running the .bat again just opens the setup page.
- The iPad opens `http://panel.local`. `LocalName.cs` answers that name by multicast DNS, only on networks with a router.
- `panel.html` and `setup.html` are read from disk on every request: refresh the browser after changing them.
- Changes to the C# files need Quit and a fresh start. If starting fails, a message box says why.
- The C# files must stay C# 5 (Windows PowerShell's compiler): no `?.`, `$""`, or expression-bodied members.

## Change the dashboard

`app/panel.html` is built from `web/` (React 19, Tailwind v4, dithercn). Don't edit it by hand. In `web/`: `npm install` once, then `npm run build`, which type-checks and writes one self-contained `app/panel.html`. Node is only needed for this, never to run the panel.

- This PC's system PATH has a stray `"` after `PowerShell\7`, which makes npm scripts say 'node' is not recognized. Until it is fixed, run `$env:PATH = $env:PATH -replace '"',''` first.
- `src/index.css`: both themes (light in `:root`, dark in `.dark`) and the whole layout. The theme follows the device's setting.
- `src/components/stat.tsx`: CPU, GPU and temperatures, on dithercn's `Gauge` (half arc). Past the limit it turns red and hatched.
- `src/components/fps.tsx`: the FPS number and the last minute on dithercn's `LineChart`. The dithered band is the lowest and highest FPS within a second either side. Touch readout is off (`interactive={false}`).
- `src/components/dithercn/`: those components as installed. `gauge.tsx` has one addition, the `center` prop, so check it survives an update.
- `src/components/pixel-icon.tsx`: icons as rows of `#`
- `src/app-picture.ts`: pictures for the app keys. Steam's wide cover (460 by 215, the shape of the keys) fills the key; a program's icon is trimmed and sits on its own main colour.
- `src/lib/dither/`: the dithercn engine, as installed. The skill is in `.claude/skills/dithercn`.
- All text is Outfit, served from `app/outfit.woff2`.
- `scripts/icon.mjs`: draws the icon, a dithered gauge above a dot and a dash. `node scripts/icon.mjs` writes `app/home-icon.png` (iPad home screen) and `app/icon.ico` (tray, browser tabs), each size drawn on its own grid.

## Files in app/

- `Deck.cs`: web server, readings, audio, app launching, icons
- `LocalName.cs`: the panel.local name
- `Tray.cs`: the icon by the clock, and starting with Windows. Replaces a `Side Panel.lnk` startup shortcut from before the rename.
- `home-icon.png`, `icon.ico`: drawn by `web/scripts/icon.mjs`
- `panel.html`: the dashboard, built from `web/`
- `setup.html`: pairing QR code and app picker, only served to this PC
- `config.json`: port, access key and chosen apps. **Contains a secret. Never commit it, print it or share it.**

## API

Every `/api/` call needs the header `X-Key: <key>`. The key arrives in the URL fragment (`/#key`) and is kept in localStorage.

- `GET /api/state?panel=1`, polled once a second. `panel=1` marks a dashboard as watching; ping and `nvidia-smi` only run while one is.
  - Used by the dashboard: `fps cpu cpuT gpu gpuT micOff mute vol apps riva`
  - Also available: `low ms ram ramMax vram vramMax watts down up ping game ab talk`
  - Any reading can be `null`. `riva` is `ok`, `nogame`, `closed` or `denied`.
- `POST /api/do` with `{"a": action, "i": index}`: `mic mute volup voldown launch play prev next talk1 talk0`
- `GET /api/icon?i=n`: wide Steam cover (JPEG) or app icon (PNG), or 404
- `/api/setup` and `/api/setup/all`: this PC only

`Route()` in `Deck.cs` serves a fixed list of files, so new asset files need a route, or a build that inlines everything into `panel.html`. Keep the key check, and keep app editing limited to this PC.

## Where readings come from

- FPS: RivaTuner's shared memory (`RTSSSharedMemoryV2`), then Afterburner's
- CPU temp: Afterburner's shared memory (`MAHMSharedMemory`)
- GPU: Afterburner, then `nvidia-smi`
- CPU use and RAM: Windows

## Confirmed on this PC (2026-12-22)

CPU use, CPU temp, GPU use, GPU temp, volume and mic state show real values. FPS was checked with a small OpenGL test window: RivaTuner's numbers reached the dashboard.

Not yet checked: FPS in a real game, mic mute and volume from the iPad itself, launching apps, and `panel.local` from the iPad (Apple's Bonjour on this PC finds it).

Afterburner runs as administrator on this PC. The user has a custom RivaTuner overlay, `pill.ovl`. Alt+R was set as the overlay toggle in both Afterburner and RivaTuner's HotkeyHandler, which probably cancel each other out. Don't change either program's settings without asking.

## What the user wants from the design

- Very clear and uncluttered. A busier version with nine readings, a clock and media keys was rejected as overwhelming.
- Flat. No shine, reflections or lit edges on the keys; those were rejected too.
- Text sizes and spacing in proportion, with the number the biggest thing in each tile.
- Inspired by the Firedies Stream Deck plugin, but without its logo, name or artwork.
- "Ask Claude" was removed at the user's request. Its code (`Talk`, `talk1`, `talk0`) is still in `Deck.cs`, unused.
- Main screen is an iPad. Phones should work too, in both orientations.
- Retro look, chosen by the user: dithercn's gauge for the stats and its line chart for FPS (these replaced dithered bars and a graph behind the FPS number), with pixel icons and corners. All text is sans serif: a pixel font for the numbers was tried and the user had it removed.
- App keys are only the picture, filling the key, with rounded pixel corners. No name beside it; the name shows only when there is no picture.

The iPad loads the page over plain `http://`, so browser features that need a secure context (wake lock, service workers) won't work there.

## Under discussion, not approved

Replacing `app/` with a standalone Rust .exe that needs neither Afterburner nor RivaTuner and updates itself from GitHub: see `docs/plan.md`, on the `standalone` branch. The user approved the plan on 2026-12-23. Nothing that could upset an anti-cheat system. PawnIO, for the CPU temperature, is allowed but only as something the user turns on; never install it for them.

Rust is installed for this user through Scoop (`rustup-gnu` and `mingw`). Both `bin` folders have to be on PATH to build: `mingw` supplies the `dlltool` and `as` that the `windows` crate needs.

Showing who is in the user's Discord call and who is talking. Discord's desktop app offers this on this PC through the pipe `discord-ipc-0` (`GET_SELECTED_VOICE_CHANNEL`, `VOICE_STATE_*`, `SPEAKING_START`, `SPEAKING_STOP`), with no bot. It needs a free Discord app owned by the user and one Authorize click; Discord limits unapproved apps to their listed testers. Not tried yet.
