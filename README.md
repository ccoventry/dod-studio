# DoD Studio

Turn your **Day of Defeat 1.3** demos into highlight clips. DoD Studio finds
every kill streak in a folder of demos, lets you review them in the game, records
the ones you keep with HLAE, and renders them into finished videos. It also reads
demos for match stats and fixes how demos look when they play back.

A creative fork of [cgdangelo/dod-tools](https://github.com/cgdangelo/dod-tools).

## Download

**[Get the latest release](https://github.com/ccoventry/dod-studio/releases/latest)**:
download `DoD.Studio_<version>_x64-setup.exe` and run it. Windows 10 or 11, 64-bit.

- DoD Studio tells you when an update is out (the button beside Help) and
  installs it for you.
- Want new features before they're released? Pick the **Experimental** channel
  under Help › Check for Updates, or download it from the
  [experimental release](https://github.com/ccoventry/dod-studio/releases/tag/experimental-latest).
  It can have bugs the stable one doesn't.
- Just want stats from one demo? The **[web analyzer](https://ccoventry.github.io/dod-studio/)**
  reads a demo in your browser, with nothing to install.

### If Windows warns you

DoD Studio isn't code-signed, so Windows can't tell who made it and may warn
you. Only go past a warning if your installer came from this project's
[Releases page](https://github.com/ccoventry/dod-studio/releases).

- **"isn't commonly downloaded"** in Edge: Edge holds the installer until you
  choose. If it came from that page, choose **Keep**. If not, choose
  **Delete** and download it there.
- **"Windows protected your PC"** when you run the installer: Windows shows
  this for a program it doesn't recognize. If yours came from that page, click
  **More info**, then **Run anyway**. If not, delete it and download it there.
- **Smart App Control** (Windows 11, when it is on) can block DoD Studio, with
  no way to allow just one program. Turning it off lowers the protection for
  every program on the PC, so that choice is yours. The
  [web analyzer](https://ccoventry.github.io/dod-studio/) works either way.
- **Your antivirus** may warn about `dodstudio_goldsrc_hooks.dll`, or move it
  to quarantine. DoD Studio loads that file into the game to change how demos
  play back, and some malware loads DLLs the same way. If your installer
  came from the Releases page, you can restore the file. If you're not sure,
  leave it there: DoD Studio still starts the game, but without its in-game
  features and without its own guard against joining a server by mistake, and
  it won't capture clips until the file is back. Never
  join a server from that game ([Staying VAC-safe](#staying-vac-safe)). Take a
  warning about any other file seriously.

To check a download, compare its SHA-256 with the one under **Assets** on the
Releases page. In PowerShell:
`Get-FileHash "$HOME\Downloads\DoD.Studio_<version>_x64-setup.exe"`.
Capital or small letters and the `sha256:` in front don't matter; if anything
else differs, don't run it.
When DoD Studio updates itself it checks the project's own signature on the
download, and refuses one without it.

## What you need

- **Day of Defeat on Steam.** Pre-Anniversary and 25th Anniversary are both
  supported.
- **A movie copy of your `dod` folder** is recommended. It keeps your
  movie configs, models and sounds away from the game you play online. Setup's
  **Make a movie copy...** button makes one for you; copying the whole
  Half-Life folder by hand works too.
- **[HLAE](https://www.advancedfx.org/)**, which captures the game. Required.
- **[FFmpeg](https://ffmpeg.org/)** for video capture and for rendering clips.
  Optional, but you'll want it.

On first launch, a **Setup** window walks you through each one. The Capture
page keeps a checklist until the required items are set.

## What it does

- **Find highlights:** scan a folder (or a whole drive) of POV and HLTV demos.
  Every kill streak becomes a row you can tick, note and trim.
- **Review them in the game:** play every highlight and answer Yes, Maybe or
  No before you capture. Long walks between kills fast-forward.
- **Capture in one batch:** DoD Studio drives the game and HLAE, jumps between
  clips, and records each one, while the game stays behind your other windows.
- **Render:** turn the recorded takes into finished clips with FFmpeg, or have
  each batch finish them on its own, named from your own template.
- **Make clips look right:** an in-game DoD Studio window, spectating that looks
  like POV (gun animations, gunshots, crosshair, scope), a bigger kill feed
  with sharper icons, and switches that hide the scoreboard, spectator bars,
  command and voice menus, the red head-hit screen and more. Command profiles
  such as **Clean clips** set them in one go.
- **HD textures:** AI-upscaled map textures, models, sprites, HUD icons and
  skies, built from the HD Textures page.
- **Players:** give each player their own spray and crosshair in your clips.
- **Demo tools:** a match analyzer (scoreboard, kills on the map, flags, chat,
  rounds), and **Repair** and **Split** for demos that are damaged or span
  several maps. An auditor that renames demos and finds duplicates across every
  drive is still being tested, so its tab is greyed out in released versions.

The full list for each release is on the
[Releases page](https://github.com/ccoventry/dod-studio/releases), and every
in-game `ds_*` console command is in
[`docs/dodstudio_commands.md`](docs/dodstudio_commands.md).

## Staying VAC-safe

DoD Studio loads HLAE and its own hook DLL into the game and patches it in
memory, which is exactly what VAC looks for. So:

- **Only play demos in a game DoD Studio started.** Never join a game server
  from it. If HLAE asks "You are about to connect to a server", answer No,
  unless it's an HLTV proxy you chose to watch. DoD Studio's hook DLL refuses
  `connect` itself while it is loaded, except to an HLTV proxy that says VAC
  is off.
- **Never load the hook DLL by hand** (with HLAE or any injector) into a game
  you then play online with.
- **To play online, start Day of Defeat from Steam, without DoD Studio.** A
  movie copy of your `dod` folder (or of the whole Half-Life folder) is
  recommended but never required: it keeps your movie configs, models, sprites
  and sounds out of the game you play online. It protects those files, not your account.

Every launch route and what protects it: [`docs/vac_safety.md`](docs/vac_safety.md).

## Use at your own risk

DoD Studio plays demos in a game it started itself and never joins a server on
its own. It starts that game with HLAE's connect warning and the hook DLL's own
connect refusal in place, which lets through only an HLTV proxy that says VAC
is off. What DoD Studio itself uses the internet for is under
[Privacy](#privacy). As Valve describes VAC, it acts when a game connects to a
VAC-secured server, so a game that never joins one has nothing to be banned
for. Valve publishes that rule, not what VAC checks or when it bans, so nobody
can promise that a given tool is safe, and what happens once you connect from a
game with the DLL loaded, or load it into the game you play online with, is
outside this project's control.

The same goes for your files. The app reads demos and never moves or deletes
one unless you asked it to and it said so first. That is best effort, not a
guarantee: software has bugs. Back up demos you care about before pointing any
tool at them, this one included.

You use DoD Studio at your own risk. A lost demo or a banned account is yours
to carry, not the project's. The MIT licence says the same in its own words:
the software is provided as is, without warranty of any kind.

Valve's own pages are the authority on VAC, not this README. The addresses are
written out so you can see where each one goes before you click, or type it
into your browser yourself:

- Valve Anti-Cheat (VAC) System, on Steam Support: what VAC is, when a ban
  applies, and that bans are permanent.
  <https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74>
- Steam Subscriber Agreement: the rules of the account itself.
  <https://store.steampowered.com/subscriber_agreement/>

Read them before you decide what to run.

## Privacy

DoD Studio has no accounts, no ads and no usage tracking, and it never uploads
your demos, clips or settings files. It uses the internet for these things only:

- **Updates.** When it starts, and every few hours while it is open, it asks
  GitHub whether a new version is out. What's new reads the release notes there
  too. To stop both, untick **Automatically Check on Startup** under
  Help › Check for Updates.
- **HLAE's newest version.** Once a day at most, it asks GitHub which HLAE is
  the newest, so that Setup can tell you if yours is older. The request says
  nothing about you, your PC or your HLAE, and DoD Studio never downloads or
  updates HLAE itself. To stop it, untick **Look for a Newer HLAE** under
  Help › Check for Updates.
- **Downloads you ask for.** An update comes from GitHub, a missing map or its
  textures from KTP's map server, and the HD Textures tools from GitHub and
  Python's own sites.
- **Links and servers you pick.** A link opens in your browser. If you try to
  join a server from the game, DoD Studio first asks that server whether it is
  an HLTV proxy.
- **Reports you send**, and only those.

Every site or server it reaches sees your internet address, as any website does.

### What a report holds

You write a report under **Help › Report a problem / Suggest something**. After
a crash DoD Studio asks if you want to report it, and you can turn that off.
Nothing is sent until you press **Send now**, and **See what is in it** opens
its text and logs before that.

- **What goes:** what you wrote, the versions of DoD Studio, the game, HLAE and
  Windows, and the logs you leave ticked. After a crash, also where in the
  program it happened. Your Discord name goes only if you type it in for a
  reply.
- **In the logs:** what DoD Studio and the game did today and yesterday, with
  demo, map and player names.
- **The game's console log:** what the console showed in the last game DoD Studio
  started, with any chat and server addresses in it. It is ticked for you only
  when the problem was in the game or in a capture. Games started outside DoD
  Studio, such as from Steam, are left out.
- **Taken out of the logs first:** your Windows user name, your PC name, email
  addresses, sign-in tokens and folder paths (`D:\Videos\Match 1\a.mp4` becomes
  `a.mp4`). It can miss one now and then, so look before you send.
- **Passwords:** DoD Studio doesn't write your passwords to its logs. The game's
  console can show one, like after `rcon_password` or in chat, and it is hidden
  where DoD Studio recognizes it. One written another way can stay, so look
  before you send.
- **Crash dumps:** a copy of the program's memory. DoD Studio hides your Windows
  user name, your PC name, email addresses, passwords and sign-in tokens where it
  recognizes them, but a dump can hold anything that was in memory. A dump is
  never ticked for you. Tick one only when asked.
- **Where it goes:** through a small relay at Cloudflare to a private project at
  [Sentry](https://sentry.io), a service for collecting reports. Only the people
  who work on DoD Studio can read it there. Your internet address is not kept
  with it.
- **For how long:** at most 90 days, then Sentry deletes it. To have a report
  deleted sooner, ask in a
  [GitHub issue](https://github.com/ccoventry/dod-studio/issues) with its report
  ID and nothing else from it, since anyone can read the issue. DoD Studio shows
  the ID when the report is sent and writes it in its activity log.

A report that can't be sent waits on your PC, and DoD Studio tries again each
time it starts. After two weeks it gets one last try and is then deleted. If you
no longer want it sent, delete it in the report window before you close DoD
Studio.

**Save report…** sends nothing. It saves a `.zip` on your PC for you to pass on
yourself. The same things are taken out of its logs, but the folder paths stay
in. If you attach it to a GitHub issue, anyone can download it. **Open a GitHub
issue** opens GitHub's page in your browser with what you wrote and the versions
filled in. It is posted only when you press Submit there.

## Documentation

- [Use at your own risk](#use-at-your-own-risk): what can go wrong, and who
  carries it.
- [Privacy](#privacy): what DoD Studio uses the internet for, and what a report
  you send holds.
- [`docs/vac_safety.md`](docs/vac_safety.md): every way the game gets started,
  and what keeps each one away from VAC-secured servers.
- [`docs/features.md`](docs/features.md): what the app does, page by page.
- [`docs/dodstudio_commands.md`](docs/dodstudio_commands.md): every in-game
  `ds_*` console command and setting, with its default.
- [Wiki](https://github.com/ccoventry/dod-studio/wiki): a page for each
  in-game command and setting, in sections, with a line to copy.
- [Releases](https://github.com/ccoventry/dod-studio/releases): what changed in
  each version.

For developers:

- [`docs/README.md`](docs/README.md): the index of engineering notes
  (architecture, GoldSrc and DoD engine quirks, HLAE protocols, releases).
  Retired plans are in [`docs/archive/`](docs/archive/).
- [`goldsrc-hooks/README.md`](goldsrc-hooks/README.md): the in-game DLL, what
  each module does, and how to build and test it.
- [`CLAUDE.md`](CLAUDE.md): the repository's rules (branch and PR names, CI,
  engine quirks).
- One README per part: [`native/`](native/README.md),
  [`native/examples/`](native/examples/README.md),
  [`analysis/examples/`](analysis/examples/README.md),
  [`studio/`](studio/README.md), [`studio/tests/e2e/`](studio/tests/e2e/README.md),
  [`web-analyzer/`](web-analyzer/README.md), [`dem-patch/`](dem-patch/README.md),
  [`test-fixtures/`](test-fixtures/README.md), [`blender/`](blender/README.md),
  [`relay/`](relay/README.md) and
  [`goldsrc-hooks/tools/hd/`](goldsrc-hooks/tools/hd/README.md).
- Bugs and planned work are in
  [GitHub Issues](https://github.com/ccoventry/dod-studio/issues).

---

## For developers

The rest of this page is about the code.

### Component status

The parts of this repository are at different levels of maturity. Read this
before judging the codebase by whichever part you happen to open.

| Area | Status | Notes |
| --- | --- | --- |
| `dod/` — DoD 1.3 message parsers | **Stable** | Hand-written parsers for the mod's user messages. No public library covers this layer. |
| `analysis/` — match analytics | **Stable** | Players, scoreboard, kills, rounds, chat, survival times, highlights. Validated across 624 demos; derived kill counts reconcile exactly with the game server's own frag counter for ~75% of players and within one kill for ~90%. |
| `dem-patch/` — demo reader/writer | **Stable** | Vendored fork of the [`dem`](https://github.com/khanghugo/dem) crate. See *Why the fork* below. |
| `hl-demo-auditor/` — duplicate finder | **Stable** | Small, self-contained. The app's Demo Auditor builds on it; released versions have that page switched off while it is being tested. |
| `native/` — capture engine & patcher | **Active development** | Capture planning, batch scheduling, take management and FFmpeg. Changes often. |
| `goldsrc-hooks/` — in-game DLL | **Active development** | The `ds_*` console surface, HLTV fixes, HUD control and HD textures, on both engine builds. See its [README](goldsrc-hooks/README.md). |
| `studio/` — Tauri desktop app | **Released, changing fast** | Ships as DoD Studio. Expect new features and UI changes between releases. |
| `web-analyzer/` — browser demo viewer | **Active development** | `analysis/` compiled to wasm, deployed to GitHub Pages on every push to `main`. |

If you are here to look at demo parsing or stats extraction, `dod/` and
`analysis/` are the parts to read, and they are the parts you can rely on.

### Workspace layout

    dod/              nom-based parsers for DoD 1.3 network messages (no I/O)
    analysis/         match analytics built on top of dod/
    dem-patch/        vendored + patched `dem` crate (GoldSrc demo read/write)
    native/           capture engine, demo patcher, take management, FFmpeg
    hl-demo-auditor/  duplicate-demo detector and lost-frames check (--integrity)
    benchmark/        parsing/patching performance harness
    goldsrc-hooks/    32-bit DLL injected into hl.exe: HLTV fixes, HUD control, HD textures
    studio/           Tauri v2 + Vite frontend
    web-analyzer/     analysis/ compiled to wasm, browser-based demo viewer
    relay/            Cloudflare Worker that passes a sent report on to Sentry
    blender/          scripts that rebuild an HLAE .agr take in Blender (the Blender page runs them)
    test-fixtures/    the real demo and data files CI's tests read

### Quick start

Compare the first frames of two demos, a primer and a chain (a dev probe; it takes
both demos on the command line and exits with a usage line otherwise):

    cargo run -p analysis --bin parse_demo -- primer.dem chain.dem

Check demos for silently lost frames, one line each, non-zero exit if any is
broken (#41; see `docs/goldsrc_demo_salvage.md`):

    cargo run --release -p hl-demo-auditor -- --integrity path/to/demo-or-folder

Desktop app:

    cd studio
    npm install
    npm run tauri dev

Tests:

    cargo test --workspace

Contributing: [`CLAUDE.md`](CLAUDE.md) holds the repository's rules (branch
and PR names, CI, engine quirks). Every pull request targets `dev`.

### Localization keys

Tokens are stored **bare** — lowercase, no `#`. The `#` is a lookup-time sigil
meaning "resolve this as a token", not part of the name, which is Valve's own
convention: every shipped game file stores keys without it. `translate_key`
normalizes on both insert and lookup, so a file written either way resolves.

### Why the fork of `dem`

`dem-patch/` is `dem` v0.2.3 with the parse path hardened. Upstream resolves
delta-decoder tables with `.unwrap()` in seven files; when a demo does not carry
the expected delta-description table, that is a **panic rather than a parse
error**, which kills the whole process mid-batch. The fork falls back to the
library's built-in initial delta table where one exists and returns a graceful
parse failure otherwise. As of upstream v0.3.0 all 29 of those call sites are
still present, so the patch is still required.

The write path is hardened the same way (#1510): re-encoding a frame whose
deltas do not fit the demo's own delta tables (a field the table lacks or
describes twice, a value narrower than its type, an unwritable width) returns a
`dem::write_error::WriteError` naming the frame, table and field, where upstream
unwrapped. `Demo::write_to_bytes` and the cancellable writers return a `Result`
for it, and a field whose name is not UTF-8 is written back by its parse-time
key.

## Licensing

This project is MIT (see `LICENSE`), which carries two copyright lines.
Charles D'Angelo's is from [cgdangelo/dod-tools](https://github.com/cgdangelo/dod-tools),
which this is a fork of — MIT requires that notice be retained, so it stays.
The second covers the work done here since the fork.

One directory is **not** MIT: **`dem-patch/` is LGPL-3.0**. It is a vendored
fork of upstream [`dem`](https://github.com/khanghugo/dem) and keeps upstream's
terms; `dem-patch/LICENSE` is the authority for that directory.

Because `dem-patch/` is linked into every binary this workspace builds, anyone
redistributing those binaries is redistributing LGPL-3.0 code and takes on that
licence's obligations for the library portion -- principally the requirement
that recipients be able to relink against a modified version of it. The MIT
licence at the repository root does not override that, and is not intended to
suggest otherwise.

Local modifications to `dem-patch/` are described under *Why the fork of `dem`*
above and are themselves LGPL-3.0, being changes to an LGPL work.
