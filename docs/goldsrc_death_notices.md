# DoD 1.3 death notices: raising the line count, and the rest of `mirv_deathmsg`

> **Status 2026-09-16 — implemented and live-tested.**
> Lives in `goldsrc-hooks/src/deathmsg.rs`, on `dev`. One console command,
> `ds_hud_deathmsg`, with four subcommands (`max`, `offset`, `block`, `fake`)
> plus `players`. §5 is a dated session log of the 2026-09-16 measurements.
> `font` (§6, #562), `scale` (§7, #728) and `layout` (§8, #1022) came later,
> in `deathmsg/`.

DoD shows four death notices at once and no console variable changes that.
`hud_deathnotice_time` (default 6) changes how long each one *lives*, which is
how you get more of them on screen at once today — but four is the ceiling, and
it is compiled in.

HLAE solves this for other mods with `mirv_deathmsg`. It does not solve it for
DoD, and cannot be made to: §1 explains why. §§2–4 are the DoD implementation.

---

## 1. HLAE's `mirv_deathmsg` is `cstrike` and `tfc` only

Not a configuration gap — the mod list is compiled into HLAE's pattern
database. `AfxHookGoldSrc.dll` carries exactly these, and their `tfc_` twins:

```
cstrike_CHudDeathNotice_Draw          cstrike_rgDeathNoticeList
cstrike_CHudDeathNotice_Draw_YRes     cstrike_MsgFunc_DeathMsg
cstrike_CHudDeathNotice_Draw_YRes_DSZ cstrike_CHudDeathNotice_MsgFunc_DeathMsg
```

There is no `dod_` entry. The changelog agrees: the feature shipped as
`mirv_cstrike_deathmsg` and was later generalised "to support TFC now", with
`mirv_cstrike_deathmsg` left as an alias. DoD was never added.

The subcommands are `max <value>`, `offset default|<value>`,
`block [!]<id>...` and `fake <attackerId> <victimId> <0|1> <weaponString>`.

## 2. What DoD's `client.dll` actually has

The stock Half-Life SDK death-notice code, unchanged:

```c
#define MAX_DEATHNOTICES 4
struct DeathNoticeItem {      // 156 bytes
    char  szKiller[64];       // +0x00
    char  szVictim[64];       // +0x40
    int   iId;                // +0x80   sprite index; 0 == empty slot
    int   iSuicide;           // +0x84
    int   iTeamKill;          // +0x88
    int   iNonPlayerKill;     // +0x8c
    float flDisplayTime;      // +0x90
    float *KillerColor;       // +0x94
    float *VictimColor;       // +0x98
};
static DeathNoticeItem rgDeathNoticeList[MAX_DEATHNOTICES + 1];
```

`InitHUDData` gives the array away without needing a single field identified:

```asm
; +0x2ae50  CHudDeathNotice::InitHUDData
mov ecx, 0xc3           ; 195 dwords = 780 bytes
xor eax, eax
mov edi, 0x1a765d8      ; rgDeathNoticeList
rep stosd
```

780 = 5 × 156, which is `MAX_DEATHNOTICES + 1` slots of the struct above. The
field offsets then fall out of where the code indexes it.

Four functions touch it, at these RVAs (`ImageBase` 0x1900000):

| RVA | function |
| --- | --- |
| `0x2ae10` | `Init` — `HOOK_MESSAGE(DeathMsg)`, `CVAR_CREATE("hud_deathnotice_time","6",0)` |
| `0x2ae50` | `InitHUDData` — the `rep stosd` above |
| `0x2ae90` | `Draw` |
| `0x2b1a0` | `MsgFunc_DeathMsg` (thunk at `0x2ad70` supplies `this`) |

**Subject:** `dod/cl_dlls/client.dll`, 977,816 bytes — byte-identical across the
stock, pre-Anniversary and post-Anniversary installs, so one set of offsets
covers all three.

### DoD's `DeathMsg` payload is not CS's

Three bytes: **killer index, victim index, weapon index**. The weapon is an
index 1..=43 into a table of `d_*` sprite names at `0x19c3418` (stride 32),
bounds-checked with `test eax,eax; jle` and `cmp eax,0x2c; jge`, falling back to
`d_world`. CS reads a weapon *string* and carries a headshot flag; DoD has
neither. So HLAE's `<0|1>` argument has no DoD equivalent, and `fake` takes a
weapon name or index in its place.

## 3. Two mechanisms, not one

### `block` and `fake` need no code patching

Because of how the engine installs user-message handlers. `pfnHookUserMsg`
(`hw.dll` `0x1d1a830`) does **not** overwrite an existing entry:

```c
// gClientUserMsgs at 0x1e6d27c; records are 32 bytes:
//   +0x00 iMsg  +0x04 iSize  +0x08 szName[16]  +0x18 next  +0x1c pfn
int HookUserMsg(char *name, pfnUserMsgHook pfn) {
    for (rec = gClientUserMsgs; rec; rec = rec->next)
        if (!stricmp(name, rec->szName)) {
            match = rec;
            if (rec->pfn == pfn) return rec->pfn;   // already ours: no-op
        }
    fresh = malloc(0x20);
    if (match) memcpy(fresh, match, 0x20);          // carries iMsg and iSize
    else       strncpy(fresh->szName, name, 15);
    fresh->pfn  = pfn;
    fresh->next = gClientUserMsgs;
    gClientUserMsgs = fresh;                        // prepend
    return 0;
}
```

and the by-number dispatcher (`0x1d1a660`) walks from the head and **stops at
the first match**. So the most recent hook wins, `client.dll`'s own handler
stays reachable by calling its thunk directly, and re-hooking is idempotent —
the `rec->pfn == pfn` early-out means calling it every frame allocates nothing.

That last part is load-bearing rather than incidental: the engine frees the
entire message list on disconnect (`0x1d1a8c0`), and `client.dll` re-hooks its
own handler on the next connect. Re-prepending once a frame is what survives a
map change.

### `max` and `offset` need patching, and `max` needs the array moved

The array is five slots and **there is no slack after it** — live data is
referenced at array-end + 0. So it cannot grow in place.

Relocating it is a closed problem, and that is a measured claim, not an
assumption: scanning the *entire image* for dwords landing inside the array
finds exactly **34**, all in `.text`, all inside those four functions. Nothing
in `.data`, no vtable, no saved pointer. All 34 carry base relocations, which is
why `deathmsg.rs` records RVAs and rebases them through the live module handle
rather than using literals — `client.dll` does not opt into ASLR, but a base
conflict still relocates it.

The full patch is 42 operands. **Every address in `deathmsg.rs` is the address
of the encoded operand, not of the instruction containing it** — the two differ
by 1, 2 or 4 bytes depending on the encoding, and getting that wrong reads a
plausible-looking number and writes into the middle of an instruction:

| what | instruction | operand | stock |
| --- | --- | --- | --- |
| 33 array references | various | various | `&rgDeathNoticeList + field` |
| scan sentinel `3d` `cmp eax, &list[MAX].iId` | `0x2b23c` | `0x2b23d` | `array + 0x2f0` |
| `InitHUDData: b9` `mov ecx, (MAX+1)*156/4` | `0x2ae51` | `0x2ae52` | `0xc3` |
| `Draw: b9` `mov ecx, MAX*156` | `0x2af5f` | `0x2af60` | `0x270` |
| `Draw: 83 f8` `cmp eax, MAX` | `0x2b173` | `0x2b175` | `4` (imm8) |
| `MsgFunc: 83 ff` `cmp edi, MAX` | `0x2b243` | `0x2b245` | `4` (imm8) |
| `MsgFunc: 68` `push MAX*156` | `0x2b248` | `0x2b249` | `0x270` |
| `MsgFunc: bf` `mov edi, MAX-1` | `0x2b25f` | `0x2b260` | `3` |
| `Draw: c7 44 24 04` `mov [esp+4], 20` | `0x2aef0` | `0x2aef4` | `20` |
| `Draw: 83 c0` `add eax, 20` | `0x2af19` | `0x2af1b` | `20` (imm8) |

The sentinel is held apart from the other 33 because its value depends on the
line count, not just the base.

The last eight rows shipped in the first version as *instruction* addresses,
which the Rust code then read as operand addresses. `verify_stock` caught it in
game and refused to patch anything — `count at +0x2ae51 reads 0xc3b9, expected
0xc3`, which is the `b9` opcode byte read as part of the dword. Neither the unit
tests nor the first version of the verifier caught it: the tests only check the
arithmetic, and the verifier hardcoded its own `+1`/`+2` offsets instead of
checking the ones Rust uses. That gap is now closed — see below.

**The ceiling is 127**, set by the two `cmp r32, imm8` loop bounds. Widening
those instructions would overwrite the ones after them.

### Provenance of the HLAE comparison

What follows was derived by **observing `AfxHookGoldSrc.dll`'s compiled code** —
not from HLAE's source. No HLAE source was read, copied or adapted, and none of
it is present in this repository.

Worth stating plainly, because the rest of this document disassembles a *game*
binary and this is a different thing: `AfxHookGoldSrc.dll` is **HLAE's own work
product**, written by the advancedfx project. Reading it to learn how another
tool author solved a problem is not the same act as reading `client.dll`, even
where the copyright analysis lands in the same place. The conclusions below are
offered as credit rather than as a silent borrowing, which is also why HLAE is
named in `scan.rs` and `detour.rs` rather than only here.

What was taken from HLAE is a *technique* (detour a signature-scanned span) and a
*convention* (the `??` spelling of a byte pattern, kept identical so a signature
could move between the projects). The technique is a decades-old one, not
HLAE's invention; the convention is a notation. Everything specific here is our
own: `Y_PATTERN` was derived from DoD's `client.dll`, which HLAE has no patterns
for at all, and the stub steals different instructions from a different function.

Short excerpts of HLAE's disassembly and its pattern-key names appear above as
factual description of what the machine code does, for interoperability.

That keeps this the same line the project already draws elsewhere — see
`docs/` on the vendored `dem-patch` fork and the coldemoplayer reference:
**ideas yes, code no.** Two things would change the position and should be
checked before either happens:

- **Reading HLAE's source** — e.g. lifting its pattern database or its hooking
  framework rather than re-deriving equivalents. Then `advancedfx`'s licence
  governs. That licence is **not simply MIT**, despite what the main repository
  says at a glance: `github.com/advancedfx/advancedfx` states that it holds the
  parts of the project that are under MIT, that a *sub-module* holds proprietary
  code not moved under MIT, and that the licence **does not apply to
  sub-modules**. A separate `advancedfx/advancedfx-prop` repository exists.

  So the question is not "is HLAE MIT" but **which side of that split
  `AfxHookGoldSrc` falls on**, and that is unresolved here. Establish it before
  reading any HLAE source. Note the shipped install is no help: its
  `readme.txt` points at `./LICENSES/advancedfx/LICENSE`, a file the folder does
  not contain, and `./LICENSES/advancedfx/` holds only a third-party manifest.
- **Contributing upstream.** A patch sent to HLAE is licensed on *their* terms,
  not this repository's — and per the split above, *which* terms depends on
  which part of the project it lands in. A deliberate choice to make when the
  time comes, not a consequence of having written the code here first.

### How HLAE does the same job, and how this differs

Worth recording, because the two approaches differ in kind rather than detail.
Read out of `AfxHookGoldSrc.dll`.

HLAE does not hardcode addresses. It **signature-scans** the loaded module for
each thing it needs, from a pattern database keyed by names like
`cstrike_CHudDeathNotice_Draw_YRes`. The CS pattern for the y site is:

```
8B 6E 18 8B 54 24 38 0F AF EB       mov ebp,[esi+0x18] / mov edx,[esp+0x38] / imul ebp,ebx
```

It stores both the matched **address** and its **size** — that is what the
`_DSZ` half of each pair is, computed as `end - start` right after the scan:

```asm
0x1001c5c4  sub  eax, ecx
0x1001c5c6  mov  [YRes], ecx        ; where
0x1001c5cd  mov  [YRes_DSZ], eax    ; how many bytes
```

Then it **detours** that whole region to a replacement stub, which reproduces
the original instructions but substitutes the y from a global when an override
is active, and jumps back to `address + size`:

```asm
0x100100a0  mov  ebp, [esi+0x18]        ; the original first instruction
0x100100a3  mov  dl, [g_bOffsetActive]
0x100100ab  je   +0x100100b5
0x100100ad  mov  edx, [g_iOffset]       ; the override
0x100100b3  jmp  +0x100100b9
0x100100b5  mov  edx, [esp+0x38]        ; else what the game computed
0x100100b9  imul ebp, [g_scale]
0x100100c0  jmp  [YRes + YRes_DSZ]      ; back into Draw
```

|  | HLAE | here |
| --- | --- | --- |
| finding the site | runtime signature scan | fixed RVAs, checked against the shipped bytes |
| applying it | code detour to a stub | rewrite the immediate in place |
| the value | a global the stub reads each frame | baked into the instruction |
| what it sets | the **final y**, overriding whatever branch produced it | one operand, inheriting the surrounding arithmetic |
| range | whatever a register holds | −128..127, from the `imm8` site |
| `default` | clear a flag; the stub defers to the game | write the shipped immediate back |

The consequential difference is the fourth row. HLAE replaces the *result*, so
its offset is an absolute y and behaves the same whichever branch ran. Patching
an immediate inherits its context — which is why `offset` here means an absolute
y on one path and an addend on top of ~95 on another, and why the spectator-mode-2
path cannot be reached at all. Moving to a detour would fix all three, at the
cost of a stub that has to be register-accurate against a specific build.

### No `_YRes` equivalent is needed

HLAE carries `cstrike_CHudDeathNotice_Draw_YRes` because CS computes the feed's
y differently. DoD's `Draw` starts at y = 20 and accumulates line height
*downward*, so more lines simply extend down the screen:

```asm
+0x2aeeb  mov eax, [0x19e88d4]
+0x2aef0  mov dword ptr [esp+4], 0x14      ; y = 20
+0x2aef8  test eax, eax
+0x2aefa  je  ...                          ; flag clear -> keep y = 20
+0x2af19  add eax, 0x14                    ; else ScreenHeight/480*42 + 20
```

(`<spectator mode>` below is really the overview map's size, not a spectator
mode: see `docs/goldsrc_objective_icons.md` §5.)

`offset` does **not** patch either immediate. It detours, the way HLAE does,
for a reason the three code paths make obvious:

```asm
+0x2aeba  call <spectator mode>            ; 0 unless spectating
+0x2aebf  cmp  eax, 2
+0x2aec2  jne  +0x2aeeb
          ; mode 2: y from the spectator layout's own out-params -- no immediate
+0x2aee9  jmp  +0x2af1c
+0x2aeeb  mov  eax, [0x19e88d4]            ; the spectator-HUD flag
+0x2aef0  mov  dword ptr [esp+4], 20       ; an absolute y
+0x2aefa  je   +0x2af20                    ; flag clear -> done
+0x2aefc  fild [ScreenHeight]              ; flag set:
+0x2af02  fmul 0.00208333                  ;   / 480
+0x2af08  fmul 42.0
+0x2af0e  fadd 0.5                         ;   round
+0x2af19  add  eax, 20                     ; an addend, not a y
+0x2af1c  mov  dword ptr [esp+4], eax
+0x2af20  push ebx / ebp / esi / edi ; xor edi, edi    <- all three converge
```

Those two `20`s are the same number meaning different things: an absolute y on
one path, an addend on top of a screen-scaled ~95 on the other — so in a
spectated demo the feed starts near **115**, which is why a kill feed sits lower
when spectating. Writing one value to both operands therefore places the feed
correctly on at most one path, and mode 2 holds no immediate to write at all.

All three paths converge at `+0x2af20` with y in `[esp+4]`, so the detour goes
there and sets the **result**. One value, the same meaning everywhere, mode 2
included.

> **"Spectator mode" above is the wrong name, established later.** The call at
> `+0x2aeba` is `client.dll+0x228e0`, which returns `_cl_minimap`'s value — and
> only while the renderer is hardware (`IsHardware`) and `gHUD`'s FOV field is still 90. So
> "mode 2" is **the minimap** (`_cl_minimap 2`, top right), not a spectator
> mode: the kill feed starts `round(2 * ScreenHeight / 480)` below the
> minimap's bottom edge while it is up. (An earlier version of this note said
> "the full map"; `goldsrc-hooks/src/overview_map.rs` has the arithmetic that
> settles which is which.) Nothing
> above changes — the detour sets the result on every path regardless — but the
> name did. Worked out in `docs/goldsrc_objective_icons.md` §5, where the same
> branch matters to the objective icons.

