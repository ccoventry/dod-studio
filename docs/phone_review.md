# Reviewing highlights on the phone (#2098)

The owner wants to review highlights on the phone while away from the PC: watch each one and mark it Keep, Maybe or Skip, with the marks landing in Studio as the in-game review keys (Y/M/N) save them. The demo itself plays on the phone, not a rendered clip. The long-term wish is a mobile DoD Studio; this is its first proof of concept, so its pieces (serving, pairing, the player, the marks) are meant to be reused.

This file records the spike: what was built, what it measured, where Studio keeps review marks, and the build steps proposed from it. Nothing here is in Studio yet.

## Verdict

**It works, and it meets the bar on a home network.** A real POV highlight plays from its first tick in a phone-sized browser, with the map, the players, the first-person gun and the kill feed, at a steady 60 fps, and the Keep / Maybe / Skip buttons record the answer on the PC. Open-to-picture time is about 5 s when the game files arrive fast (CPU slowed 4x to stand in for a phone), and otherwise is set by how fast the phone downloads about 71 MB of game files: 9.9 s at 100 Mbit/s, 16 s at 50 Mbit/s. Trimming the map's texture files to the textures it uses (below) cuts the download by a third: 9.0 s and 12.2 s. Away from home at 20 Mbit/s it is 25-34 s, so that case needs the caching in build step 5. It was measured in Chromium with Android phone emulation, not on a real phone: the owner's phone test is the next step (below).

## What was built (the spike)

All of it lives in the viewer's own repo, `ccoventry/dod-web-demo-viewer` (`docs/web_preview_viewer.md` there has the engine history), on its branch `rnd/phone-review-2098` (ccoventry/dod-web-demo-viewer#3, not merged); nothing was added to Studio.

- **`phone.html`:** one highlight, played in the browser by the viewer's engine (Xash3D-FWGS compiled to WebAssembly, `xash3d-fwgs@1.2.2`, with the stock Half-Life client, since no DoD client exists for the browser). Under the picture: Replay, Pause, Keep, Maybe, Skip. Portrait puts a 16:9 picture on top and the buttons at the bottom, in thumb reach; landscape gives the picture the screen and puts the buttons in a column on the right.
- **`phone-server.js`:** a small Node server, no dependencies. It serves the page, a list of the game files the highlight needs (each read where it already is in the install: nothing is copied, nothing leaves the PC), the highlight list, and takes the marks (`POST /api/mark`), appending each to a file in the format of the game's own answer line (below). With a `token` in its config every request needs it once (`?t=<code>`, then a cookie): the stand-in for pairing. It refuses to bind to a network address without a code of 8 characters or more, compares codes in equal time, locks an address out for a minute after 20 wrong codes, and answers a malformed request with 400 instead of stopping. Its limits: it is plain `http`, so the code travels in clear and anyone capturing the home Wi-Fi can read it, then fetch the same game files and add marks; and the code is fixed per config, not one-time. Fine for a few minutes' test; build step 3 lists what a shipped server needs.
- **`xash-transcode --hide-motd`:** the viewer's transcoder already cuts a highlight out of a demo into the engine's demo format (`cut`); the new switch keeps the recording server's message of the day off the picture (the stock client never closes it). One byte changes: the flag of the signon's finished MOTD message. Only the signon is searched: the message's shape turns up by chance in playback traffic (57 times in 18 of 24 players' `solifotw-*` demos, one demo each), and a scan of every payload would flip those bytes.

