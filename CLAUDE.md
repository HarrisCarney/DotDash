# Side Panel

A PC dashboard shown in an iPad's browser over home Wi-Fi. It shows FPS, CPU use, GPU use, CPU temp and GPU temp, with mic mute, volume and app launch buttons. It replaces a Stream Deck, so there is no Stream Deck software involved.

## Run it

`Start Side Panel.bat` runs `app/start.ps1`, which compiles `app/Deck.cs` with Windows PowerShell's `Add-Type` and serves port 8765. Nothing needs installing.

- `panel.html` and `setup.html` are read from disk on every request: refresh the browser after editing them.
- Changes to `Deck.cs` need the window closed and started again.
- `Deck.cs` must stay C# 5 (Windows PowerShell's compiler): no `?.`, `$""`, or expression-bodied members.

## Files in app/

- `Deck.cs`: web server, readings, audio, app launching, icons
- `panel.html`: the iPad dashboard, plain HTML/CSS/JS in one file
- `setup.html`: pairing QR code and app picker, only served to this PC
- `config.json`: port, access key and chosen apps. **Contains a secret. Never commit it, print it or share it.**

## API

Every `/api/` call needs the header `X-Key: <key>`. The key arrives in the URL fragment (`/#key`) and is kept in localStorage.

- `GET /api/state?panel=1`, polled once a second. `panel=1` marks a dashboard as watching; ping and `nvidia-smi` only run while one is.
  - Used by the dashboard: `fps cpu cpuT gpu gpuT micOff mute vol apps riva`
  - Also available: `low ms ram ramMax vram vramMax watts down up ping game ab talk`
  - Any reading can be `null`. `riva` is `ok`, `nogame`, `closed` or `denied`.
- `POST /api/do` with `{"a": action, "i": index}`: `mic mute volup voldown launch play prev next talk1 talk0`
- `GET /api/icon?i=n`: Steam cover (JPEG) or app icon (PNG), or 404
- `/api/setup` and `/api/setup/all`: this PC only

`Route()` in `Deck.cs` serves a fixed list of files, so new asset files need a route, or a build that inlines everything into `panel.html`. Keep the key check, and keep app editing limited to this PC.

## Where readings come from

- FPS: RivaTuner's shared memory (`RTSSSharedMemoryV2`), then Afterburner's
- CPU temp: Afterburner's shared memory (`MAHMSharedMemory`)
- GPU: Afterburner, then `nvidia-smi`
- CPU use and RAM: Windows

## Not yet confirmed on this PC

It was built remotely and tested only with sample data. Check these for real: FPS, temperatures, mic mute, volume, launching, and app icons. The user reported FPS missing in an earlier version, before it read RivaTuner directly. Whether that fixed it is unknown.

Afterburner runs as administrator on this PC. The user has a custom RivaTuner overlay, `pill.ovl`. Alt+R was set as the overlay toggle in both Afterburner and RivaTuner's HotkeyHandler, which probably cancel each other out. Don't change either program's settings without asking.

## What the user wants from the design

- Very clear and uncluttered. A busier version with nine readings, a clock and media keys was rejected as overwhelming.
- Flat. No shine, reflections or lit edges on the keys; those were rejected too.
- Text sizes and spacing in proportion: label, big number, unit under it, thick bar.
- Inspired by the Firedies Stream Deck plugin, but without its logo, name or artwork.
- "Ask Claude" was removed at the user's request. Its code (`Talk`, `talk1`, `talk0`) is still in `Deck.cs`, unused.
- Main screen is an iPad. Phones should work too, in both orientations.

## Next task: retro look with dithercn

The user asked to add dithercn and give the project a more retro feel, using dithers coloured from the theme.

1. The project has no React, Tailwind or shadcn yet. dithercn needs React 19, Tailwind CSS v4 and shadcn/ui, so set those up first, keeping the current layout, controls and API. `Start Side Panel.bat` must still be all the user runs: no Node needed at run time.
2. Install: `npx shadcn@latest add https://dithercn.dev/r/dithercn-skill.json`
3. Read `.agents/skills/dithercn/SKILL.md` and follow it. If it isn't on disk, read https://dithercn.dev/.well-known/agent-skills/dithercn/SKILL.md. Docs: https://dithercn.dev/docs and https://dithercn.dev/llms.txt
4. The user has not chosen a dither yet. Ask in one question. Already suggested:
   - Dithered bars under each reading, plus a dithered FPS graph behind the big number (recommended; easiest to read)
   - A retro grid in the FPS box only, scrolling faster as FPS rises
   - A slow glow from the bottom of the screen that warms up with GPU temperature
5. Build it on the engine. Install an example component only if it is exactly what was asked for; otherwise write a field on `DitherShader`.
6. The dashboard is dark only, so add a light theme. Check both themes at iPad and phone sizes and with reduced motion, and fix what doesn't read. Then tell the user what was made and where.

The iPad loads the page over plain `http://`, so browser features that need a secure context (wake lock, service workers) won't work there.

## Under discussion, not approved

Replacing `Deck.cs` with a small Rust .exe so Afterburner and RivaTuner aren't needed for this dashboard: FPS from Windows frame events (ETW; needs admin or the Performance Log Users group), GPU from NVIDIA's NVML, CPU temp through the PawnIO driver. The user hasn't agreed to build it or to install PawnIO. Ask first.
