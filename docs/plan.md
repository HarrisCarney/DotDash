# Plan: Dotdash as a standalone app

Status: **approved** (2026-12-23), being built on the `standalone` branch. The exact API is in `api.md`.

## Goal

One `Dotdash.exe` that a friend can download and run. No Afterburner, no RivaTuner, nothing else to install. It keeps itself up to date from GitHub. The dashboard stays a web page, opened on an iPad or phone.

## Checked on this PC (i7-10700K, RTX 5070, not running as administrator)

| Question | Result |
| --- | --- |
| Rust builds without Visual Studio | Yes, with Scoop's `rustup-gnu` and `mingw`. The test program was 1 MB and only used DLLs that come with Windows. |
| GPU use and temperature from NVIDIA's own library (`nvml.dll`, part of the driver) | Works |
| GPU temperature from Windows itself (`D3DKMTQueryAdapterInfo`, type 62) | Works, same value as NVIDIA's. Should cover AMD and Intel too; untested. |
| Volume per program | Works. Discord, Chrome and Steam were all listed. |
| Frame events (ETW) without administrator rights | Refused (error 5). Needs the one-time permission below. |
| CPU temperature from Windows' own sensors | Useless: they read 28 °C and 17 °C. |
| Which programs are games | Windows keeps a list in `HKCU\System\GameConfigStore\Children` (`MatchedExeFullPath`). 23 games on this PC. |
| Access key in git history | Never committed |

## Where each reading comes from

| Reading | Source | Fallback |
| --- | --- | --- |
| FPS, 1% low, frame time | Windows frame events (ETW: DXGI, D3D9, and DxgKrnl for Vulkan and OpenGL) | RivaTuner's shared memory, if it is running |
| GPU use, temperature, memory, power | `nvml.dll` | Windows (`D3DKMT`, GPU performance counters) |
| CPU use, memory | Windows | |
| CPU temperature | Afterburner's shared memory, if it is running | Dotdash's own reading through PawnIO, if the user turned it on. Otherwise the gauge is hidden. |
| Game | Windows' game list, game store folders, or a full-screen window that is drawing frames. Never browsers, Discord, Steam or the desktop. | |
| Time played | From the game's own start time, so restarting Dotdash does not reset it | |

ETW only listens. Nothing is loaded into the game, unlike RivaTuner.

## Install, permission and updates

First run:

1. The exe copies itself to `%LOCALAPPDATA%\Programs\Dotdash\`, adds a Start menu entry and an entry in Settings > Apps, then opens the setup page. A fixed place means the firewall rule keeps working after updates.
2. "Finish setup" on that page shows one administrator prompt. It adds the user to `Performance Log Users` and adds a firewall rule for this exe. The FPS part starts after signing out and in once. The main program never runs as administrator.
3. Settings live in `%APPDATA%\Dotdash\config.json`. On this PC, `app/config.json` is imported so the iPad stays paired.

Updates:

- A version tag makes GitHub Actions build the web pages and the exe, sign them, and publish a release.
- Dotdash asks GitHub for the newest release at start and once a day. It downloads it, checks the signature against a public key inside the exe, and refuses anything that does not match.
- It installs when no game is running, keeps the previous exe, and goes back to it if the new one does not start.
- "Update automatically" can be turned off on the setup page. The dashboard never shows update messages.
- Releases have to be public, or every PC would need a GitHub login. Before anything is published: replace the email address in the commits with GitHub's private one, and include the licences of Outfit, dithercn and qrcode.js.

## What shows when

| | Game running | No game |
| --- | --- | --- |
| Big tile | FPS, chart, time played | Dithered clock |
| Volume | Two sliders: game and voice chat. If one of them has no sound, the PC's volume takes its place. | One slider: the PC's volume |
| Gauges, mic, volume, apps | Shown | Shown |

A game counts after 3 seconds of drawing frames, and ends when its program closes, so loading screens and alt-tabbing do not flip the layout.

The sliders sit in the volume key and are horizontal, like dithercn's `dither-slider`: same dithered fill, but a flat thumb, because shine was rejected. (A column of vertical ones was tried first; the user preferred this.) The game slider changes the volume of the running game's exe, on every sound output. Chat is Discord unless another app is picked on the setup page.

## Setup page

Same look as the dashboard, light and dark, made with dithercn parts. In order: pair a device (QR code), finish setup (only while something is missing), your apps, voice chat app, start with Windows, updates, and a plain list of what is working. Only this PC can open it, as now.

## Code

- `server/`: the Rust program. `src/web.rs` (server, key check, routes), `config.rs`, `audio.rs`, `apps.rs` (finding, launching, pictures), `name.rs` (panel.local), `tray.rs`, `install.rs`, `update.rs`, and `readings/` (`fps.rs`, `gpu.rs`, `cpu.rs`, `game.rs`, `shared_memory.rs`). Pages, font and icons are built into the exe.
- `server/crates/`: `readings`, `install`, `cputemp` (the optional CPU temperature), `sign` (signing releases)
- `web/`: the dashboard and the setup page, each built into one HTML file in `server/assets/`.
- `app/`: today's version. Not touched until the new one is confirmed on the iPad, then removed.

### API

See `api.md`. Dropped, because nothing shows them: `ping down up talk ab`, and the unused "Ask Claude" keys.

## Steps

Each step ends with a commit and a check.

1. **Backend** (three agents): readings; server, sound, apps, tray and name; install, updates and GitHub Actions. Tested on another port beside the running version.
2. **Dashboard** (one agent): clock, time played, sliders, showing and hiding.
3. **Setup page** (one agent).
4. **Check-in**: the user grants the permission, signs out and in, tries a real game and the iPad. Then `app/` goes.

Publishing to GitHub waits until the user sets up the repository.

## Risks

- **FPS cannot be tested before the permission is granted.** The counting is tested with made-up events first. RivaTuner stays as the fallback.
- **Vulkan and OpenGL games** need the noisier DxgKrnl events and are the likeliest to need fixing.
- **"Windows protected your PC"** appears on a friend's first download, because the exe is not signed with a paid certificate. "More info", then "Run anyway". SignPath may do this free for open source projects.
- **ChatMix**: `C:\Tools\ChatMix-NoSonar.ps1` runs on this PC and also sets per-program volumes, but only when a SteelSeries headset's wheel moves.

## Decided by the user

1. The GitHub repository will be public.
2. CPU temperature: Afterburner's when it is running. Dotdash's own reading through PawnIO is allowed because anti-cheat systems accept it now, but it is **off until the user turns it on**, since it installs a driver. What was found on 2026-12-23:
   - FACEIT blocked PawnIO's signature in 2025 and again in July 2026. Both times a newly signed version fixed it; 2.2.0 is the current one. The game refused to start. One forum post claimed bans, without evidence; no confirmed ones were found, and no anti-cheat company has said PawnIO is safe.
   - No reports of trouble with EA Javelin (Battlefield 6), Vanguard, Easy Anti-Cheat or BattlEye, but no official word from any of them either.
   - The driver only answers administrators and the system. Its author advises a small system service that passes on just the reading, rather than opening the driver to everyone.
   - The unmodified installer may be passed on or downloaded (PawnIO.Setup issue 13).
3. One administrator prompt is fine.