**The span.** `+0x2af20` is `53 55 56 57 33 ff` —
`push ebx / push ebp / push esi / push edi / xor edi, edi`. Six bytes: a
five-byte `jmp rel32` plus one `nop`. `Draw`'s only inbound branch into that
neighbourhood targets the first byte (from `+0x2aefa`), so nothing lands in the
padding. `eax` and the flags are both dead there — the y was stored one
instruction earlier and the next read of `eax` is a fresh load — so the stub may
use them.

**The stub**, hand-assembled in `offset_stub`:

```asm
cmp byte ptr [OFFSET_ACTIVE], 0
je  .game
mov eax, [OFFSET_VALUE]
mov dword ptr [esp + 4], eax     ; y = ours
.game:
push ebx / push ebp / push esi / push edi / xor edi, edi    ; the stolen bytes
jmp dword ptr [OFFSET_RESUME]    ; +0x2af26
```

Hand-written rather than copied, because copying the span would mean relocating
any relative branch inside it. `offset default` clears `OFFSET_ACTIVE` and the
game's own y flows through; nothing is ever unpatched, since there is no safe
moment to restore bytes a thread may be executing.

**Finding it.** `Y_PATTERN` is
`A1 ?? ?? ?? ?? C7 44 24 04 14 00 00 00 85 C0 74 24`, which matches exactly once
in `client.dll`'s code — `scan::find_unique` treats a second match as an error
rather than taking the first, since a signature that identifies two places has
not been proven. The convergence point is `match + 0x35`, and the bytes there
are checked against `Y_STOLEN` before anything is written.

