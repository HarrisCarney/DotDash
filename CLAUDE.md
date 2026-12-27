# Dotdash

Called Side Panel until 2026-12-22. A PC dashboard shown in an iPad's browser over home Wi-Fi. It shows FPS, CPU use, GPU use, CPU temp and GPU temp, with mic mute, volume and app launch buttons. It replaces a Stream Deck, so there is no Stream Deck software involved.

## Two versions, for now

- **New: `server/` + `web/`**. One `Dotdash.exe` in Rust with the pages built in, needing neither Afterburner nor RivaTuner. Plan: `docs/plan.md`. Contract between the two halves: `docs/api.md`, which is what counts when code and docs differ from memory.
- **Old: `app/`**, C# compiled by Windows PowerShell. The user still runs this one. Leave it alone until they confirm the new one on the iPad, then remove it together with this section, "The old version" and `Start Dotdash.bat`.

Both use ports 8765 and 80, so they can't run together. Never stop the user's copy for a test.

## Build and test the new version

Pages first, because the exe contains them. In `web/`, then in `server/`:

- `npm run build` type-checks and writes `server/assets/panel.html` and `setup.html` (git-ignored).
- `cargo build`, `cargo test --workspace`. Debug builds never install or update anything.
- `dotdash.exe --portable <folder>` runs a separate copy with its own `config.json` (`port`, `key`), reachable from this PC only. `--lan` opens it to the network, `--tray` adds the icon. Use this for tests, on a spare port.
- `node web/scripts/mock.mjs <port> <mode>` serves the pages with made-up readings; the modes are listed at its top. `web/scripts/shot.mjs` takes pictures in Chrome.
- Rust is installed for this user through Scoop (`rustup-gnu` and `mingw`). Both `bin` folders have to be on PATH: `mingw` supplies the `dlltool` and `as` that the `windows` crate needs.
- This PC's system PATH has a stray `"` after `PowerShell\7`, which makes npm scripts say 'node' is not recognized. Until it is fixed, run `$env:PATH = $env:PATH -replace '"',''` first.
- Microsoft Defender flagged test programs that copied and started themselves (`Bearfoos.A!ml`, a guess by machine learning). Don't run such tests here, never add an exclusion, and never disguise anything. See `docs/releasing.md`.

## Where things are in `server/`

- `src/`: `main.rs` (start order), `web.rs` (server), `api.rs`, `audio.rs` (mic, volume, volume per app), `apps.rs` (launching, pictures), `name.rs` (panel.local), `tray.rs`, `config.rs`, `win.rs`
- `crates/readings`: FPS from Windows' event tracing, else RivaTuner; graphics card from `nvml.dll`, else Windows; CPU temperature from Afterburner only; which game is running
- `crates/install`: copies itself to `%LOCALAPPDATA%\Programs\Dotdash`, the one administrator step, updates from GitHub with a signature and a way back, uninstall. Settings live in `%APPDATA%\Dotdash`.
- `crates/sign`: signs releases. `crates/cputemp`: optional CPU temperature through PawnIO.

The firewall rule covers private networks only, on purpose. Windows marks most new Wi-Fi as public, this PC's included, so the setup page explains how to change it (`publicNetwork`).

## Change the pages

`web/` is React 19, Tailwind v4 and dithercn, built into one self-contained file per page.

- `src/theme.css`: both themes, shared by the pages. The theme follows the device's setting.
- `src/index.css`: the dashboard's layout. `src/setup/`: the setup page, with its own `setup.css`.
- `src/components/stat.tsx`: CPU, GPU and temperatures, on dithercn's `Gauge` (half arc). Past the limit it turns red and hatched.
- `src/components/fps.tsx`: FPS, time played, and the last minute on dithercn's `LineChart`. The dithered band is the lowest and highest FPS within a second either side.
- `src/components/clock.tsx`, `sky.tsx`: replace the FPS tile when no game runs. The sun crosses from 6:00 to 18:00, the moon the rest of the time.
- `src/components/controls.tsx`, `fader.tsx`: the keys and the volume tile. One slider for the PC, or two in a game (game and chat app), with a speaker button that mutes the PC.
- `src/steady.ts`: keeps the layout from flickering when a reading drops out for a moment.
- `src/components/dithercn/`, `src/lib/dither/`: as installed. `gauge.tsx` has one addition, the `center` prop, so check it survives an update. The skill is in `.claude/skills/dithercn`.
- `src/components/pixel-icon.tsx`: icons as rows of `#`
- `src/app-picture.ts`: pictures for the app keys. Steam's wide cover (460 by 215, the shape of the keys) fills the key; a program's icon is trimmed and sits on its own main colour.
- `scripts/licences.mjs`: collects the licence notices of the libraries. Run it after changing any.
- `scripts/icon.mjs`: draws the icon, a dithered gauge above a dot and a dash, each size on its own grid.
- All text is Outfit.

