# Staying VAC-safe

DoD Studio changes the game while it runs. HLAE's `AfxHookGoldSrc.dll` and DoD
Studio's own `dodstudio_goldsrc_hooks.dll` are loaded into `hl.exe` and patch
`hw.dll` and `client.dll` in memory (detours and byte patches). Nothing is
changed on disk, but modified game code in a running `hl.exe` is what VAC looks
for. **Joining a VAC-secured server from a game DoD Studio started, or from any
game with either DLL loaded, is a ban risk.**

This page is the audit behind issue #373: every way the game gets started or
injected, what protects each one, and what is still open. It doesn't try to
say whether any particular action would or wouldn't get an account banned. The
rules below are deliberately cautious.

The game DoD Studio starts plays demos and never joins a server on its own, and
as Valve describes VAC, it acts when a game connects to a VAC-secured server.
Valve publishes that rule, not what VAC checks or when it bans, so everything
here is best effort, and what happens once you connect from a game with the DLL
loaded is outside the project's control. You use DoD Studio at your own risk: a
banned account is yours to carry, not the project's (the README's "Use at your
own risk" section, and the MIT licence's no-warranty clause). Valve's own page
is the authority, Valve Anti-Cheat (VAC) System on Steam Support:
<https://help.steampowered.com/en/faqs/view/571A-97DA-70E9-FF74>

## The rules

1. **Only play demos in a game DoD Studio started.** Never join a game server
   from it, not even a friend's or an insecure one. The one exception is
   watching through an HLTV proxy, which the hook DLL checks and allows (see
   below). If HLAE's "You are about to connect to a server" warning appears
   for anything else, answer **No**. To play online, close the game and start
   Day of Defeat from Steam, without DoD Studio.
2. **Never load the hook DLL by hand into a game you then play online with.**
   An injector of your own, into a running game, skips every safeguard DoD
   Studio has (below).

**Recommended, not required: a separate copy of the `dod` folder for movies.**
Setup's **Make a movie copy...** button copies the `dod` folder in
`steamapps\common\Half-Life` to a new one (for example `dod_movies`) and picks
it as the Game Folder. By hand, copy the `dod` folder the same way, or copy the
whole `Half-Life` folder to a new folder (for example `Half-Life - Movies`) and
point DoD Studio at that copy's `hl.exe`. Either keeps movie-only edits (configs, models, sprites, sounds, `.res` files) out
of the game you play online. It is not a VAC safeguard: what matters is what is
loaded into the game when it joins a server, whichever folder it runs from.

## Every way the game is started

| Route | What starts `hl.exe` | What loads into it | Protection today |
| --- | --- | --- | --- |
| Capture batch | `capture_engine` → `PatcherConfig::build_hlae_process` | HLAE's hook, plus ours if found | the hook DLL's connect refusal (when ours is found); HLAE's connect warning; `-insecure` |
| Launch Preview | `launch_demo_preview` → `build_hlae_process` | same | same |
| Launch Game | `launch_standalone_game` → `build_hlae_process` | same | same. This one opens at the main menu with no demo, so the server browser is one click away |
| HLAE's launch line (manual testing, `goldsrc-hooks/README.md`) | the user, through HLAE's `-customLoader` | HLAE's hook plus ours, both given as `-hookDllPath` | the hook DLL's connect refusal; HLAE's connect warning; `-insecure` if the user puts it on the line, as the README's example does |

Every DoD Studio launch goes through the one function,
`native/src/patch/types.rs`'s `build_hlae_process`. It always starts the game
through HLAE's `-customLoader` with `AfxHookGoldSrc.dll` as the first hook DLL,
and adds `-insecure` to the game's command line. Nothing else in the app starts
or injects into `hl.exe`. (The other `Command::new` calls start FFmpeg, OBS,
Explorer and `taskkill`.)

### HLAE's connect warning

`AfxHookGoldSrc.dll` hooks the engine's `connect` command. Before a connection
goes through, it shows:

> WARNING: You are about to connect to a server. It is strongly recommended to
> NOT connect to any server while HLAE is running! ... Do you want to continue
> connecting?

Answering No aborts the connection and closes the game. (Strings read from
`AfxHookGoldSrc.dll`, HLAE Latest, 2026-09-24.) The server browser, `retry` and
a `+connect` on the launch line are expected to run `connect` too, and so get
the warning, but that hasn't been tested.

Two limits:

- **It is a question, not a stop.** Yes connects.
- **It can fail quietly.** The DLL also contains
  `HLAE warning: Failed hooking connect`. If that hook doesn't install (a
  different engine build, say), there is no warning at all, and nothing in
  DoD Studio would notice.

### `-insecure`

The pre-Anniversary `hw.dll` checks for `-insecure` and has the messages
`VAC secure mode disabled.` and `You are running software that is not
compatible with Secure servers.` What exactly it blocks when the game tries to
join a secure server as a client hasn't been tested, so treat it as a second
line of defence, not a guarantee.

### No injector ships with the hook DLL (#784)

