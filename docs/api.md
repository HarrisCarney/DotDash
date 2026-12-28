# API

The contract between `server/` and `web/`. Change it here first.

Every `/api/` call needs the header `X-Key`, or it gets status 401. For the dashboard its value does not matter: anyone on the network may open that. The header only keeps other websites out, because browsers do not let them send it. `/api/setup*` needs the key from `config.json` in it, and only answers this PC (loopback). Replies are JSON and never cached. Any reading can be `null`. A failed action replies `{ "error": "words for the user" }` with status 200.

## Pages

`/` dashboard, `/setup` setup page (this PC only), `/outfit.woff2`, `/home-icon.png`, `/icon.ico`

## GET /api/state?panel=1

Polled once a second. `panel=1` marks a dashboard as watching; costly readings only run while one is.

```json
{
  "fps": 143, "low": 98, "ms": 6.9,
  "fpsState": "ok",
  "game": { "name": "Cyberpunk 2077", "seconds": 5040 },
  "cpu": 37, "cpuT": 62, "gpu": 81, "gpuT": 58,
  "ram": 14.2, "ramMax": 32, "vram": 6.1, "vramMax": 12, "watts": 180,
  "micOff": false, "mute": false, "vol": 46,
  "mix": { "game": { "name": "Cyberpunk 2077", "vol": 80 }, "chat": { "name": "Discord", "vol": 60 } },
  "apps": ["Cyberpunk 2077", "Spotify"]
}
```

- `game`: null when no game is running. It appears after 3 seconds of drawing frames and goes when the game's program closes. `seconds` counts from the program's own start time.
- `game` can be set while `fps` is null: a loading screen, or no permission to count frames.
- `fpsState`: `ok`, `nogame`, `permission` (setup not finished), `signout` (finished, but needs a sign-out) or `error`.
- `cpuT` is null unless Afterburner is running or the user turned on Dotdash's own reading. The dashboard hides that gauge.
- `mix.game` and `mix.chat`: null when that program has no sound session. `vol` is 0 to 100.

## POST /api/do

`{ "a": action, "i": index, "v": value }`. Replies with the new state.

- `mic mute volup voldown play prev next`
- `launch` with `i`
- `vol`, `gamevol`, `chatvol` with `v` 0 to 100: the PC's volume, the running game's, the chat app's. `vol` above 0 also unmutes.

## GET /api/icon?i=n

The app's picture: Steam's wide cover (JPEG) or the program's icon (PNG), or 404.

## GET /api/setup

```json
{
  "version": "0.1.0",
  "pair": { "named": "http://panel.local/", "address": "http://192.168.1.20:8765/" },
  "connected": true,
  "apps": [{ "name": "Spotify", "target": "C:\\...\\Spotify.lnk" }],
  "fps": "permission", "fpsSource": null, "game": null,
  "publicNetwork": false, "cpuTemp": null, "cpuTempDriver": "off", "gpu": "NVIDIA GeForce RTX 5070", "mic": true,
  "chat": { "exe": "Discord.exe", "name": "Discord", "running": true },
  "startup": true,
  "updates": { "automatic": true, "state": "current", "available": null, "checked": 3600 }
}
```

- `pair.named` is null when the name cannot be answered. It is `panel2.local` (then 3, and so on) when another PC on the network is `panel.local` already, and can change while Dotdash runs. `connected`: a dashboard asked for its state in the last 10 seconds.
- `fps`: as `fpsState`. `fpsSource`: `windows`, `rivatuner` or null. `cpuTemp`: `afterburner`, `dotdash` or null.
- `publicNetwork`: Windows treats the network with the internet on it as public. The firewall rule covers private networks only, so devices cannot get in until the user changes that in Windows' settings.
- `cpuTempDriver`: Dotdash's own CPU temperature, which installs the PawnIO driver. `unsupported`, `off`, `on` or `failed` (turned on, but no reading).
- `updates.state`: `unavailable` (a build without a release address), `current`, `checking`, `downloading`, `ready` (waits for the game to end) or `failed` (with `available`: that version did not install; without: GitHub could not be asked). `checked`: seconds ago, or null.

## GET /api/setup/found

`{ "apps": [{ "name", "target" }], "sound": [{ "exe", "name" }] }`. Slow. `sound` lists programs with a sound session, for picking the chat app.

## POST /api/setup/...

Each replies with the same body as `GET /api/setup`, or `{ "error" }`.

- `apps`: the whole list, at most 24
- `chat`: `{ "exe": "Discord.exe" }`
- `startup`: `{ "on": true }`
- `updates`: `{ "automatic": true }`
- `update-now`: `{}`, checks now, and installs what it finds
- `cputemp`: `{ "on": true }`, shows Windows' administrator prompt, and replies once it is done
- `permission`: `{}`, shows Windows' administrator prompt, and replies once it is answered