## The old version

`Start Dotdash.bat` runs `app/start.ps1` hidden, which compiles the C# files. They must stay C# 5: no `?.`, `$""`, or expression-bodied members. Changes need Quit (icon by the clock) and a fresh start.

- `Deck.cs`: web server, readings, audio, app launching, icons
- `LocalName.cs`: the panel.local name
- `Tray.cs`: the icon by the clock, and starting with Windows. Replaces a `Side Panel.lnk` startup shortcut from before the rename.
- `home-icon.png`, `icon.ico`: drawn by `web/scripts/icon.mjs`
- `panel.html`, `setup.html`: older builds. `web/` no longer writes them.
- `config.json`: port, access key and chosen apps. **Contains a secret. Never commit it, print it or share it.**

It reads FPS from RivaTuner's shared memory and temperatures from Afterburner's. Its API is an older form of `docs/api.md`.

## Confirmed on this PC (2026-12-22)

CPU use, CPU temp, GPU use, GPU temp, volume and mic state show real values. FPS was checked with a small OpenGL test window: RivaTuner's numbers reached the dashboard.

Not yet checked: FPS in a real game, mic mute and volume from the iPad itself, launching apps, and `panel.local` from the iPad (Apple's Bonjour on this PC finds it).

Afterburner runs as administrator on this PC. The user has a custom RivaTuner overlay, `pill.ovl`. Alt+R was set as the overlay toggle in both Afterburner and RivaTuner's HotkeyHandler, which probably cancel each other out. Don't change either program's settings without asking.

## What the user wants from the design

- Very clear and uncluttered. A busier version with nine readings, a clock and media keys was rejected as overwhelming. The clock is back by request, but only in place of FPS when no game runs.
- Flat. No shine, reflections or lit edges on the keys; those were rejected too.
- Text sizes and spacing in proportion, with the number the biggest thing in each tile.
- Inspired by the Firedies Stream Deck plugin, but without its logo, name or artwork.
- "Ask Claude" was removed at the user's request. Its code (`Talk`, `talk1`, `talk0`) is still in `Deck.cs`, unused.
- Main screen is an iPad. Phones should work too, in both orientations.
- Retro look, chosen by the user: dithercn's gauge for the stats and its line chart for FPS (these replaced dithered bars and a graph behind the FPS number), with pixel icons and corners. All text is sans serif: a pixel font for the numbers was tried and the user had it removed.
- App keys are only the picture, filling the key, with rounded pixel corners. No name beside it; the name shows only when there is no picture.

The iPad loads the page over plain `http://`, so browser features that need a secure context (wake lock, service workers) won't work there.

## Decided by the user (2026-12-23)

- The standalone version, as in `docs/plan.md`. The GitHub page will be public, under the MIT licence; nothing is published without the user. The email address in the commits may stay (2026-12-27).
- One administrator prompt is fine. Nothing that could upset an anti-cheat system.
- CPU temperature through PawnIO is an option that is off by default. Never install it for them. Say only what is known: no confirmed bans were found, one forum post claims some without evidence, and no anti-cheat company calls it safe.
- Volume is a horizontal slider in the volume tile, two of them during a game. A column of vertical ones was tried first.

## Offered, not answered

Showing who is in the user's Discord call and who is talking. Discord's desktop app offers this on this PC through the pipe `discord-ipc-0` (`GET_SELECTED_VOICE_CHANNEL`, `VOICE_STATE_*`, `SPEAKING_START`, `SPEAKING_STOP`), with no bot. It needs a free Discord app owned by the user and one Authorize click; Discord limits unapproved apps to their listed testers. Not tried yet.