The DLL is loaded only through DoD Studio or HLAE's custom loader
(`-customLoader -hookDllPath`), which both load it before `hl.exe` runs its
first instruction. Loaded into a game that is already running, it is too late:
`client.dll`'s `Initialize` has already run, so the DLL installs nothing, its
connect refusal (below) included (checked on both builds, #784). That game
would have our code loaded, no HLAE warning and no protection at all, so the
repo builds no tool that does it. `goldsrc-hooks/README.md` gives HLAE's
launch line as the way to load the DLL without DoD Studio.

## The hook DLL refuses to join a server, except an HLTV proxy (#451)

Built from option 1 of the proposals below (decided in the 2026-09-28 review,
D2). While `dodstudio_goldsrc_hooks.dll` is loaded it wraps the engine's own
`connect`, `listen`, `retry` and `reconnect` commands, through the SDK's
command-list functions (no per-build address, both builds), and refuses to
join anything but an HLTV proxy. The console says why, and the hook log gets a
`connect_guard: refused ...` line. It is a stop, not a question, and it doesn't
depend on HLAE's hook.

**HLTV proxies can be joined** (the user's call, 2026-10-05: watching a match
through HLTV is the one online use wanted with the DLL loaded). Before a
`connect <address>` or `listen <address>` goes through, the DLL sends the
address the standard server-info query (`A2S_INFO`) off the game thread, for up
to 2 seconds. It joins only when the answer says **both** "HLTV proxy" (server
type `p`) **and** "VAC off". A game server, a proxy that reports VAC on, an
address that doesn't answer, or one with anything but plain `host:port`
characters is refused, with the reason in the console. Text typed after the
address (`connect <address> password x`) is left out: the DLL asks the address
alone and joins that address alone. A number after an address with no port
(`connect <address> 27020`) is refused, since it is most likely the port with a
space where its colon belongs. HLAE still asks "You are
about to connect to a server" on top of that; answer Yes for the proxy.

Read from both builds of `proxy.dll`: the proxy answers the query with type `p`
and writes its VAC byte as a constant 0, so today every HLTV proxy passes and
the VAC check is there in case a proxy ever reports otherwise. A proxy that
isn't relaying a game answers nothing, so it can't be joined.

Read from both `hw.dll`s: every way the game joins a server ends in the
`connect` command. `retry` queues `connect <last server>` (or `listen`), and
so do a server's redirect and a Steam join request; the server browser's Join
button queues `connect <address>` (`ServerBrowser.dll`). So refusing `connect`
covers the server browser too, though that hasn't been tried live.

What is still allowed:

- **`connect local`**, which is how `map` joins the game's own listen server.
  No one else can be on it.
- **`retry`**, always: it only queues `connect` or `listen` for the last
  address, and that is checked like any other.
- **`reconnect` after `connect local` or an HLTV proxy.** A `changelevel` on
  your own map sends `reconnect`.
- **`reconnect` while a demo plays.** There it joins nothing, so it is left as
  the engine has it.

**The engine can't restart itself either** (#2354): a change of video mode ends
in `_restart`, which starts the engine again inside the same `hl.exe`. On the
pre-Anniversary build that game came back with none of our commands, so most
likely without this refusal, while both DLLs were still loaded.
`src/restart_guard.rs` makes `_restart` do nothing and says what to do instead.

Limits:

- A `+connect` on the game's launch line runs before the DLL has wrapped
  anything. DoD Studio never puts one there.
- If the DLL can't find `connect` in the engine's command list, nothing is
  refused, and it says so in the console and the log.
- The same goes for `_restart`: not found, the engine still restarts, and the
  console and the log say to start the game again yourself after a change of
  video mode.
- `GOLDSRC_HOOKS_ALLOW_CONNECT=1`, set before the game starts, turns it off,
  for someone who knowingly tests on their own server. The log says so.

## Warnings added (#373)

- **README.md** points here, under "Staying VAC-safe".
- **Setup, first step:** a line at the top, whatever is picked: don't join a
  game server from a game DoD Studio started. Setup opens by itself on a new
  install, before the first launch of the game.
- **Configuration → Paths:** a warning under *Half-Life Executable* when the
  chosen `hl.exe` is in Steam's own `steamapps\common\Half-Life` folder and the
  Game Folder is `dod` (or blank, which means `dod`), normally the pair people
  play online with. Another Game Folder beside it, such as `dod_movies`, shows
  no warning.
- **`goldsrc-hooks/README.md`, manual testing:** never load the DLL into a
  game you play online with, and load it only through HLAE's launch line.
- **`goldsrc-hooks/tools/hd/README.md`:** the HD images are plain files, but
  the hook that loads them is the ban risk, so only use them in a game DoD
  Studio started.

## Proposed: a hard stop

These change behaviour, so they were for review before anyone built them.
Option 1 is built (see above); 2 to 4 are not.

1. **The hook DLL refuses `connect`.** Built in #451.
2. **The hook DLL only activates when DoD Studio started the game.**
   `build_hlae_process` would set an environment variable (say
   `DODSTUDIO_LAUNCHED=1`) and the DLL would install nothing without it. This
   stops the DLL from ever acting in a session DoD Studio didn't start. Manual
   testing through HLAE's launch line would then need that variable set before
   starting HLAE, the same way its other variables already are.
3. **Refuse to launch Steam's own install.** Turn the Configuration warning
   into a block that needs a one-time "I understand" to get past. Stronger,
   but it would also stop someone who knowingly keeps only one install for
   demo work and never plays online.
4. **A one-time notice on first launch** explaining the separate-copy rule,
   stored in settings once acknowledged. Setup's first step now says not to
   join a server (above), but nothing there is acknowledged or stored.