How the highlight was made (`solifotw-pb2`, soul! pb_'s 3-kill Scoped K98 highlight, 14:51:51 to 15:30 on the viewdemo clock, read in place from the PRE install):

    xash-transcode cut <PRE>\dod\solifotw-pb2.dem pb2hl.dem 325.1 364.2 --preroll 0 --hide-motd
    xash-transcode pack <PRE>\dod\solifotw-pb2.dem pack.zip --game-root <PRE>   (only its file list is used)

The cut took 2.5 s and is 752 KB for 39 s of play. The file list is the demo's precache list plus the engine's base files (`gfx.wad`, `decals.wad`, `delta.lst`, `sprites/hud.txt` and the HL sprites) plus `extras.pk3` from the engine package (its fonts).

### Problems found and fixed on the way

Each was seen, not guessed:

1. **`+playdemo` on the command line is ignored by this engine build**: it boots to the main menu. The page sends `playdemo` as a console command instead, once the engine prints `Time to first frame` (sent earlier, it is lost; the first try sent it 3 frames after start and missed one run in three).
2. **The engine asks the browser for fullscreen on its canvas** when it starts, which covers the page's buttons; `-windowed` stops it.
3. **The engine sizes its picture by `devicePixelRatio`** (2.6 on a Pixel 7): the page reports 1, so a phone draws 412x231 pixels in portrait, not 9 times that. A sharper picture is `?scale=2`.
4. **The recording server's MOTD box stayed over the middle of the view** for the whole highlight (the stock client only clears it when the player respawns). Fixed in the transcoder (`--hide-motd`).
5. **The engine printed an error line over the picture every frame** (the stock client asks for a HUD sprite DoD's files don't have). The page sets `developer 0` once the demo is connected.

## Measurements

Chromium 151 headless with GPU (`--use-angle=d3d11`, so the GPU is a desktop one, far faster than a phone's; the frame rate below says the CPU keeps up, not that a phone's GPU does, though a GoldSrc map at 412x231 pixels is a light load for any phone made in the last several years), Playwright's `Pixel 7` profile (412x839 CSS pixels, touch, Android user agent), the server on this PC, every run with an empty browser cache. CPU slowdown is Chromium's CPU throttling; network speed is its network emulation, which also slows the engine's own download from the CDN. Times are from opening the page, with `?autostart=1` (no tap).

| Run | CPU | Network | Game files in | Picture at the highlight's first tick | fps (median, lowest 1 s) |
|---|---|---|---|---|---|
| A | full | unthrottled (localhost) | 0.6 s | **2.7 s** | 60, 55 |
| B (two runs) | 4x slower | unthrottled | 1.6 s | **5.1 s** | 60, 55 |
| H | 6x slower | unthrottled | 2.5 s | **7.7 s** | 56, 46 |
| I | 4x slower | 100 Mbit/s, 10 ms | 6.4 s | **9.9 s** | 60, 56 |
| C | 4x slower | 50 Mbit/s, 10 ms | 12.3 s | **16.0 s** | 60, 56 |
| E | 4x slower | 20 Mbit/s, 60 ms (away from home) | 30.3 s | **33.8 s** | 60, 56 |
| F | 4x slower | 50 Mbit/s, no gzip | 17.8 s | **21.3 s** | 60, 56 |
| D | 4x slower | unthrottled, page **not** a secure context | 1.6 s | **5.1 s** | 60, 56 |
| G | 4x slower | unthrottled, desktop 1280x720 | 1.6 s | **5.4 s** | 60, 59 |
| J | 4x slower | 100 Mbit/s, trimmed WAD | 5.5 s | **9.0 s** | 60, 56 |
| K | 4x slower | 50 Mbit/s, trimmed WAD | 8.6 s | **12.2 s** | 60, 56 |
| L | 4x slower | 20 Mbit/s, 60 ms, trimmed WAD | 21.9 s | **25.5 s** | 60, 55 |

What the time is made of (run B): the engine runtime starts while the files download (0.2 s, in parallel with their 1.6 s); writing the files into the engine's memory takes 0.1 s; the engine boots in 0.6 s; the demo's signon (loading the map and the 203 models) takes 2.6 s; the first frame follows 0.1 s later. Without throttling the signon is 1.6 s.

Tapping **Watch** after the page has the files (the owner's flow, run TAP): 3.9 s with the CPU 4x slower (2.1 s at full speed) from the tap to the picture.

**Payload** (what the phone downloads per highlight, today, nothing cached):

| What | On disk | On the wire |
|---|---|---|
| Player, weapon and map models (`.mdl`, 203 files: every class the server precaches) | 46.7 MB | |
| Texture files (`.wad`: the map's two plus `gfx.wad`, `decals.wad`) | 36.3 MB | |
| Sprites, BSP, sky, sounds the precache list names, the rest | 18.5 MB | |
| The game's client and server (`hlsdk-portable` WebAssembly) | 1.3 MB | |
| The cut demo | 0.75 MB | |
| **Game files, all** (434 files, the rows above) | **103.5 MB** | **70.6 MB** gzipped |
| Engine (`xash.wasm` and friends, from the jsDelivr CDN; open source, no game files) | 5.3 MB | 1.5 MB |

The wire figures are each run's whole count from the PC (439 requests, 444 with the engine's 5 from the CDN: the game files, the page, its two lists, and the game's client and server fetched a second time by the engine, which the page no longer does), so they are a little above the files alone. Without gzip (run F) the same count is 104.9 MB.

`armory.wad` alone is 27.9 MB, and `dod_solitude2` uses 20 of its 426 textures (0.77 MB). Serving a WAD trimmed to the map's textures (run J) takes the game files to about 47 MB (from 70.6 MB) on the wire. Sounds were not sent (the spike has no sound).

**Memory** (run MEM): the engine's WebAssembly memory is 256 MB from the start (fixed by the build); the game files sit in the engine's in-memory file system as ArrayBuffers (about 103 MB) outside the JavaScript heap (12-16 MB). Windows' figures for the browser's processes 10 s into the highlight: the page's renderer process 717 MB private (635 MB working set), the GPU process 664 MB private (this PC's desktop GPU driver; a phone shares its memory between the two). Over 700 MB for one tab is a lot for a phone: one with 6 GB or more should hold it, a smaller one may reload the tab when it goes to the background. Freeing the files once the engine has loaded them is in build step 5.

**Touch:** Replay, Pause and the three marks are 52 px tall buttons; `touch-action: manipulation` stops double-tap zoom. Pause works (`pause` in the console stops the demo clock: two screenshots 1.5 s apart while paused are the same picture), and Replay while paused plays again with the button back on Pause. Tapping Keep posted the mark and the server wrote it. Turning the phone (portrait to landscape and back) resizes the picture with it.

**Not a secure context is fine.** A phone opens the PC by its home-network address over plain `http`, which browsers do not treat as secure: no service worker, no `crossOriginIsolated`, no Cache Storage. Run D loaded the page by a name that is not `localhost` to check: it plays the same. This engine build is single-threaded and needs none of those. (Cache Storage would be the easy way to keep game files on the phone between highlights; IndexedDB works without a secure context and does the same job.)

Watchable? Yes, with two limits: there is **no sound** (the spike sends no sounds; adding them is a payload question: this demo precaches 305 sounds, 18.9 MB), and there is **no DoD HUD** (no health, ammo or class: the stock Half-Life client draws only the kill feed, which works, and the crosshair). Weapon effects (muzzle flash, shells) are missing too (`events/weapons/*.sc not precached`, a known gap in the viewer's transcoder). The camera, the gun, the players, the kill feed and the map look right in every screenshot of the run.

## Where Studio keeps review marks today

Found in the code, left unchanged. A phone mark should enter through the first of these, so everything after it behaves as an in-game answer does.

1. **The game's answer line.** The hook (`goldsrc-hooks/src/review.rs`) sends each answer to Studio over the game's events pipe as one tab-separated line:

        [dod-studio] REVIEW <TAB> <demo path> <TAB> <key> <TAB> yes|maybe|no <TAB> <from> <TAB> <to> [<TAB> <note>]

   `native/src/review_queue.rs` (`parse_event`) turns it into `ReviewEvent::Answer { demo, key, verdict, from, to, note }` (JSON `kind: "answer"`). `key` is the frontend's row key (`take_index.js` `streakUid`: `<demo path>#<player slot>#<first kill tick>#<last kill tick>`); `from`/`to` are the kill range, counted from 1. `REVIEW_EDIT` carries a range and note without an answer.
2. **The highlight row, in the project.** `studio/src/review_mode.js` hands each answer to `applyReviewAnswer` (`review_queue.js`), which maps `yes`/`maybe`/`no` to the row's `curation` field, `"Keep"`, `"Maybe"` or `"Skip"` (`take_index.js` `CURATION`; Skip also unticks the row, and Keep ticks it when "tick Yes" is on), sets `start_index`/`end_index` from the range and `notes` from the note. The row is saved in the project file (`.dodstudio`) with the rest of the highlight.
3. **The review library**, which keeps marks with no project open: `%APPDATA%\dod-studio\review_library.json` (`studio/src-tauri/src/review_library.rs`, written by `studio/src/review_library.js`). `{ "version": 1, "demos": { "<size>-<16 hex digit head hash>": { "name": "<file name>", "highlights": { "<player slot>#<first kill tick>#<last kill tick>": { "player_index", "kills", "start_index", "end_index", "steam_id"?, "target_player"?, "victims"?, "curation"?, "notes"? } } } } }`. The demo key is its size and the FNV-1a hash of its first bytes (`hl_demo_auditor` `FileKey::to_text`), so a copied or renamed demo still matches. Every mark made in Studio is written here too.

The spike's server writes the same fields as the answer line (`kind`, `demo`, `key`, `verdict`, `from`, `to`, `note`) as JSON lines to a file, but with its own `key`: Studio's row key needs the kill ticks the spike didn't carry.

## Proposed build steps

Not filed: each is written as the issue it would become.

1. **Studio serves the phone page (`area: review`).** A small HTTP server in Studio, off until the user turns on "Review on phone": the page (`phone.html` grown into a highlight list, with the engine files bundled rather than from the CDN), each highlight's demo cut on request by `xash-transcode` as a library (2.5 s for this demo; or cut ahead in the background), and the game files each one needs, read in place from the install, gzipped, and trimmed WADs. Bound to the home-network address only, never to every interface. Logs start, stop, each phone that connects and each highlight served.
2. **Marks from the phone reach the review (`area: review`).** `POST /api/mark` becomes a `ReviewEvent::Answer` given to the same handler the events pipe feeds (`review_mode.js`), with Studio's own row key, so the row's mark, range, note and the review library change exactly as for an in-game Y/M/N. With no review running, the mark goes to the open project's row, or to the review library when no project holds that demo. The phone shows which highlights are already marked (the queue's `answered` field).
3. **Pairing (`area: review`).** Studio shows a QR code holding the address and a one-time code; the phone keeps a cookie; Studio lists paired phones and can forget one. Requests from outside the home network's private ranges are refused unless away access (next) is on. Requirements the spike only partly meets: the code is one-time and leaves the address once used, codes are compared in equal time, wrong codes are limited per device, not only per address, so one device's wrong codes cannot lock another out (the spike's limit is per address), a bind to the network without pairing is refused, and a malformed request can't stop the server. Over plain `http` the cookie still travels in clear on the home network, so away access (next) goes over an encrypted link. The Windows firewall rule is Studio's to ask for, with the user's yes (a rule for Node may already exist; Studio would need its own).
4. **Away from home (`area: review`).** Tailscale: Studio binds to the Tailscale address too (100.x), and the phone opens it by its Tailscale name. The traffic goes straight between the two devices, encrypted, so the game files never sit on an outside server; `tailscale serve` also gives an `https` address, which makes the page a secure context. Away from home the download is the cost: 34 s at 20 Mbit/s today, so step 5 matters most there.
5. **Smaller and faster per highlight (`area: review`, viewer repo).** Trim WADs to the map's textures (done by hand in run J); keep game files on the phone between highlights in IndexedDB, keyed by content hash, so the second highlight on a map downloads only its demo (under 1 MB); play the next highlight with another `playdemo` in the running engine instead of reloading the page; and free each game file from the page's memory once the engine has loaded it (over 700 MB today, above).
6. **Sound and a DoD HUD (viewer repo).** Send the demo's sounds (18.9 MB here) and pick up the weapon events the transcoder drops; a minimal DoD client HUD (health, ammo) is the larger job the viewer's doc describes.

## Trying it on a real phone

The owner's step. The phone and the PC must be on the same home network; the phone needs internet too (the engine comes from the jsDelivr CDN).

1. On the PC, start the spike's server bound to the PC's home-network address (the config file names the address, the port, a pairing code and the game files; one is ready in the test folder): `node phone-server.js <config>` from the viewer's worktree.
2. On the phone, in Chrome, open `http://<PC address>:5205/?t=<code>`.
3. Wait for **Watch** to light up, tap it. Look for: the picture within about 10 s of opening, pb_ with a scoped K98 on dod_solitude2, three kills in the kill feed, smooth motion. Tap **Pause** and **Play**, turn the phone sideways, tap **Keep**: a "Saved: Keep" note appears and the PC's server window prints a `mark` line.
4. Stop the server with Ctrl+C.

If the phone can't reach the PC, Windows' firewall may be blocking Node on this network: the command to allow only this port is in the spike's results, for the owner to run.