## 4. The console surface

```
ds_hud_deathmsg max <4..127>      lines shown at once (default 4)
ds_hud_deathmsg offset <0..127>   y the feed starts at (default 20)
ds_hud_deathmsg offset default    put the y back
ds_hud_deathmsg block <id>...     hide frags involving these players
ds_hud_deathmsg block !<id>...    hide everything EXCEPT these players
ds_hud_deathmsg block clear       stop hiding anything
ds_hud_deathmsg fake <killer> <victim> <weapon>
```

`max 4` restores the shipped bytes exactly, array included, so there is always a
clean way back. `fake`'s weapon takes a sprite name with or without the prefix
(`d_garand`, `garand`) or an index 1..=43.

A mixed `block` list — some plain ids, some `!`-prefixed — is refused rather
than guessed at, because "hide everyone except 3, and also hide 5" is two
different questions.

`fake` goes through the block list like any other notice. It did not at first,
on the reasoning that a message asked for by hand should not then be filtered;
that was wrong twice over. `block` is a filter on the feed and `fake` is a
source for it, so the exemption was the surprising behaviour rather than the
principled one — and it left `block` impossible to test without waiting for a
real kill, which is how the inconsistency surfaced. A blocked `fake` reports
that it was blocked; it is never silently dropped.

### Safety

Before the first write, every one of the 40 sites is checked against the value
the analysed build shipped, and a single mismatch refuses the whole operation.
That check is the only thing standing between a different `client.dll` and 40
writes into the middle of unrelated instructions, so it is exhaustive rather
than a spot check.

The relocated array is allocated once at the full 127-slot size, so changing
`max` rewrites only the operands and never moves the base under a demo that is
already running.

### Re-verifying the offsets

`goldsrc-hooks/tools/verify_deathmsg_offsets.py` re-derives the whole table from
a real `client.dll` and diffs it against `deathmsg.rs`; confirms every address
in every Rust table really *is* an encoded operand of the declared width holding
the shipped value; checks the ceiling still fits; then applies the patch in
memory for several line counts and checks both functions still decode to the
same instruction sequence. The second of those is the one that catches an
instruction address mistaken for an operand address. Run it after any change to
the tables:

```
python goldsrc-hooks/tools/verify_deathmsg_offsets.py [path-to-client.dll]
```

## 4a. The spectator layout

While spectating, the feed's `~95 + 20` starts above the bottom of the spectator
bar, which is `64 * ScreenHeight / 480` tall (`BAR_UNITS` in `spectator_hud.rs`;
the `54` the survey docs mention is how far the game pushes the *other*
elements down, not the bar's height). So the feed's first line overlaps
the bar. With `ds_spec_hud_below_bar 1` (off by default, #1822),
`goldsrc-hooks/src/spectator_hud.rs` sets the feed's y through this detour
whenever no `offset` has been typed:

- bar shown: 20 below the bar;
- `ds_spec_hide_bars 1`: 20, as in a POV demo.

The minimap is the exception: while it is up, the game already places the feed
under it. So the layout leaves the feed alone and moves the minimap instead. A
typed `offset` wins, and `offset default` returns to this layout.

## 5. Live findings, 2026-09-16

The y detour is live-proven too, against an HLTV demo: `offset 20` puts the feed
at the very top, matching a POV demo exactly; `offset default` returns it to the
game's ~115; `offset 400` places it far down the screen, a value the old imm8
could not have held. The signature matched at `+0x2aeeb` in the running
`client.dll`, exactly where the offline verifier said it would, and the session
continued for minutes afterwards with no fault recorded.

Tested in a real session against an HLTV demo, and confirmed on screen: eight
and then ten death-notice lines rendering at once, against the four the game
ships with, with the feed's y visibly moved by `offset`. The relocated array
draws correctly — no garbage in the slots past the stock five, and the feed
survives the level's `InitHUDData`, which now clears the relocated buffer
because the reference it uses was patched along with everything else.

Three bugs surfaced between "the command reports success" and "the thing works",
all found live and all recorded below.

### The `.text` writes stick

`max` and `offset` patch `client.dll`'s own code through `VirtualProtect`, and
issue #204 had recorded `client.dll` behaving as though hardened, which nothing
offline could settle. It is settled: `max 8`, `offset 100` and `max 4` all
applied and reported success in a live session. Nothing refuses the write.

### `fake` needs a level loaded, and the failure is fatal rather than noisy

Run at the main menu, `fake` took the game down. GoldSrc swallows its own
unhandled exceptions and exits with no dump, no WER record and no event-log
entry, so the DLL carries a vectored exception handler
(`goldsrc-hooks/src/crash.rs`) purely to make crashes like this legible. It
caught:

```
CRASH: access violation at client.dll+0x20526 -- reading 0xbb8
  eip=...0526 eax=0x00000bb8 ecx=0x00000000
  [esp+0x00c] client.dll+0x2b21f     <- returning into MsgFunc_DeathMsg
```

`client.dll+0x20520` is three instructions:

```asm
+0x20520  call dword ptr [gEngfuncs + 0xcc]   ; GetLocalPlayer, slot 51
+0x20526  mov  eax, dword ptr [eax]           ; ->index
+0x20528  ret
```

`gViewPort->DeathMsg(killer, victim)` (`+0x802f0`) calls it **unconditionally**,
to compare the local player's index against the victim's and hide the scoreboard
on a match. With no level loaded there is no entity array, so the engine returns
an index computed off a null base — `0xbb8`, a multiple of `sizeof(cl_entity_t)`
— and `client.dll` dereferences it without checking.

Because the path is unconditional this is a property of `client.dll`, not of
this command: a *real* death notice arriving with no level loaded would crash
the same way. It simply never happens, because kills only arrive during play.

`fake` now reads that pointer itself and refuses with a message naming the
cause, rather than letting the game vanish.

### A faked notice has to be re-dated, because the HUD clock stops

`MsgFunc_DeathMsg` stamps `flDisplayTime` as `gHUD.m_flTime +
(int)hud_deathnotice_time`, and `Draw` deletes any entry whose stamp is older
than the frame time it is handed:

```asm
+0x2b3be  fild dword ptr [0x19c33d8]        ; (int)hud_deathnotice_time
+0x2b3c4  fadd dword ptr [0x1a080cc]        ; + gHUD.m_flTime
+0x2b3cc  fstp dword ptr [esi + 0x1a76668]  ; -> flDisplayTime

+0x2af4e  fld   dword ptr [edi + 0x1a76668]
+0x2af54  fcomp dword ptr [esp + 0x5c]      ; vs Draw's flTime argument
+0x2af5d  jp    ...                         ; else memmove the entry away
```

`m_flTime` is only refreshed by `CHud::Redraw`, which does not run while the
console is down — the same reason DoD's `cl_lw` suicide does not fire until the
console closes. So a notice typed at the console carries whatever time the HUD
last saw, and the first `Draw` after the console closes compares that stale
stamp against a live clock and drops it before drawing it once.

Observed exactly that way: several `fake`s then closing the console showed
nothing; closing, reopening, and typing one showed it, because the brief close
let `Redraw` catch `m_flTime` up.

A real notice never hits this — it arrives while the game is drawing — so
`fake` re-dates the slot it just filled from `GetClientTime` instead.

### Verification runs once per module, not once per command

The pre-flight check asks whether every site still holds the value the analysed
build shipped, so it is only meaningful *before* anything has been written. The
first version gated it on "have we changed the line count", which conflated two
different states: *never touched* and *put back the way it was*. Setting `max`
back to the stock 4 cleared the flag, so a later `max` re-ran the check against
a module where `offset 100` had legitimately written `0x64` — and refused:

```
max: this client.dll is not the build these offsets were derived from
     -- y offset at +0x2aef4 reads 0x64, expected 0x14
```

It is now keyed on the module base: verified once, and again only if
`client.dll` is reloaded at a different address, in which case the recorded
patch state is reset too rather than inherited.

### A note on reading the log

The `[demo N]` column in the DLL's log is client time since process start, not
demo playback position. It reads as though a demo is running when none is, which
is exactly how the crash above was misdiagnosed once before being pinned down.

## 6. The font (`font`, #562)

`Draw` draws the names with the engine's console-string calls, all
`call [gEngfuncs + slot*4]`:

| RVA | call | slot |
| --- | --- | --- |
| `0x2b00d` | `pfnDrawConsoleStringLen(victim, &w, &h)` | 29 (`+0x74`) |
| `0x2b04e` | `pfnDrawConsoleStringLen(killer, &w, &h)` | 29 |
| `0x2b079` | `pfnDrawSetTextColor(KillerColor[0..3])`, if non-null | 28 (`+0x70`) |
| `0x2b089` | `pfnDrawConsoleString(x, y, killer)` | 27 (`+0x6c`) |
| `0x2b0de` | `SPR_Set(icon, 255, 255, 255)` | 4 |
| `0x2b0f1` | `SPR_DrawHoles(0, x, y, &rect)` | 6 |
| `0x2b125` | `pfnDrawSetTextColor(VictimColor[0..3])`, if non-null | 28 |
| `0x2b135` | `pfnDrawConsoleString(x, y, victim)` | 27 |

`x = ScreenWidth - len(victim) - icon width [- 5 - len(killer)]`, and the
next line starts `rect.bottom - rect.top` (the icon's height) lower, at
`0x2b13e..0x2b14e`, not a constant 20 as the SDK's `Draw` has.

In `hw.dll` (both builds: `cl_enginefuncs` is at PRE `+0x136260`, POST
`+0x319b08`), `pfnDrawConsoleString` draws through the engine's vgui2 surface
-- `VGUI_Surface026`, class `BaseUISurface`, served by `hw.dll`'s own
`CreateInterface`; there is no `vguimatsurface.dll` in GoldSrc -- with one
font, `IScheme::GetFont("EngineFont", proportional)` of the default scheme
(`dod/resource/TrackerScheme.res`), fetched once, in `VGUI2_Draw_Init` (PRE `+0x69e0`, POST
`+0x230d40`). It sets the font, position and colour, converts the string
with `ILocalize::ConvertANSIToUnicode` (`MultiByteToWideChar(CP_UTF8)`),
prints it, and then **resets the colour to `con_color`**. The width is the sum
of `GetCharABCwide` over the characters, the height `GetFontTall`. The draw
first turns every character `iswprint` rejects into a space (PRE `+0x6c42`;
POST likewise), the length call does not, so a name holding `⅞` or `★` shows
a blank there and measures a little wider than it draws.

`ISurface` slots (slot 0 is the destructor; MSVC lays adjacent overloads out
in reverse order), checked by `ret` size on both builds in
`tools/verify_killfeed_font_offsets.py`: 13 `DrawSetTextFont`, 15
`DrawSetTextColor(r,g,b,a)`, 16 `DrawSetTextPos`, 18 `DrawPrintText`, 21
`DrawFlushText`, 59 `CreateFont`, 60 `AddGlyphSetToFont`, 62 `GetFontTall`,
63 `GetCharABCwide`.

**Measure what is drawn, not `GetTextSize` (#1052).** `DrawPrintText` calls
`DrawUnicodeChar` (slot 19) for every character, and that advances by the
character's `GetCharABCwide` a+b+c. `GetTextSize` (slot 65) skips `&` and
every character `iswprint` rejects (`⅞`, `★`, `™`, `€`, emoji halves: the
CRT asks `GetStringTypeW`, and these symbols carry no print class), so it
measured such a name short by those characters: the killer's name ran into
the icon and the victim's off the screen. `font.rs` sums slot 63 over the
characters it prints instead; the verify script checks both builds draw
that way.

**Past Latin-1 the face is not the face.** `AddGlyphSetToFont` gives the face
asked for U+0000..U+00FF only and adds `Tahoma` for U+0100..U+FFFF (both
builds), unless the face is `Tahoma`. So `⅞` in a `Bahnschrift` name was
drawn in Tahoma. `font.rs` writes such a character as its Unicode
compatibility form when that is plain Latin-1 (`⅞` as `7/8`, `™` as `TM`,
fullwidth letters as ASCII), so it is drawn in the chosen face; anything else
stays as it is, drawn in Tahoma and measured as drawn. The game's own font
gets the same forms while the six sites are the hook's.

**But the face can be given what it has (#1054).** The split is the font
manager's, not Windows': the surface's `AddGlyphSetToFont` (slot 60) drops
its range arguments, and the manager gives the whole range only to `Marlett`
(its one "foreign language capable" face) and to `Tahoma` itself. The
handle's glyph set is an amalgam, a `CUtlVector` of `{low, high, CWin32Font*}`
ranges where `GetFontForChar` takes the first that holds the character
(PRE `+0xd2420`, POST `+0x26fdf0`). So `font.rs` raises the first range of its
own fresh handle from `0xff` to `0xffff` (only when the two ranges are
exactly the manager's split) and draws each name in runs: the face's handle
for the characters the face has (`GetFontUnicodeRanges`), a `Tahoma` handle
for the rest. Bahnschrift then draws `Łukasz`, Cyrillic, Greek, Vietnamese,
`™` and `€` itself; `★`, CJK and emoji, which it lacks, stay Tahoma's. The
compatibility forms apply only to characters the face lacks. The manager is
found through slot 60's thunk (`call FontManager; mov ecx, eax; call ...`,
`FontManager()` being `mov eax, imm32; ret` on both builds), and
`verify_killfeed_font_offsets.py` checks the layout on both.

**Backup faces come before Tahoma (#1079).** `fallback <face>...` makes one
more handle per face, at the font's size, weight and effects, widened the
same way (a backup's own upper range is Tahoma's too), and reads its
coverage. A character the face lacks goes to the first backup that has it,
and Tahoma gets only what none has; each run is measured in its own handle,
so the width stays what the draw advances past. A backup named `Tahoma`
shares the fallback's handle. A face Windows does not have is left out with a
note rather than silently swapped (`GetTextFaceA` on the font Windows made
names the substitute): unquoted, `fallback Segoe UI` asks for `Segoe` and `UI`.
The compatibility forms still win over a backup, so `⅞` stays `7/8` in the
chosen face.

The engine's own string draw (`EngineFont`; PRE `hw+0x6be0`) goes through the
same manager, so it has the same split, and it also turns every character
`iswprint` rejects into a space.

**A font cannot be changed in place.** `CFontManager::AddGlyphSetToFont` (PRE
`+0xcfd70`, POST `+0x26cb10`) returns false for a handle that already has a
glyph set, and the interface has no `DeleteFont`. So `font` creates a new
handle each time and leaves the old one (one table entry; the Windows font
behind it is cached by name, size and flags). The next frame draws with the
new handle: live, no demo reload.

The hook rewrites the six text calls to `call rel32; nop` (same six bytes)
into `goldsrc-hooks/src/deathmsg/font.rs`, which forwards to the engine until
a font is set, then draws and measures with its own handle and keeps each
name's colour from the `pfnDrawSetTextColor` just before it (`con_color` when
none was set, as the engine does). A 16-byte detour at the line step makes it
`max(icon height, font height)`. The icon's size is §7's.

Flags: vgui2's scheme loader maps `dropshadow` to 0x80 when
`ISurface::SupportsFeature(2)` is true, which it is on both builds (and the
PRE `EngineFont`'s own shadow shows it renders). Neither font manager tests an
outline bit (0x200), so `outline` is accepted and reported as not drawn.

## 7. The icon scale (`scale`, #728)

Neither engine build nor either client has a HUD scale: `CHud::VidInit`
picks the 640 set on any screen 640 or wider and `pfnSPR_Draw*` draws exactly
`rect` pixels, texture coordinates `(rect ± 0.5) / the frame's logical size`
(`Draw_Frame`, PRE `hw+0x3d280`, Anniversary `+0x23b1c0`). DoD's
`d_*` icons are uneven (the 640 rows of `sprites/hud.txt`): `d_garand` is
85×16, none is wider than 91 px, and they are 9 to 34 rows tall (§8). So the
stock feed's line step already varies per line, 15 to 19 px for the rifles,
and the names sit at the top of each line. In the engine's own font at
2560×1440 a name is 25 px tall and its capitals are 14 px tall, their foot 19 px
below the line's top, so on a rifle's line it hangs into the next one. (The icons
read from `hud.txt` on both builds, the names measured in PRE, both for #2453;
this section had 201×34 for the Garand, and wrong sizes for three others.)

Everything in a line's layout comes from one `wrect_t` -- the icon's entry in
`gHUD.m_rgrcRects` (`gHUD+0x18c`, `{left, right, top, bottom}`, 16 bytes per
sprite id, `new wrect_t[m_iSpriteCount]` once in `VidInit`, `client+0x21c9c`;
`m_iSpriteCount` is `gHUD+0x10`, `m_rghSprites` `gHUD+0x188`). `Draw` reads
the array exactly twice, both `mov eax, [gHUD+0x18c]`:

| RVA | use |
| --- | --- |
| `0x2b017` | anchor: `x = ScreenWidth - (right - left) - victim width [- 5 - killer width]` |
| `0x2b097` | the stack copy handed to `SPR_DrawHoles(0, x, y, &rect)` at `0x2b0f1`, then the advance `right - left` (`0x2b0ff`) and the line step `bottom - top` (`0x2b13e`) |

So the feed scales without a code patch beyond three operands, each the same
length (`goldsrc-hooks/src/deathmsg/scale.rs`):

1. Both reads become `mov eax, [RECTS]`, a pointer the hook owns. At S = 1 it
   is the game's array, re-read every frame. At S ≠ 1 it is a copy with
   `right = left + round(S·w)`, `bottom = top + round(S·h)`: the anchor, the
   advance and the step come out S× by themselves, and §6's step detour makes
   the step `max(S·icon height, font height)`.
2. The `call [gEngfuncs+0x18]` becomes `call rel32; nop` into the hook. At
   S = 1 it forwards to whatever the table held (HLAE's wrapper, if HLAE hooked
   the slot), moving the icon down by `(font height - icon height) / 2` when a
   font is set and taller. At S ≠ 1 it looks the unscaled rect up (same index
   in the copy), moves the icon down by `(font height - S·icon height) / 2`
   when the font is taller, and calls that same function with the
   **unscaled** rect under
   `glPushMatrix; glTranslatef(x+.5, y+.5); glScalef(S, S, 1);
   glTranslatef(-(x+.5), -(y+.5)); …; glPopMatrix` on `GL_MODELVIEW`
   (`opengl32.dll`'s exports; the matrix mode is restored if it was another).
   The engine draws its own quad -- its texture coordinates, alpha test,
   `gl_spriteblend`, scissor, `GL_Bind`'s cache -- S× bigger about the icon's
   corner. `glTranslatef`/`glScalef` post-multiply, so this is the engine's
   pixel space whatever matrix the HUD pass has current.
3. The names are centred on the line when the icon is the taller. The
   killer's name is drawn before the icon (`0x2b089`, the icon at `0x2b0f1`),
   so the line's height has to be known at its start: a 6-byte detour at
   `0x2b026` (`shl ebx, 4; add esp, 0xc`, just after the first rect read, with
   `ebx` the line's sprite index and `eax` the array `Draw` reads) stores
   `rect.bottom - rect.top` -- the scaled height at S ≠ 1. §6's name draws
   then use `y + (max(icon height, font height) - text height) / 2`, the text
   height being our font's, or the engine font's as its length call reports
   it. At S = 1 with no font they leave `y` alone, so the stock layout is
   untouched.

Why not a vftable wrapper around `Draw` (slot 3 of `+0xac1c4`, which does hold
`Draw`) with a per-call swap of the table slot: `hudelement` owns that slot --
it refuses a value that is neither the stock `Draw` nor `CHudBase::Draw`, and
writes both -- and a swap needs a restore on every exit. Why not TriAPI: it
would mean re-deriving the texture coordinates and the alpha-test state the
engine's own draw already has.

The magnified icon is the 640-set sprite under bilinear filtering, so it is
soft at 2×; HD HUD sprites (#728 (a), `texture_hires` with `mipmap = 1`) are
what make it sharp. `SPR_DrawHoles` (`Draw_SpriteFrameHoles`, pre-Anniversary
`hw+0x3d430`) enables the alpha test and, while `gl_spriteblend` is non-zero,
`GL_BLEND` with `SRC_ALPHA, ONE_MINUS_SRC_ALPHA`; the alpha function in force
for the HUD is the engine's default `GL_NOTEQUAL 0` (read live on both builds,
`ds_debug_status`). So the draw blends whatever alpha the texture has:
an HD kill-feed sheet keeps its file's soft alpha and draws blended even at
`gl_spriteblend 0` (`hud_sprite_edges.rs`, #841), and how smooth its edges
are is down to the alpha the sheet carries.
`tools/verify_killfeed_scale_offsets.py` checks the three operands, the
line-start detour's span and registers, the field offsets, the stride, the
vftable slot and that both installs ship the same `client.dll`.

## 8. One box height for every icon (`layout even`, #1022)

`hud.txt`'s `d_*` rects are 9 to 34 rows tall, so even at one scale each line
of the feed steps differently, and the guns' barrels sit at different heights.
`layout even` gives every icon a box 26 stock rows tall, every long gun's
barrel top on row 8, nothing cut: a long gun is as wide as Valve's drawing,
and shrinks with its barrel kept on the line when its magazine or bipod
would hang below the box (the MP40 and MP44 to 71%); pistols and launchers (the mortars too, #1088)
keep their size, moved onto the line (the launchers and the Bren move up or
down as little as fits); knives, the spade and grenades keep their size,
centred; the icons with no weapon model to render whole (`d_skull`, the
bayonet close-ups, the butt stroke) are composed from model
renders in the same look (`killfeed_composites.py`, #1088), centred, shrunk
only when taller than 26 rows.

§7's rect copy already decides each line's anchor, advance and step, so a
26-row box per icon gives every line one step. But the engine samples the
texture from that same rect, and the 256×256 `weapons<N>` sheets are packed
too tight: 27 of the 35 modelled icons can't grow to 26 rows without reading
the icon below. So the icons go into an atlas of our own, built by
`goldsrc-hooks/tools/hd/killfeed_icons.py --even`:

- `sprites/dodstudio_killfeed_<style>.spr` (in `dod_addon`, which the engine
  searches first with `-addons`), one per HD style: 256×256 alpha-test
  frames laid out like Valve's sheets, whose own pixels are only grey boxes;
- `sprites/dodstudio_killfeed_<style>.txt` beside it: `name frame x y w h`
  per icon;
- the HD frames,
  `dodstudio_hd\sprites\<style>\dodstudio_killfeed_<style>_<n>_<hash>.tga`,
  keyed like every HD sprite frame.

The hook draws the first of these whose sprite is on disk and whose every
frame has its HD file as the session sees the sprite folders
(`even::sprite_names`, `even::choose`): `dodstudio_killfeed_overrides` (its
frames in `dodstudio_hd\sprites\overrides`), then
`dodstudio_killfeed_<ds_hd_style>`, then `dodstudio_killfeed`, the one sprite
older builds shared between every style. The HD sprite folders are listed
once per style per session, so an atlas built while the game is open, or
one whose frames were deleted, would go up stock and stay so until the game
exits: it is passed over for the next one, with one line in the hook log
and a `passed=` field in the `KILLFEED_LAYOUT` line, so Studio logs it and a
batch warns that its clips keep the older kill feed. One built while the
game was open shows after a restart (or a `ds_hd_style` change away and
back, which lists the folders again); one whose frames were deleted needs
them built or frozen again. One the engine was already handed this session
keeps its place. `overrides` wins over every style here as it does for every
HD type: to freeze a kill feed (a movie's look while the styles are
rebuilt), `killfeed_icons.py <dod_addon>\dodstudio_hd\sprites
--to-overrides <style>` copies a built style's pair and frames under the
overrides name, into the same install's `sprites` folder, and refuses when a
frame the sprite asks for is missing. An overrides atlas already frozen is
never replaced unasked: a freeze from other files is refused with nothing
written unless `--replace` is given, and a repeat of the same freeze changes
nothing. Delete the pair and the frames to go back to the style's own.

Before rebuilding a style built before #2086: such a style draws the shared
`dodstudio_killfeed.spr` today, and its rebuild gives it an atlas of its own
with the new icons, which wins from the next game start. To keep today's
look (a movie mid-capture), freeze it first:
`killfeed_icons.py <dod_addon>\dodstudio_hd\sprites --to-overrides <style>
--from-shared` copies the shared pair and that style's frames for it (four
new files for a two-frame atlas, nothing overwritten; refused when another
atlas is frozen already). It refuses a style
whose frames belong to another shared sprite (keyed to other placeholder
pixels), naming the missing file. Studio's HD page says this beside the
rebuild it offers, and the first own build beside a shared atlas says it in
its log.

Why one atlas per style (#2086): the placeholder depends on the boxes alone,
so one shared sprite looked enough, but a build for one style that changed
the boxes (a newer `EVEN_VERSION`) left every other style's frames keyed to
the old sprite: the hook found none and drew the game's layout. And the
engine keeps a sprite's first upload per name until it exits, so with one
sprite a style switched to in a session kept the first style's frames. A
`ds_hd_style` change now loads that style's own sprite (a new name, so new
frames from that style's folder) at the next frame; the shared and
overrides sprites, once uploaded, stay as they went up. A style name longer
than 29 characters has no even layout of its own: the engine names a
sprite's frames `"<path>_<n>"` in 64 bytes, so `killfeed_icons.py --even`
refuses to build one (shorten the name); only the overrides atlas, or an old
shared one, draws for such a style.

`ds_map_hide_asset add sprites/dodstudio_killfeed.spr` hides the even feed's
icons whatever atlas draws them (the style's own, the overrides one or the
shared one), so a saved rule keeps working after a rebuild; a rule naming one
style's atlas hides only that one.

`goldsrc-hooks/src/deathmsg/even.rs` checks both files (bounds, frame count,
format) before the engine is handed the sprite, loads it with the engine's
`SPR_Load` once per level load, and gives each sprite index its box by name:
`gHUD.m_rgszSpriteNames` (`gHUD+0x190`, `new char[24 * m_iSpriteCount]` in
`VidInit`, `client+0x21cb4`, each `hud.txt` name `strncpy`'d into 24 bytes at
`+0x21d4a`). §7's copy then holds each box, scaled; the line-start stub also
stores the line's sprite index (`ebx` before the shift), so the icon draw
knows exactly which entry it draws, and draws that box of the atlas
(`SPR_Set` to the atlas with the game's colour, the engine's
`SPR_DrawHoles`, blended as a soft weapons sheet, the game's sprite set back)
under the same matrix as §7. The copy is in use at S = 1 too, and the names
are centred on the 26-row line as with a scale.

It draws only while every frame of the atlas went up with its HD file this
session and `ds_hd_enabled` is 1; otherwise -- no atlas, a bad file, HD off,
no atlas built for the style -- the feed is the game's own, exactly as with
`layout default`. The engine keeps a sprite's first upload until it exits, so
an atlas rebuilt while the game runs is refused until a restart (the hook
compares the files with the ones it first handed the engine): the old pixels
laid out by the new boxes would draw the wrong crops. Nothing in `hw.dll` is touched, and the sprite calls go
through `gEngfuncs`, so both engine builds take the same path.
`tools/verify_killfeed_scale_offsets.py` also checks the names field.

### The butt stroke's icon per line (#1088)

`DeathMsg` sends weapon 42 (`d_garandbutt`) for both rifles' butt strokes,
the Garand's and the K43's, so the game draws one icon for both. The atlas
carries six variants, the killer's rifle by the victim's head
(`d_garandbutt` Garand on an Axis head, `d_garandbutt_us`, `d_k43butt_axis`,
`d_k43butt_us`, and the British heads `d_garandbutt_brit`, `d_k43butt_brit`,
#1089), trimmed to one box so any of them fits the line the game
laid out for `d_garandbutt`. While `layout even` is asked for, the hook's
`DeathMsg` handler notes each butt stroke the game adds
(`goldsrc-hooks/src/deathmsg/butt.rs`): the rifle from the killer's
`entity_state_t::weaponmodel` (`p_k43.mdl` or `p_garand.mdl`), else their team
(Axis: K43); the head from the victim's `g_PlayerExtraInfo` team, an Allied
head British when the map's Allies are (`gHUD.m_bBritish`, `client+0x108226`:
the `GameRules` message's first byte `& 4`, stored at `+0x2c69a` and read
for the overview's `brit_camera` at `+0x2f426`). The note is keyed by the line's
killer's and victim's names, because `Draw` moves lines up the array as
older ones expire. The line-start stub (§7) also stores `edi`, `Draw`'s slot
offset into the array (`slot * 156`, `[edi + &list[0].iSuicide]` at
`+0x2b037`), so the icon draw reads that line's fields and draws its
variant's box. An atlas without the first four variants in one size (one
built before #1088) draws `d_garandbutt` for every butt stroke; one without
the British two (built before #1089) draws the US heads for them. The default layout
draws Valve's sheet, whose one rect holds the Garand on an Axis head.

### The space between the names and the icon (`gap`)

`Draw` puts the icon 5 px after the end of the killer's name
(`add eax, 5` at `client+0x2b092`, after `DrawConsoleString` returns) and the
victim's name straight after the icon's advance, so any empty columns inside
an icon's box are space between a name and its art. Atlas v1's boxes were
cut to each render's own box, and the short icons kept much of it, in atlas
px left/right: the PIAT 16/22, the spade 4/18, the Luger 3/17, the German
knife 4/11, the stick grenade 4/9, against 0.5/0.5 for every long gun. At
`scale 2.5` the stick grenade's names sat ~20 px further from its art than
a Garand's.

The engine draws a box from half a texel inside each edge (texture
coordinates `(rect ± 0.5) / frame size`), so a long gun's 0.5 never shows.
`killfeed_icons.py` (`EVEN_VERSION` 2, `trim_box`) now narrows every box to
its icon's visible columns plus that half texel each side, the art centred
to the HD pixel (at most 3/8 of a stock px of slack a side, under 1 screen
px at `scale 2.5`); a box its art fills already keeps its size, and the rows
are untouched (the barrel row, the centring). The trimming is the tool's
because the tool has the pixels: the hook sees only the grey placeholder
sprite and the box table, and the HD frames go to the GPU without passing
through it.

`ds_hud_deathmsg gap <px>` sets both spaces to `px` screen pixels, counted
from the names' outline when one is drawn (an outline is drawn around the
name's text and reaches `outline` px past it on both sides, into the gap),
and on the killer's side from our `font`'s drop shadow, which reaches 1 px
right of the ink (measured: the killer's name 1 px nearer the icon with
`shadow` than without, the victim's side unchanged).
The killer's side goes into the killer's width call and the end its draw
returns (the two `font` sites, `+0x2b04e` and `+0x2b089`, only on a line
whose icon is in the atlas: the line-start stub has stored the line's sprite
index by then), the victim's into the box's advance in §7's copy, so a line
with no killer gets the victim's side only. `gap default` is the game's 5 px
and nothing, which with the trimmed boxes is how far a rifle's names always
sat. The names' own side bearings (the space a font leaves around a glyph,
a pixel or two) stay as the font draws them.
