# GoldSrc `hw.dll`: what HLAE already owns, and what is left

Sibling to `docs/goldsrc_client_dll_survey.md`. That one covers DoD's client
library, where we have the module to ourselves. This one covers the engine,
where we do not.

Opened as [issue #256](https://github.com/ccoventry/dod-studio/issues/256), which
sets the order: **subtraction first.** HLAE patches `hw.dll` heavily, two hooks
over one span destroy each other, and the list of what HLAE already solves is
also a list of what is probably a duplicate rather than a gain.

**Subjects:** `hw.dll` from the *Half-Life - Pre-Anniversary for Movies* depot,
1,641,376 bytes on disk, `ImageBase 0x1d00000`, `.text` 1,159,168 bytes — **ten
times `client.dll`'s**. And `AfxHookGoldSrc.dll` from the matching HLAE install,
read but never modified.

**Method:** offline, `pefile` + `capstone`. The tables are produced by
`goldsrc-hooks/tools/survey_hw_dll.py`:

```
python goldsrc-hooks/tools/survey_hw_dll.py [keys|collide|findings]
```

> ### Status (2026-10)
>
> §1–§5 are the first pass; §7–§11 are later passes (#273, closed) that resolved
> most of what §3.3–§3.5 and §4 leave open. Where the two disagree, trust the
> later section; §11 is what is still not surveyed. §12–§14 are #300: §12
> redoes the HLAE map against HLAE 2.192.4 for **both** engine builds, and
> supersedes §1–§2's counts; §13–§14 open the demo reader.
>
> | Candidate | Built? | Command / module | Issue / PR |
> | --- | --- | --- | --- |
> | raise `ex_interp`'s 100 ms ceiling (§3.2) | yes | `ds_demo_ex_interp_max`, `ex_interp.rs` | #271, PR #301 |
> | empty the decal pool (§3.4, §9) | yes | `ds_map_clear_decals`, `decals.rs` | PR #297; #290 closed |
> | the 64-byte command limit (§3.1) | not reachable | — | #256 |
> | `CL_ParseServerMessage` / demo reader (§3.3) | no | — | — |
> | `CL_FlushEntityPacket` predicate (§3.5, §8) | located offline, no command | — | #273 |
> | map entity trim (`MAX_PACKET_ENTITIES`) | no | — | #207: Studio plays a trimmed copy of the demo instead |
>
> ### Read this before §1
>
> **This is a partial survey, and says so up front.** `hw.dll` is ten times the
> size of `client.dll` and has neither RTTI nor useful exports, so none of what
> made the client survey go wide is available here. What is complete is the
> HLAE map (§1–§2) — the prerequisite the issue names — and the five specific
> questions it asked (§3). The rest of the engine is **not surveyed**; §5 says
> what that leaves.

---

## 1. HLAE's database, read out of the binary

`AfxHookGoldSrc.dll` registers its pattern keys as C++ static initialisers —
`push <name>; push <result slot>; mov ecx, <map>; call` — which makes the
database recoverable exactly rather than approximately. There are **68 keys**.
*(In the HLAE build this section read. HLAE 2.192.4 has 69, and a different
set — §12.1.)*

### The list in issue #256 was a guess, and several entries were wrong

That list came from `strings`, and the issue said so. Against the real database:

| the issue guessed | actually |
| --- | --- |
| `R_DrawEntitiesOnList_In` / `_Out` | do not exist |
| `R_DrawSkyBox_Begin` / `_End` | do not exist; there is one `R_DrawSkyBoxEx` |
| `S_StartDynamicSound`, `S_Update_` | do not exist; there are `SND_PickChannel` and `GetSoundtime` |
| `CL_ParseServerMessage_CmdRead_MsgReadByte_CallAddrOfs` | does not exist |
| — | six `UnkDrawHud*` keys nobody had listed |

Which is the point of extracting it rather than trusting the names.

### The 46 engine-side keys

**Functions HLAE detours** (14):

```
CL_Disconnect      Host_Init        R_DrawEntitiesOnList   R_PolyBlend
CL_EmitEntities    Mod_LeafPVS      R_DrawParticles        R_RenderView
Draw_DecalMaterial GetSoundtime     R_DrawSkyBoxEx         S_PaintChannels
                                    R_DrawViewModel        S_TransferPaintBuffer
```

plus `host_frametime` and `hw_HUD_GetStudioModelInterface_pStudio`, whose keys
name data but whose detours attach to the function that produces them.

**Resolved but never written to** (the rest): `pEngfuncs`, `ppmove`, `pstudio`,
`engine_ClientFunctionTable`, `CL_ParseServerMessage_CmdRead` (+`_DSZ`),
`p_cmd_functions`, `_Host_Frame`, `R_PushDlights`, `SND_PickChannel`, the six
`UnkDrawHud*`, `clientDll`, `hlExe`, `hwDll`, and the data globals `g_fov`,
`msg_readcount`, `net_message`, `paintbuffer`, `paintedtime`, `r_refdef`, `shm`,
`skytextures`, `soundtime`.

### The 22 game-client keys are `cstrike`, `tfc` and `valve` only

Ten `cstrike_*`, seven `tfc_*`, one `valve_*`, and the three
`hw_HUD_GetStudioModelInterface_*`. **There is no `dod_` key of any kind** —
which is what `docs/goldsrc_death_notices.md` §1 already concluded from the
other direction, now confirmed against the whole database rather than a
`strings` dump.

So on the DoD client side we have the module entirely to ourselves, and
`ds_hud_deathmsg` and `ds_hud_objectives` cannot be colliding with anything
of HLAE's. That is worth knowing with certainty rather than by inference.

---

## 2. The collision model: HLAE detours **prologues**, we detour **mid-function**

`AfxHookGoldSrc.dll` carries `.detourc` and `.detourd` sections and a statically
linked Microsoft Detours. Its install sequence is the standard transaction —
begin, update-thread, then `DetourAttach(&target, hook)` per hook, 34 of them
(40 in HLAE 2.192.4, which also span-patches; §12) —
and `DetourAttach` rewrites **the first ≥5 bytes of the target function**,
building a trampoline from the instructions it displaced.

That single fact decides the whole risk picture, and it is better than expected:

- **HLAE writes at function entries.** Our detours (`detour::install`) go at a
  *convergence point inside* a function, chosen because that is where a value
  means one thing. Those two are structurally disjoint.
- **The one case that would collide** is us detouring a function entry that HLAE
  also hooks. Nothing we ship does, and `ensure_offset_detour`-style byte
  checking catches it anyway: `E9` is not what our stubs expect to find, so a
  collision fails loudly rather than corrupting both hooks. §5's guardrail —
  every `hw.dll` detour must do the same check — stands, and this is why.
- **Install after HLAE, not before**, still holds. Not because ordering decides
  a winner in the disjoint case, but because being second is what lets the byte
  check see HLAE's jump at all.

### Where HLAE's patterns land in this `hw.dll`

Resolved by applying HLAE's own patterns to the game binary — so these are
addresses in `hw.dll`, which are facts about the game, not about HLAE:

| key | `hw.dll` | detoured |
| --- | --- | --- |
| `CL_Disconnect` | `+0x17850` | yes |
| `R_PushDlights` | `+0x433a0` | no |
| `R_DrawViewModel` | `+0x464c9` | yes |
| `R_DrawParticles` | `+0x46415` | yes |
| `Mod_LeafPVS` | `+0x49642` | yes |
| `R_DrawSkyBoxEx` | `+0x507ae` | yes |
| `S_PaintChannels` | `+0x8cd75` | yes |
| `SND_PickChannel` | `+0x8be00` | no |
| `paintedtime` / `soundtime` / `paintbuffer` | `+0x8cb94` / `+0x8cbe3` / `+0x8e96d` | data |
| `r_refdef` / `skytextures` / `g_fov` | `+0x458ea` / `+0x508f0` / `+0xbfc8` | data |
| `pEngfuncs` | `+0xb232` | data |
| `UnkDrawHudInCall` | `+0xb75b4` | no |

`CL_Disconnect` at `+0x17850` is confirmed twice over: HLAE's pattern matches
there uniquely, and the engine's own demo-stop path calls it
(`hw+0x10923: call 0x1d17850`). The remaining keys use patterns that match many
times because HLAE applies them with a restricted search range this survey does
not reproduce; the tool reports the match count rather than guessing.

> **Nothing of HLAE's is stored in this repository.** The tool reads
> `AfxHookGoldSrc.dll` from the user's own install at run time. Its pattern
> strings are never written out, never committed, and never used as signatures
> of ours. What is recorded is the result of applying them — addresses in the
> *game's* binary. That is the same line `docs/goldsrc_death_notices.md` draws
> ("ideas yes, code no"), drawn here deliberately: lifting the pattern database
> is exactly the act that would put `advancedfx`'s licence in play, and its
> licence is a split whose applicability to `AfxHookGoldSrc` is unresolved.

---

## 3. The five questions the issue asked

### 3.1 The 64-byte command limit — settled, and its name is wrong

**`CLAUDE.md` used to call it "GoldSrc's 64-byte `Cbuf_AddTextToBuffer` limit".
There is no such limit.**

`Cbuf_Init` at `hw+0x272b0`:

```asm
push 0x4000             ; 16,384 bytes
push 0x2d08240          ; the cmd_text sizebuf
push "cmd_text"
call SZ_Alloc           ; hw+0x2ac10 -- sets [buf]=name, [buf+8]=malloc(size)
push 0x4000
push 0x2d08260
push "filteredcmd_text"
call SZ_Alloc
```

GoldSrc's command buffers are **16 KB**. (This section used to say `hw.dll`
holds no "Cbuf" string; it holds two, `Cbuf_AddTextToBuffer: overflow` and
`Cbuf_InsertText: overflow`, both for the 16 KB limit. A long stepped seek in a
POV demo hits the first one thousands of times: `filteredcmd_text` runs one
command a frame, see `goldsrc_viewdemo.md`, #702.)

The 64 is real, but it is the **demo file format**: a Type-3 `ConsoleCommand`
frame carries a fixed `char command[64]`. This project's own reader says so —
`dem-patch/src/demo_parser.rs`'s `parse_console_command` is
`map(take(64usize), …)` — and `native/src/patch/engine.rs` already half-knows it
("64-byte panic is for ConsoleCommand frames, not for director payloads").

**Consequence: not reachable, and there is nothing to raise.** The limit is a
property of the bytes we write into a file the engine parses, not of a buffer we
could grow. Staggering long paths across ticks remains the answer. What changes
is the reasoning. `CLAUDE.md` now says so: the limit is a file-format property
and cannot be raised.

*(Not proven: the engine's own read of that 64-byte field was not located. The
conclusion rests on the format side — our reader, and the pipeline's own naming
— plus the positive proof that `Cbuf` is 16 KB.)*

### 3.2 Interpolation and timing — reachable, and it is one dword

`ex_interp` is **engine-managed**: a per-frame clamp at `hw+0x18ee0` forces it
into a range and **writes the clamped value back through `Cvar_Set`**, printing
`ex_interp forced up to %i msec` or `ex_interp forced down to %i msec`. Setting
it by hand and expecting it to stay is therefore futile, which is worth knowing
before anyone tries.

```asm
hw+0x18ef3  mov edi, 0x32          ; 50 ms, the starting floor
hw+0x18ef8  mov ebx, 0x64          ; 100 ms -- THE CEILING
...
hw+0x18f68  mov ebx, 0xc8          ; 200 ms when a flag at +0x2d5df84 is set
hw+0x18f82  fld  [1000.0]
hw+0x18f88  fdiv [cl_updaterate]   ; the floor is 1000/cl_updaterate, min 1
hw+0x18f9f  fld  [ex_interp]
hw+0x18fa5  fmul [1000.0]          ; in ms
            ...clamp into [edi, ebx], print, Cvar_Set it back
```

The ceiling is a plain `mov r32, imm32` at `hw+0x18ef9`. Raising it is one
dword, with `patch::write_code_bytes`, no detour and no signature beyond
confirming the bytes.

**Why a movie-maker would want it.** A longer interpolation window is smoother
entity motion between snapshots, which is where most spectated-demo ugliness
comes from. 100 ms is a *network* compromise; a demo being rendered offline has
no latency budget to protect.

**Risk:** engine-wide, but narrowly so — it affects entity interpolation and
nothing else, and it is not a cheat vector in a demo. `cl_updaterate` still sets
the floor, so a demo recorded at a low update rate cannot be smoothed below what
it captured.

*Not proven here: what the flag at `+0x2d5df84` is. (Answered since by
`docs/goldsrc_ex_interp.md` §2–§2b, and the guess below was wrong: the
demo-start path writes `0` there, at `hw+0x1087a`, not `1`; the only write of
`1` on this build is unreachable. On the Anniversary build `svc_hltv` mode 0
sets it.)* The first pass read the demo-start write as "playing a demo" and
inferred that demos already get the 200 ms ceiling; checking it before costing
the work was the right call.

### 3.3 Demo playback and parsing — located, not surveyed

*(Later passes: §7 names `CL_ParseServerMessage` and the dispatch table, §8 reads
`CL_ParsePacketEntities`, §10 pins HLAE's span patch inside it. The demo reader
itself is still unopened, per §11.)*

`CL_ParseServerMessage` is at the function containing `hw+0x1aab2`
(`CL_ParseServerMessage: svc_updateuserinfo > MAX_CLIENTS`), and the whole
`svc_*` name table is in `.data` from `hw+0x13afd0`, so the dispatch is
findable. `CL_ParsePacketEntities` is the function containing `hw+0x12ffa`
(`CL_ParsePacketEntities: newindex == MAX_PACKET_ENTITIES` — the same limit
issue #207 is about). The demo reader is around `hw+0x105fd`, bounded by
`Error: Corrupt demo file.` (`hw+0x108fa`) and
`Demo message > MAX_POSSIBLE_MSG` (`hw+0x1149c`).

HLAE resolves `CL_ParseServerMessage_CmdRead` **and its size**, which is the
`_DSZ` shape it uses for a span it intends to overwrite — but it does not
`DetourAttach` it, so whatever it does there is not an entry hook. That is worth
establishing before anything of ours goes near this function.

Not surveyed further. It is the largest remaining item and it deserves its own
pass, not a paragraph.

### 3.4 Entity and decal limits — located, not surveyed

*(Resolved by §9 (#273): the ring's size is not reachable; see
`docs/goldsrc_decals.md` for the shipped `ds_map_clear_decals`.)*

`r_decals` is registered at `hw+0x46c35` with a default of `4096.0`, alongside
`sp_decals` and `mp_decals`. `Draw_DecalMaterial` is one of the fourteen
functions HLAE detours, which is the first thing anyone touching decals
engine-side needs to know.

`docs/goldsrc_dod_quirks.md` already records the behaviour that matters — the
index rotates and evicts nothing, so lowering `r_decals` mid-demo strands every
decal above the new limit — and the pipeline already works around it from
`init_commands`. Whether the ring's size is reachable was **not** established.

### 3.5 `CL_FlushEntityPacket` — not located

*(Resolved by §8 (#273): located, and the predicate is computable offline.)*

No self-naming string, and no pattern of HLAE's points at it. The condition
under which it fires is already recorded from the demo side, and that is what
the reseq work needed; whether the engine side is reachable remains open.

---

## 4. What is left that is worth doing

*(First-pass table. §7–§9 (#273) resolved the `CL_ParseServerMessage` naming and
the decal and flush rows; see the status table at the top.)*

Subtracting HLAE, and taking §3 at face value:

| item | technique | effort | risk |
| --- | --- | --- | --- |
| raise `ex_interp`'s 100 ms ceiling (§3.2) | immediate rewrite, one dword | very low | narrow: entity interpolation only |
| the 64-byte command limit (§3.1) | **not reachable** — wrong lever | — | — |
| `CL_ParseServerMessage` (§3.3) | unknown; needs its own pass | high | high — every mod, every message |
| the decal ring (§3.4) | unknown; `Draw_DecalMaterial` is HLAE's | medium | `client.dll` has no equivalent, so it is this or nothing |

The general lesson from the client survey holds here too, and more strongly:
**prefer `client.dll` where an equivalent exists.** A change in `hw.dll` affects
the menu, every mod and every session; a change in `client.dll` affects DoD. Of
everything in this document, only `ex_interp` has no client-side equivalent and
a clear payoff.

---

## 5. What is not surveyed *by the first pass*

Stated plainly, because a partial survey presented as complete is worse than
none. **Sections 7-11 close several of these** — read §11 for what is actually
left.

- **Most of `hw.dll`.** `.text` is 1.13 MB against `client.dll`'s 0.67 MB, and
  none of what made the client pass cheap is available: no RTTI, no useful
  exports, and only **36 functions** nameable at all — those that print their
  own name in an error message. Everything else is `sub_*`.
- **Rendering, sound, physics and networking** beyond the HLAE map. Not opened.
- **`R_PushDlights`, `SND_PickChannel` and the six `UnkDrawHud*` keys.** HLAE
  resolves them and does not detour them, which means it reads or patches them
  some other way. What way was not established, and "HLAE resolves it" is not
  the same as "HLAE leaves it alone".
- **Whether the 34 `DetourAttach` sites are all of HLAE's writes.** Detours is
  what it uses for function hooks; a `VirtualProtect`-and-write elsewhere in the
  module would not appear in that count. The `_DSZ` keys (§3.3) suggest at least
  one span patch that is not a Detours hook.
- **The engine's own read of the demo `ConsoleCommand` field** (§3.1).
- **The flag at `+0x2d5df84`** that raises `ex_interp`'s ceiling to 200 ms
  (§3.2).

---

## 6. Reproducing

```
pip install pefile capstone
python goldsrc-hooks/tools/survey_hw_dll.py             # everything
python goldsrc-hooks/tools/survey_hw_dll.py keys        # HLAE's 68 keys
python goldsrc-hooks/tools/survey_hw_dll.py collide     # where they land in hw.dll
python goldsrc-hooks/tools/survey_hw_dll.py findings    # ours, re-checked
python goldsrc-hooks/tools/survey_hw_dll.py parse       # the svc table, and names
python goldsrc-hooks/tools/survey_hw_dll.py entities    # the flush and its predicate
python goldsrc-hooks/tools/survey_hw_dll.py decals      # the decal ring
python goldsrc-hooks/tools/survey_hw_dll.py pin         # HLAE's ambiguous patterns
python goldsrc-hooks/tools/survey_hw_dll.py writes      # every HLAE write primitive (§12)
python goldsrc-hooks/tools/survey_hw_dll.py spans       # HLAE's span patches, this build (§12)
python goldsrc-hooks/tools/survey_hw_dll.py --hw ... --afx ...
```

`spans` picks its build from the `hw.dll` it is given, so pass the
Anniversary `hw.dll` with `--hw` to check that build's seven.

`parse`, `entities` and `decals` run without HLAE present, as `findings` does.
`findings` runs without HLAE present and re-checks each address in §3 against
the bytes this build ships, so a different `hw.dll` fails loudly rather than
being described by a document written against another one.

---

## 7. The naming problem, solved: the engine's own dispatch table

§5 says the first pass could name **36 functions**, and #273 said a complete
pass "needs a naming strategy first, not just more disassembly". There is one,
and the engine supplies it.

`CL_ParseServerMessage` does not dispatch through a switch. It dispatches
through a table of 12-byte records:

```c
struct { int opcode; char *name; void (*func)(void); } svc_funcs[60];
```

at `hw+0x13b3b0`, and the dispatch reads its two fields by displacement:

```asm
hw+0x1d498  mov edx, [edi*4 + svc_funcs+4]   ; edi = opcode*3  -> .name
hw+0x1d502  mov edi, [ecx + svc_funcs+8]     ; ecx = opcode*12 -> .func
```

Both displacements appearing in code is what makes this the table the engine
uses, rather than a data shape that merely looks like one — `survey_hw_dll.py
parse` checks for both and refuses the finding without them.

**It names 58 functions in one read.** Not one of them is the target of a
direct `call` anywhere in the image, so a call-graph walk cannot find them at
all; they exist only as entries here.

| opcode | name | handler | | opcode | name | handler |
|---|---|---|---|---|---|---|
| 2 | `svc_disconnect` | `hw+0x1da30` | | 32 | `svc_cdtrack` | `hw+0x1e3b0` |
| 3 | `svc_event` | `hw+0x1e980` | | 33 | `svc_restore` | `hw+0x1e410` |
| 4 | `svc_version` | `hw+0x1dbe0` | | 34 | `svc_cutscene` | `hw+0x1e520` |
| 5 | `svc_setview` | `hw+0x1dc50` | | 35 | `svc_weaponanim` | `hw+0x1e420` |
| 6 | `svc_sound` | `hw+0x1a8f0` | | 36 | `svc_decalname` | `hw+0x1e440` |
| 7 | `svc_time` | `hw+0x1d930` | | 37 | `svc_roomtype` | `hw+0x1e460` |
| 8 | `svc_print` | `hw+0x1dc60` | | 38 | `svc_addangle` | `hw+0x1e210` |
| 9 | `svc_stufftext` | `hw+0x1e1a0` | | 39 | `svc_newusermsg` | `hw+0x1e490` |
| 10 | `svc_setangle` | `hw+0x1e1f0` | | 40 | `svc_packetentities` | `hw+0x1e550` |
| 11 | `svc_serverinfo` | `hw+0x1e1d0` | | 41 | `svc_deltapacketentities` | `hw+0x1e570` |
| 12 | `svc_lightstyle` | `hw+0x1e280` | | 42 | `svc_choke` | `hw+0x1e590` |
| 13 | `svc_updateuserinfo` | `hw+0x1e4a0` | | 43 | `svc_resourcelist` | `hw+0x1e5c0` |
| 14 | `svc_deltadescription` | `hw+0x1cd50` | | 44 | `svc_newmovevars` | `hw+0x1e5e0` |
| 15 | `svc_clientdata` | `hw+0x1da20` | | 45 | `svc_resourcerequest` | `hw+0x1e5f0` |
| 16 | `svc_stopsound` | `hw+0x1e2e0` | | 46 | `svc_customization` | `hw+0x1e600` |
| 17 | `svc_pings` | `hw+0x1ec80` | | 47 | `svc_crosshairangle` | `hw+0x1e230` |
| 18 | `svc_particle` | `hw+0x1e300` | | 48 | `svc_soundfade` | `hw+0x1e610` |
| 19 | `svc_damage` | `hw+0x1e4b0` | | 49 | `svc_filetxferfailed` | `hw+0x1ef90` |
| 20 | `svc_spawnstatic` | `hw+0x1e320` | | 50 | `svc_hltv` | `hw+0x1ece0` |
| 21 | `svc_event_reliable` | `hw+0x1ebb0` | | 51 | `svc_director` | `hw+0x1ecf0` |
| 22 | `svc_spawnbaseline` | `hw+0x1e310` | | 52 | `svc_voiceinit` | `hw+0x1ed60` |
| 23 | `svc_temp_entity` | `hw+0x1e330` | | 53 | `svc_voicedata` | `hw+0x1ed80` |
| 24 | `svc_setpause` | `hw+0x1e340` | | 54 | `svc_sendextrainfo` | `hw+0x1dc00` |
| 25 | `svc_signonnum` | `hw+0x1e370` | | 55 | `svc_timescale` | `hw+0x1ed20` |
| 26 | `svc_centerprint` | `hw+0x1dc80` | | 56 | `svc_resourcelocation` | `hw+0x1e5d0` |
| 27 | `svc_killedmonster` | `hw+0x1e4c0` | | 57 | `svc_sendcvarvalue` | `hw+0x1efc0` |
| 28 | `svc_foundsecret` | `hw+0x1e4d0` | | 58 | `svc_sendcvarvalue2` | `hw+0x1f090` |
| 29 | `svc_spawnstaticsound` | `hw+0x1e3a0` | | 59 | `svc_exec` | `hw+0x1f180` |
| 30 | `svc_intermission` | `hw+0x1e4e0` | | | | |
| 31 | `svc_finale` | `hw+0x1e4f0` | | | | |

`svc_bad` (0) and `svc_nop` (1) carry a NULL handler and are dealt with inline.

**`CL_ParseServerMessage = hw+0x1d300`**, derived as the function containing the
`.func` read rather than asserted.

There is also a per-opcode counter array at `0x2d09de0`, incremented as
`inc [opcode*4 + 0x2d09de0]` for every message parsed — a ready-made histogram
of what a session actually received.

### Centre print and HUD messages (#677)

Two text paths the engine owns, both read for `goldsrc-hooks` and checked on
both builds by `tools/verify_engine_text_offsets.py`:

- **`svc_centerprint`** (`hw+0x1dc80`; 25th Anniversary `+0x1a9cc0`) is
  `call MSG_ReadString; push eax; call SCR_CenterPrint; pop ecx; ret`.
  `SCR_CenterPrint` (`+0x4ba90` / `+0x24cde0`) copies 1023 bytes into the
  centre string; `svc_finale`, `svc_cutscene` and the client's
  `pfnCenterPrint` wrapper (`+0xb0e0`) are its other callers.
  `engine_center_print.rs` turns only the handler's call into `nop`s.
- **`TE_TEXTMESSAGE`**, inside `CL_ParseTEnt`, fills one of four
  `client_textmessage_t`s named `__NETMESSAGE__1..4` (text at `+0x28`) and
  calls `CL_HudMessage` (`+0x19ab0` / `+0x1a30a0`), which dispatches
  `"HudText"` **by name** (`+0x1a7c0` / `+0x1a9260`). Unlike the by-number
  dispatcher every server message uses, the by-name one calls every record
  with that name, so a `pfnHookUserMsg` hook cannot drop these:
  `client.dll`'s own record runs after it. `plugin_text.rs` points the
  `CL_HudMessage` call (`+0x23da4` / `+0x1b0a0d`) at a filter instead.
- The user-message list itself is freed only where the engine unloads
  `client.dll` (`+0xbda0`: `HUD_Shutdown`, then `FreeLibrary`), and
  `svc_newusermsg` (`+0x1a550`) numbers every record with a message's name, so
  a hook added once `HUD_Init` has run keeps working across connects.

### The self-naming heuristic was too narrow

The first pass matched `Name:` as a *prefix*. The function #273 said was not
located names itself as **`"WARNING:  CL_FlushEntityPacket"`** — the name at the
end, no colon after it. Matching an engine identifier **anywhere in a message**,
and requiring the string to be a message rather than a bare identifier (which
drops 41 OpenGL extension names), raises the count from 36 names to **48
functions located**:

```
CL_CheckCRCs           CL_ParsePacketEntities   Mod_LoadAliasModel   SV_FlyMove
CL_EntityNum           CL_ParseServerInfo       Mod_LoadSpriteGroup  SV_ModelIndex
CL_FlushEntityPacket   CL_ParseTEnt             Mod_NumForName       SV_ParseMove
CL_ParseConsistencyInfo CL_PrecacheResources    Mod_ParseMarksurfaces SV_Physics
CL_ReallocateDynamicData CL_RegisterResources   Mod_PointInLeaf      SV_RecursiveHullCheck
CL_RemoveFromResourceList CL_StartResourceDownloading NET_JoinGroup  SV_StartSound
COM_LoadFile           COM_LoadFileLimit        NET_QueuePacket      SZ_GetSpace
Cmd_AddCommand         Cmd_CheckParm            NET_SendPacket       S_FindName
Cmd_ForwardToServerInternal Draw_TransPic       PM_HullPointContents S_StartDynamicSound
EV_Precache            Host_Error               R_DrawSprite         S_StartStaticSound
Mod_Extradata          Mod_FindName             R_RenderView         SV_ClearResourceLists
R_TextureAnimation     SV_AddSampleToHashedLookupTable  SV_ReallocateDynamicData
```

Caveat, reported rather than hidden: `CL_ParseResourceList` and
`CL_ParseConsistencyInfo` both resolve to `hw+0x1b9f0`. A name appearing in two
places usually means one of them inlined the other; the tool prints such cases
instead of picking.

Between the table and the messages, **106 of `hw.dll`'s functions now have a
name**, against 36 before.

---

## 8. `CL_ParsePacketEntities` and `CL_FlushEntityPacket`

Both located. #273 listed the first as "located but not surveyed" and the second
as "not located".

```
CL_ParsePacketEntities = hw+0x12d90   (names itself at hw+0x12ffa)
CL_FlushEntityPacket   = hw+0x12240   (names itself at hw+0x1228e)
```

`CL_FlushEntityPacket` is called from **three** sites, all inside
`CL_ParsePacketEntities` — `hw+0x12ecf`, `hw+0x13081`, `hw+0x130c4` — and each
is immediately followed by `hw+0x123d0`, which frees the frame's entity array
(`free(frame[+0x24]); frame[+0x24] = 0; frame[0] = 0`).

### The predicate, from the engine's side

The demo side of this was already established for the reseq work. The engine
agrees, and spells it in one place:

```asm
hw+0x12eb7  mov eax, [cls.netchan.incoming_sequence]   ; 0x2d59b20
hw+0x12ebc  mov ecx, [CL_UPDATE_MASK]                  ; hw+0x13afcc
hw+0x12ec2  sub eax, edi                               ; edi = oldpacket
hw+0x12ec4  and eax, 0xff
hw+0x12ec9  cmp eax, ecx
hw+0x12ecb  jl  <normal path>                          ; else fall into the flush
```

so the flush fires when `((incoming_sequence - oldpacket) & 0xff) >=
CL_UPDATE_MASK`.

What is worth recording is that **both constants live in `.data`, not in the
instruction stream**:

```
CL_UPDATE_BACKUP   hw+0x13afc8 = 64
CL_UPDATE_MASK     hw+0x13afcc = 63
```

That is why the predicate is checkable offline at all, and it is what
`survey_hw_dll.py entities` re-checks.

### The new frame is sized by the declared count

The new frame's entity array is allocated from the packet's `entity_count`,
and carried entities are copied into it with no check against that size:
`hw+0x13453` is a `rep movsd` of 0x55 dwords (one 340-byte `entity_state_t`)
to `frame[+0x24] + newindex * 0x154`. The `newindex == MAX_PACKET_ENTITIES`
message just before it only prints. A packet that declares fewer entities than
the client's carried set overruns the heap: #15's salvaged `m1_h1` faults there
writing an 11th entry into a block declared for 10, and others corrupt the heap and fault
later. Any rewrite of packet entities has to state the count the client will
actually build (`analysis/examples/shared/entity_carry.rs`).

---

## 9. The decal ring

#273 asks whether the ring's **size** is reachable. It is not, and the question
turns out to be the wrong one.

The pool is a fixed array, not a sized allocation: `r_decals` only bounds how
far the rotating index travels before wrapping, and evicts nothing. Measured:

```
R_DecalRemoveWithFlag      hw+0x4a000
R_DecalInit                hw+0x49da0
R_DecalUnlink              hw+0x49e80
gDecalPool                 0x2325cb8 .. 0x2341cb8   (0x1c000 bytes)
gDecalCount                0x2342308
sizeof(decal_t)            0x1c  ->  4096 slots = MAX_RENDER_DECALS
decal_t::psurface          +0x04
decal_t::flags             +0x16    bit 0 = permanent; the allocator skips
                                    `flags & 0x81` when rotating
```

What *is* reachable is **emptying** it, which is the thing the pipeline actually
wanted. `R_DecalInit` alone would be a crash — it wipes the pool without
unlinking, leaving every `msurface_t::pdecals` pointing at zeroed structures the
renderer still walks. The engine's own remove functions unlink first, and
`ds_map_clear_decals` reproduces that loop. See `docs/goldsrc_decals.md`.

The Anniversary engine inlines `R_DecalUnlink` into its remove loops, so it
can't be recovered from the loop there. `decals.rs` finds that build's
standalone copy by its own signature instead (`goldsrc_decals.md` §5).
`R_DecalInit`'s signature matches both.

---

## 10. HLAE's non-detour write, pinned

§5 recorded a loose end: the `_DSZ` keys imply at least one HLAE write that is
not a Detours hook, and `CL_ParseServerMessage_CmdRead` is resolved but never
`DetourAttach`ed.

Its pattern matches four places, which the first pass could not narrow. With
`CL_ParseServerMessage` named, one of them is inside it and the rest are not:

```
CL_ParseServerMessage_CmdRead: 4 matches -- PINNED
    CL_ParseServerMessage (hw+0x1d3e6)
    hw+0x58f2f
    hw+0xe18c4
    hw+0xe19ff
```

`hw+0x1d3e6` is seven bytes:

```asm
hw+0x1d3e6  8b df              mov ebx, edi
hw+0x1d3e8  e8 e3 d4 00 00     call hw+0x2a8d0      ; MSG_ReadByte
hw+0x1d3ed  8b f0              mov esi, eax         ; esi = the svc opcode
hw+0x1d3f0  83 fe ff           cmp esi, -1
```

`hw+0x2a8d0` is `MSG_ReadByte`, identified from its body rather than its name:
it reads `msg_readcount` (`0x2d08228`) against `net_message.cursize`
(`0x27a2730`), sets `msg_badread` (`0x2d0822c`) and returns -1 on overrun, and
otherwise returns `net_message.data[msg_readcount++]` (`0x27a2728`).

So HLAE overwrites **the instruction pair that fetches each svc opcode**, in the
middle of `CL_ParseServerMessage`, with a span patch rather than a prologue
detour. That is the collision §2 warns about, now with an address: anything of
ours that wants to watch the message stream must not touch `hw+0x1d3e6 .. +7`,
and the `msg_readcount` globals above are the cheaper place to watch from.

---

## 11. What is still not surveyed

Shorter than §5, and deliberately not empty.

- **Most of `hw.dll` still.** 106 named functions out of several thousand.
- **The demo reader** (`hw+0x105fd`, bounded as §3.3 describes) is located and
  still not opened.
- **`R_PushDlights`, `SND_PickChannel` and the six `UnkDrawHud*` keys.**
  Unchanged from §5: HLAE resolves and does not detour them, and how it uses
  them is still unestablished.
- **The other three `CL_ParseServerMessage_CmdRead` matches** (`hw+0x58f2f`,
  `hw+0xe18c4`, `hw+0xe19ff`) are in unnamed functions. They are almost
  certainly other `MSG_Read*` call sites rather than anything HLAE wants, but
  that is inference.
- **Whether the 34 `DetourAttach` sites plus this one span patch are all of
  HLAE's writes.** One was found by pulling on the `_DSZ` thread; nothing says
  it was the only one.
- **The engine's own read of the demo `ConsoleCommand` field** (§3.1), and the
  **`ex_interp` flag at `+0x2d5df84`** (§3.2). Both unchanged.

*(#300 picks these up. §12 answers the HLAE items — the eight keys and the
census of writes — for both builds; §13 is the demo reader; §3.2's flag is
answered by `docs/goldsrc_ex_interp.md` §2–§2b. §14 closes what §12 and §13
left: HLAE's writes through computed pointers, its unhook paths, and the rest
of the demo reader.)*

---

## 12. Every HLAE write, per build (#300)

#300 asked two things of HLAE, and the 2026-09-28 review (D6) narrowed it to
exactly those, **per build**: how HLAE uses `R_PushDlights`, `SND_PickChannel`
and the six `UnkDrawHud*` keys, which it resolves but never `DetourAttach`es;
and whether the 34 `DetourAttach` sites plus §10's span patch are all of its
writes.

**Subjects:** `AfxHookGoldSrc.dll` from **HLAE 2.192.4** (449,536 bytes, the
one install on this machine), against both engines: the pre-Anniversary
`hw.dll` (§1–§11's subject) and the 25th Anniversary `hw.dll` from the
*POST-Anniversary for Movies* install (3,598,176 bytes, `ImageBase
0x10000000`). Offline, `pefile` + `capstone`; `survey_hw_dll.py writes` and
`spans` reproduce it.

### 12.1 First: §1's HLAE was an older build

§1–§2 and §10 read a different `AfxHookGoldSrc.dll`, and HLAE has moved. Against
2.192.4:

| §1 says | 2.192.4 has |
| --- | --- |
| 68 keys, 46 engine-side, 22 game-client | **69**: 50 engine-side, 19 game-client |
| 34 `DetourAttach` sites | **40** |
| `R_DrawEntitiesOnList_In`/`_Out`, `R_DrawSkyBox_Begin`/`_End`, `S_StartDynamicSound`, `S_Update_`, `CL_ParseServerMessage_CmdRead_MsgReadByte_CallAddrOfs` do not exist | all seven exist |
| `SND_PickChannel`, `GetSoundtime` are keys | **neither is** |

So §1's "the issue guessed / actually" table was right about the build it read
and is wrong about this one. **The `SND_PickChannel` half of item 2 has no
answer to give: 2.192.4 does not resolve it at all.**

The reason for most of the drift is that this HLAE supports both engines. It
picks a branch per key from one test, made once at `hw.dll` load: **does
`hw.dll` contain the string `A3D.DLL`?** The pre-Anniversary build does, the
Anniversary build does not. (Proven: the resolver stores the result of that
search in the flag every two-branch key reads.) Most keys carry one pattern per
branch, which is why `collide` reports so many `0 matches` lines — each is the
*other* build's pattern, not a miss.

### 12.2 The census (item 3)

The question was whether a `VirtualProtect`-and-write exists outside the
`DetourAttach` count. The way to close it is from the API side: `VirtualProtect`
is imported once, and everything that changes a page's protection has to reach
it.

It is reached from **14 call sites in 9 functions** — 8 direct, 6 through one
jump thunk. Three of the functions are the statically linked Microsoft Detours
(`DetourAttachEx`, transaction begin, transaction commit; they are the thunk's
callers). The other six are HLAE's own, and with the in-place jump writer —
which reaches `VirtualProtect` only through the bracketed-write pair — they are
the complete list of its write primitives:

| primitive | what it writes | call sites |
| --- | --- | --- |
| Detours `DetourAttach` | rewrites a function's first ≥5 bytes, trampoline elsewhere | **40** |
| trampolined jump | copies a span to a new trampoline, NOPs it, writes `E9 rel32` over its start | **2** |
| in-place jump | NOPs a span and writes `E9 rel32`; no trampoline — HLAE re-creates the displaced instructions in a stub of its own | **15**: 6 into `hw.dll`, 4 into `cstrike`/`tfc` `client.dll` (`*_Draw_YRes`), 5 into its own stubs |
| bracketed write | unprotect *n* bytes, plain store, restore | **12** |
| import-table slot | one pointer | 2 functions of one import-hook manager, entered from **4** places: `hl.exe`, `hw.dll`, `SDL2.dll`, `client.dll` |
| executable allocation | HLAE's own heap, never foreign memory | 4 |

The twelve bracketed writes, for instance, are: two `cstrike` crosshair factors
in `client.dll`; one `cldll_func_t` slot (three call paths); four that *read*
`hw.dll` span bytes out into HLAE's stubs under the bracket; two around
`skytextures`; one around `msg_readcount`; and one inside each jump writer.

Every call site of every one of those is attributed in §12.3. **That closes item
3 for protection-changing writes, proven:** there is no `VirtualProtect` call in
the module that is not one of these, and none of these has an unattributed
caller.

What a `VirtualProtect` census *cannot* see is a store into memory that is
already writable. Two kinds turned up by following the key slots, and they are
in the table too: **console command handlers** (a `cmd_function_t` node's
handler field, heap) and **slots of the engine's `cldll_func_t` copy** (`.data`;
HLAE brackets these anyway). A scan for every `mov [reg+disp], <AfxHookGoldSrc
code address>` finds only six, all inside one of HLAE's own objects. *Not
proven:* a store into writable memory through a pointer HLAE computes at run
time from something that is not a key would not show in either search. Nothing
suggests one exists.

### 12.3 The map

`hw.dll` addresses, per build. "At load" means HLAE's `hw.dll` installer, which
runs once when `hw.dll` is loaded, before `client.dll` exists; "lazy" means on
the first use of a console command, and never otherwise.

**Prologue detours in `hw.dll`** — the §2 model, unchanged:

| target | builds | when |
| --- | --- | --- |
| `CL_Disconnect`, `Host_Init`, `_Host_Frame`, `Mod_LeafPVS`, `R_DrawParticles`, `R_DrawViewModel`, `R_PolyBlend`, `R_RenderView` | both | at load |
| the function `cl_enginefuncs` slot 69 points at (`pfnHookEvent`) | both | at load |
| `R_DrawEntitiesOnList`, `R_DrawSkyBoxEx` | **pre-Anniversary only** | at load |
| `R_StudioSetHeader`, `R_SetRenderModel`, `R_SetupRenderer` (`engine_studio_api_t`) | both | once the studio interface is handed over (from HLAE's hook on that hand-off; the chain was not traced end to end) |
| `S_PaintChannels`, `S_TransferPaintBuffer`, `S_StartDynamicSound` | both | lazy: when HLAE starts recording sound |
| `Draw_DecalMaterial` | both | lazy: `mirv_decalfilter` or `mirv_noadverts` |
| `CL_EmitEntities` | both | lazy: `dem_forcehltv` |
| the function `cl_enginefuncs` slot 66 points at (`pfnWeaponAnim`) | both | its installer is named for `cstrike`; the gate was not traced |

HLAE's `R_DrawViewModel` key resolves inside `R_RenderView` (pre-Anniversary
`+0x464c9`, 19 bytes before `R_RenderView`'s only call to `R_DrawViewModel` at
`+0x464dc`), so HLAE most likely takes the function's address from that call's
`rel32` at load. `ds_view_gun_fov` (`goldsrc-hooks/src/gun_fov.rs`, #1407)
rewrites that call, and does so only from `HUD_Frame`, after HLAE's installer:
rewriting it earlier would have HLAE detour the hook's wrapper instead.

That is 20 of the 40 call sites. The other 20 are 19 in `client.dll`
(`cstrike_*`, `tfc_*`, `valve_*`, all game-gated) and one on the game window's
procedure in `SDL2.dll`. The three studio-interface targets are named by HLAE's
own failure messages, not by anything in `hw.dll`.

**Span patches in `hw.dll` `.text`** — the shape §10 found, and it was not
alone. Each overwrites the listed span in the middle of a function:

| key | pre-Anniversary | 25th Anniversary | span | when |
| --- | --- | --- | --- | --- |
| `UnkDrawHudIn` | `hw+0xb75b4` | `hw+0x25d2d2` | 5 (a `call`) | at load |
| `UnkDrawHudOut` | `hw+0xb7639` | `hw+0x25d34f` | 5 (a `call`) | at load |
| `R_DrawEntitiesOnList_In` | — | `hw+0x244354` | 9 | at load |
| `R_DrawEntitiesOnList_Out` | — | `hw+0x244492` | 12 | at load |
| `R_DrawSkyBox_Begin` | — | `hw+0x251521` | 8 | at load |
| `R_DrawSkyBox_End` | — | `hw+0x2516e6` | 6 | at load |
| `CL_ParseServerMessage_CmdRead` | `hw+0x1d3e6` | `hw+0x1a7ddc` | 7 / 11 | lazy: `mirv_voice_block` |

The containing functions: pre-Anniversary `hw+0xb74e0` (both `UnkDrawHud*`) and
`hw+0x1d300` (`CL_ParseServerMessage`); Anniversary `hw+0x25d1f0`,
`hw+0x244130` (`R_DrawEntitiesOnList`), `hw+0x2513c0` (`R_DrawSkyBox`) and
`hw+0x1a7cb0`.

The pattern is a substitution: **`R_DrawEntitiesOnList` and `R_DrawSkyBoxEx`
are prologue-detoured on the old engine and span-patched on the new one** —
the installer asks "old engine?" and takes one path or the other (proven; why
HLAE chose spans there is not something the binary says). So the per-build
collision maps differ in kind, not just in address.

§10's span patch, for the record, **is lazy**: it is installed the first time
`mirv_voice_block` runs, which strips voice data from blocked players by
advancing `msg_readcount` past it. In a session where nobody types that command,
`hw+0x1d3e6` is untouched. On the Anniversary build the span is 11 bytes, not 7
— a `mov [ebp-0x10c], ebx` ahead of the same `call MSG_ReadByte`.

**Data writes** (writable already):

| what | where | when |
| --- | --- | --- |
| `cldll_func_t` slot 19 (`V_CalcRefdef`) | the engine's copy of the client table | lazy: `__mirv_force_players_solid` |
| slot 15 (`CL_IsThirdPerson`) | same | lazy: `dem_forcehltv` |
| slot 6 (`HUD_PlayerMove`) | same | lazy: `__mirv_moveto` |
| `skytextures[6]` (24 bytes) | `hw.dll` `.data` | swapped around each sky draw, from the sky hooks |
| `msg_readcount` | `hw.dll` `.data` | per message, after `mirv_voice_block` |
| handler of `connect`, `dem_forcehltv`, `startmovie`, `endmovie` | `cmd_function_t` nodes | once, right after `Host_Init` returns (from HLAE's `Host_Init` hook) |

**Import-table slots in `hw.dll`:** `KERNEL32!LoadLibraryA`,
`KERNEL32!GetProcAddress` and `SDL2!SDL_GL_GetProcAddress`, at load. The same
manager hooks imports of `hl.exe`, `SDL2.dll` (`GetProcAddress`,
`CreateWindowExW`, `DestroyWindow`, `SetCursorPos`, `SwapBuffers`) and
`client.dll`.

**One write in `client.dll`, and it is DoD's too.** `__mirv_demozoom` puts a
trampolined jump over `client.dll`'s exported `Demo_ReadBuffer` (6 bytes, lazy).
Every GoldSrc client exports that, so §1's "on the DoD client side we have the
module entirely to ourselves" is true of HLAE's *patterns* — there is still no
`dod_` key — but not of every HLAE write. It needs a command nobody types.

### 12.4 Item 2, answered

- **`R_PushDlights` — read, never written.** HLAE stores its address beside
  `R_RenderView`'s and calls it through that pointer from one small helper,
  which pushes the dynamic lights and then runs HLAE's own `R_RenderView`
  hook again — an extra render pass, gated on a flag the hook sets.
  Pre-Anniversary `hw+0x433a0`; Anniversary `hw+0x241cd0`, one match each.
- **`SND_PickChannel` — gone** from 2.192.4 (§12.1).
- **The six `UnkDrawHud*` keys — two span patches**, and the names explain
  themselves once the offsets are read. `In` and `Out` are two 5-byte `call`
  instructions in the same function, `0x85` bytes apart on the old engine and
  `0x7d` on the new; `InCall`/`OutCall` are those calls' targets and
  `InContinue`/`OutContinue` are the addresses just after them. Each `call` is
  replaced by a jump into a stub that runs HLAE's code, makes the original call
  itself, and jumps back to `Continue` — a bracket around one piece of HUD
  drawing. Installed at load, on both builds, in every HLAE session. Same shape
  as §10, so item 2's hunch was right for six of the eight.

### 12.5 What it means for `goldsrc-hooks`

**Three shared slots, all safe by chaining.** `goldsrc-hooks` and HLAE write the
same location in three places:

| location | ours | HLAE's |
| --- | --- | --- |
| `hw.dll` IAT `LoadLibraryA`, `GetProcAddress` | `engine/loader.rs` | at load |
| the `connect` command's handler | `connect_guard.rs` | after `Host_Init` |
| `cldll_func_t` slot 19 | `engine/client_exports.rs` (`SLOT_CALC_REFDEF`) | only after `__mirv_force_players_solid` |

In every one, **both sides save the slot's current value and call through it**
— `hook_import` stores `*slot` as the real function, `cmd_list::wrap`
keeps the handler it replaces, and HLAE's three writers do the same — so either
install order gives a working chain. *Inferred, not traced:* that neither side
restores its saved value while the other's hook is above it. Restoring would
silently unhook the other.

`pfnHookEvent` is a near miss rather than a collision: HLAE detours the
*function* slot 69 points at, at load; `missing_shots.rs` swaps the *slot*,
later. Ours calls through what it found, which is the engine's function, whose
prologue now jumps to HLAE. Also chain-safe.

**No byte overlap with any span.** No address of ours lies within 32 bytes of
any HLAE span (three on the old build, seven on the new), and the only one
inside a containing function is `hw+0x1d791`, the unreachable `ex_interp` flag
write that `verify_ex_interp_offsets.py` checks and nothing of ours writes.
Checked against everything the `verify_*` tools print — twelve for the
pre-Anniversary build, the four that take `--anniversary` for the other. That second list is not
complete, so on the Anniversary build this is "nothing found", not "proven
disjoint". `detour.rs`'s byte check is still the backstop: an `E9` where a stub
expected the original bytes fails loudly.

The practical rule §10 gave for the message stream — don't touch the
`CmdRead` span, watch `msg_readcount` instead — holds on both builds, with the
Anniversary span 11 bytes long. And there is now a second region with the same
warning on the Anniversary build only: **`R_DrawEntitiesOnList` and
`R_DrawSkyBox` are not detour targets there; their insides are HLAE's.**

---

## 13. The demo reader (#300 item 1)

D6 dropped this item from #300 — #434 moves the schedule out of the demo file,
which takes most of the motivation with it. It is recorded here as far as one
bounded pass went, because what it found also answers §3.1's open question and
explains a rule `cfg_scan.rs` learned empirically. Pre-Anniversary addresses;
§13.4 says what was rechecked on the Anniversary build.

### 13.1 Where "corrupt" is decided: at open, and only on the directory

`Error: Corrupt demo file.` has one reference (`hw+0x108fa`), in the `playdemo`
handler, and it fires on exactly one condition. The handler:

1. opens the file — `ERROR: couldn't open.` and stop on failure;
2. reads the 544-byte header (`HLDEMO`, two protocol ints, map name, game dir,
   map CRC, directory offset);
3. **magic** — the first 6 bytes must be `HLDEMO`, else `%s is not a demo file`
   and stop;
4. **protocols** — demo protocol 5 and network protocol 48 are expected, and
   **a mismatch only warns** (`WARNING! demo protocol outdated`) and carries on;
5. seeks to the directory offset and reads the entry count — **the only
   "corrupt" test: fewer than 1 or more than 1024 entries**. That prints the
   message, closes the file and calls `CL_Disconnect`;
6. reads `count × 92` bytes of entries and seeks to entry 0's offset.

Nothing checks the directory offset, an entry's offset or length, or its frame
count against the file. The map name and game directory are not compared here
(other code reads them later), and the header's map CRC field has no absolute
reference anywhere in `hw.dll`. So a file the engine calls corrupt is one whose directory count
is out of range — everything else that is wrong is found, if at all, while
frames are being read.

### 13.2 The frame reader: what it validates, and what it tolerates

The per-frame reader (`hw+0x1104d`) reads a 9-byte header — type byte, float
time, int frame — **without checking any of the three reads**, then dispatches
on the type:

| type | what it does |
| --- | --- |
| 2 `DemoStart` | resets the playback clock, reads the next frame |
| 3 `ConsoleCommand` | reads **exactly 64 bytes**, filters, `Cbuf_AddFilteredText`s it plus `"\n"` |
| 4 `ClientData` | reads 32 bytes |
| 5 `NextSection` | advances to the next directory entry |
| 6, 7, 8 | event, weapon animation, sound — each its own reader |
| 9 `DemoBuffer` | reads a length, **clamps it to 32,768** and reads that many |
| **anything else** | **read as a network message** — 0 and 1, and also 10–255 |

Every type except 0 and 5 is time-gated: if it is not yet due, the reader seeks
back to the header and returns, to try again next frame.

The network message is the only checked read: the length must arrive whole
(`Bad demo length.`), not be negative (`Demo message length < 0.`), not exceed
65,536 (`Demo message > MAX_POSSIBLE_MSG`), and the payload must arrive whole
(`Error reading demo message data.`). All four end the session through
`Host_EndGame`. The payload then becomes `net_message` and goes to
`CL_ParseServerMessage`.

What that means for anything that writes demos:

- **An unknown frame type is not an error, it is a misread.** Its bytes are
  taken as a network message's preamble and length, so it ends in one of the
  four messages above or, worse, a plausible length and a parse of garbage.
  Every corrupt-demo symptom downstream of a bad type byte starts here.
- **A `DemoBuffer` frame longer than 32,768 bytes desyncs the rest of the
  file.** The reader clamps the length rather than skipping the remainder, so
  the leftover bytes are read as the next frame header. The format side
  (`dem-patch`) does not have that limit.
- **The reader never looks at a frame's ordinal.** The header's `int frame`
  is read into a local and never read back (timedemo pacing uses the host's
  own frame count). So the "+1 ordinal shift" an injected frame causes
  (CLAUDE.md, decal ring) is a fact about our own tooling's indexing, and
  possibly the directory's frame counts (§13.5), not something the reader
  checks.

### 13.3 The 64-byte `ConsoleCommand` field, from the engine's side (§3.1)

§3.1 concluded the 64-byte limit from the format side only. The read is:

```asm
hw+0x111c3  push 0x40                ; FS_Read(buf, 64, 1, demofile)
hw+0x111c6  call FS_Read             ; buf is a 64-byte local
hw+0x111cf  call hw+0x1dce0          ; the command filter (below)
hw+0x111e3  call Cbuf_AddFilteredText  ; buf, then "\n"
```

The call goes to `hw+0x27350`, which appends to `filteredcmd_text`, not
`cmd_text`: Valve's Linux `sw.so` names it `Cbuf_AddFilteredText`
(`goldsrc_linux_symbols.md`, #1133). `Cbuf_AddText` proper is `hw+0x272e0`.

**Proven: the engine reads exactly 64 bytes and writes no terminator.** The
buffer is 64 bytes on the stack and the next local is the `ClientData`
buffer, so a command that fills all 64 bytes is read on into whatever that
holds until a zero turns up. The pipeline's rule — strictly *under* 64 bytes —
is what guarantees the terminator, and that is now a fact about the reader
rather than an assumption about it.

**Proven: every `ConsoleCommand` frame goes through the same filter as
`svc_stufftext`** (`hw+0x1dce0`; its other callers are the `stufftext` handler
and two more). During demo playback it always runs. In order:

1. **On the command's name** (`Cmd_Argv(0)`), case-insensitively: dropped if it
   **starts with** `connect`, or **contains anywhere** `bind`, `_set`,
   `unbind`, `retry`, `quit`, `_restart`, `motd_write`, `motdfile`, `kill`,
   `exit`, `writecfg`, `cl_filterstuffcmd` or `unbindall`.
2. **On the whole line:** dropped if it starts with `alias `; or contains
   `bind `, `unbind `, `_restart`, `exit`, `writecfg`, `cl_filterstuffcmd` or
   `unbindall`; or has `connect ` (not the one inside `reconnect`),
   `motd_write`, `motdfile`, `retry`, `_set`, `quit` or `kill` at the start of
   a token (line start, or after a space, `;` or newline) — and if it contains
   **`exec`, unless the game directory is `tfc`**.
3. **Only if `cl_filterstuffcmd` is non-zero** (default `0`): also `ex_interp `,
   `say `, `developer`, `rate`, `fps_max`, `sensitivity`, `setinfo`, `volume`
   and a dozen more, any `cl_`/`gl_`/`m_`/`r_`/`hud_` token, and any
   non-printable character.

That is what `cfg_scan.rs`'s old `NOOP_EVERYWHERE_COMMANDS` (`exec`, `quit`)
was a subset of. Two consequences worth knowing:

- **The name test is a substring test.** Any command whose *name* contains
  `_set`, `kill`, `exit`, `bind` or `quit` is dropped when it arrives through a
  demo's message stream — HLAE's `mirv_matte_setcolor` and
  `mirv_draw_sv_hitboxes_setucolor` included.
- **`exec` is dropped for DoD specifically**; the `tfc` exemption is a
  game-directory check, not a setting.

Stages 1 and 2 are now `cfg_scan.rs`'s `DEMO_FILTER_*` lists, reported for
Initial and Scheduled Commands (#679; `docs/command_tiers.md`). #434's move
away from demo-borne commands would sidestep the filter entirely.

### 13.4 The Anniversary build

Rechecked, not re-traced: its reader has the same messages (`Bad demo length.`
and `Demo message > MAX_POSSIBLE_MSG` in one function, `hw+0x199d20` — the
reader proper; `hw+0x199cc0` just before it is the wrapper §14.1 describes;
`Error: Corrupt demo file.` in `hw+0x199890`), the same filter (`hw+0x1aaa30`,
the same strings in the same order, called from the `stufftext` handler and
from the reader immediately after a 64-byte read at `hw+0x199f40`). The gate
details in §13.3 — the `tfc` exemption and the `cl_filterstuffcmd` stage — were
read on the pre-Anniversary build only *(§14.5 rechecks both on the
Anniversary build)*.

### 13.5 What is still not surveyed

- What `NextSection` does when there is no next entry, and the timedemo path.
- The six type-specific readers (types 4, 6, 7, 8, 9's client hand-off) beyond
  their read sizes.
- The 92-byte directory entry's fields other than `offset`, and whether
  playback ever consults `length` or the frame count.

*(§14 answers all three, on both builds.)*

---

## 14. What §12 and §13 left (#300)

After #678, #300 had five loose ends: two about HLAE (writes through pointers
that are not keys, and its unhook paths) and three about the demo reader
(§13.5). All five are answered here, offline, on both engine builds: the
pre-Anniversary `hw.dll` (`ImageBase 0x1d00000`) and the 25th Anniversary one
(`0x10000000`), with HLAE 2.192.4 (§12). Code is `hw+<rva>`; data globals are
written as absolute addresses, as the rest of this document does.

### 14.1 First: `viewdemo` does not use this reader

Every demo message reaches the client through one wrapper (pre-Anniversary
`hw+0x1151d`, Anniversary `hw+0x199cc0`). It asks one question — is
`DemoPlayer.dll` loaded **and** was this demo started by `viewdemo`? — and
either takes the message from `DemoPlayer.dll`'s interface or falls into the
`hw.dll` frame reader §13 describes (`hw+0x1104d` / `hw+0x199d20`). `viewdemo`
sets that mode flag to 1 and hands the file to `DemoPlayer.dll`'s own loader;
`playdemo` sets it to 0 (proven on both builds: the setter is called with 1 from
the `viewdemo` handler, `hw+0x1093d` / `hw+0x19c590`, and with 0 from
`playdemo`'s).

So **§13 and this section describe `playdemo` and `timedemo`**, which is what
a patched capture batch uses (`game_handoff.rs` starts every chain demo with
`playdemo`). `viewdemo` — which Goto and Review use — reads the file in
`DemoPlayer.dll`, which this survey does not open. It very likely shares the
*consumers*: an engine-side interface has four consecutive vtable slots
(pre-Anniversary `0x1e1e294`, `.rdata`) whose methods are thin wrappers around
the same ClientData, event, weapon-animation and sound consumers the `hw.dll`
reader calls (§14.4). That this is the interface `DemoPlayer.dll` calls back
into is inferred from its shape, not traced. So what each frame type *does* is
most likely common to both commands; how the file is read and validated is not.

### 14.2 The end of the directory, and the end of the file

`NextSection` (type 5, pre-Anniversary `hw+0xf36d`, inlined on the Anniversary
build at `hw+0x199e85`):

1. if the segment being left has flag `4` (a CD track), queues `cd stop`;
2. moves to the next directory entry; **if there is none, calls
   `Host_EndGame("End of demo.")`**;
3. otherwise stores the entry's `cdtrack`, seeks to its `offset`, resets the
   playback clock and the per-segment message counter, and reads on.

`Host_EndGame` does not return on either build: it `longjmp`s out of the frame
(after moving to the next demo of a `startdemos` list, or disconnecting when
there is none). So the normal end of a demo is the second `NextSection` — the
one at the end of the playback segment — and nothing after it in the file is
read. A demo whose last frame is not a `NextSection` is not detected as
truncated: the 9-byte header reads are unchecked, so the type byte keeps
whatever that stack slot held, and the frame is decided by that.
*Inferred from the code, not tested:* the likely outcome is the
network-message path, ending at `Bad demo length.`.

*Measured on PRE (2026-11-11, #1373):* a file cut short loses its directory,
which sits at the end, so `playdemo` refuses it at the start with
`Error: Corrupt demo file.` (a real recording 451 bytes short, and 50% copies
with the directory offset past the end or zeroed); nothing reaches
`Host_EndGame`. 11 healthy demos (8 POV from 7 players, 3 HLTV from 3 matches)
all ended through `Host_EndGame("End of demo.")`, while damaged ones end through
`Host_EndGame("Demo message > MAX_POSSIBLE_MSG")` or
`Host_Error("CL_ParseServerMessage: Illegible server message - svc_bad")`.
`viewdemo` reaches neither function: `DemoPlayer`'s loader (`Core.dll`) prints
`WARNING! DemoFile::ReadDemoPacket: ...` or `WARNING! Server::ParseBad: ...` at
load and plays the part before the damage; `goldsrc-hooks/src/demo_damage/viewdemo.rs`
catches that once the load ends (the player's buffered span against a walk of
the file's frames, which stops on the same frame). `goldsrc-hooks/src/demo_damage.rs`
hooks both functions (`Host_EndGame` PRE `+0x55ea0` / Anniversary `+0x1d26e0`,
`Host_Error` `+0x55f60` / `+0x1d27c0`).

*Measured in the stock game, PRE and POST (2026-12-16, #1983):* `hl.exe -game
dod` with no HLAE, no hook and no Studio, on a real POV recording cut at two
thirds (no directory, its header's directory offset past the end) and on its
repaired copy. `viewdemo` plays the cut file to its last whole frame on both
builds: the console says `WARNING! Demo had bogus number of directory
entries!` and `Demo file completely loaded.`, and the kill feed shows 218
kills, the last one the same as the repaired copy's last. What follows the
cut differs: PRE prints `Disconnected.` and `Automatic connection retry...`
and at once plays the demo again from its start (the kill feed starts over
at its first kill: 436 kill lines for 218 kills), while POST prints the same
two lines and stays on the last frame (no kill after the last one, the
picture unchanged for the 100 s the test ran on). `playdemo` refuses
the cut file on both (`Error: Corrupt demo file.`) and plays the repaired copy
to its end (218 kills, same last kill). The game's own Load Demo window (a
bare `viewdemo`, then the demo bar's Load) runs `viewdemo`: `GameUI.dll` holds
`viewdemo %s` and no `playdemo` string in either install, so it plays a cut
file too. So a demo cut off before its end plays up to the cut wherever
`viewdemo` reads it (Studio's capture, preview and review, both Load Demo
lists); only the console's `playdemo` needs it repaired. In the stock game
that holds only for the session's first demo: after another demo the
reader keeps that demo's directory count and loads nothing of the cut file
(`docs/goldsrc_viewdemo.md` §2), and a demo with two `NextSection` frames in a
row after its loading part ends right there, first or not (#2273). The hook's
`demo_directory_reset` fixes both.

### 14.3 The clock: `playdemo`'s speed, `host_framerate` and `timedemo`

The reader's clock is **`realtime × replayspeed`**, measured from the last
`DemoStart` or `NextSection` (pre-Anniversary `hw+0xd1e0`; inlined on the
Anniversary build). `replayspeed` is `playdemo`'s optional second argument:
1.0 by default, and any value ≤ 0 becomes 1.0 (`Playdemo:  Time scale %f`). A
frame is due when its recorded time is below that clock (types 0 and 5 are
never held back, §13.2).

`host_framerate` reaches the reader through `realtime`. When it is above zero
**and a demo is playing** (or a local server runs), the host frame advances
`realtime` by exactly `sys_timescale × host_framerate`, whatever the wall clock
did (pre-Anniversary `hw+0x56f86`, Anniversary `hw+0x1d43fd`). So under
`playdemo` a fixed `host_framerate` makes the demo advance a fixed step per
rendered frame — the frame-locked behaviour a capture relies on.

`timedemo` (pre-Anniversary `hw+0x10b1d`, Anniversary `hw+0x19c530`) runs
`playdemo` and then sets the timedemo flag. With it set:

- **nothing is time-gated**: every frame is due as soon as it is read;
- **one network message per host frame**: a second one in the same host frame
  is put back (the reader seeks 9 bytes back over its header) for the next
  frame. Non-message frames (commands, events, sounds) are not limited;
- the `fps_max` limiter in the host frame is skipped (pre-Anniversary
  `hw+0x570c3`; Anniversary `hw+0x1d4513`);
- the start time is taken one host frame after `timedemo` runs, when the
  first message is read, rather than when the command runs.

### 14.4 The type-specific readers

Every read below is unchecked (`FS_Read`'s count is never compared), as the
header's are. Pre-Anniversary addresses first, then Anniversary.

| type | reads | then |
| --- | --- | --- |
| 0, 1, and 10–255 | the 436-byte demo-info block and the 28-byte sequence block (straight into the engine's netchan sequence fields), then the checked length and payload (§13.2) | the message is parsed. As a segment starts, its entry's CD track, title and fades run (§14.6) |
| 4 `ClientData` | 32 bytes: origin, view angles, weapon bits, FOV | the client's `HUD_UpdateClientData` export is offered the block with the client time. If it returns non-zero, **and the HLTV flag is clear**, the view angles are copied back to the engine; the FOV is stored either way. The origin is never used by the engine itself. `hw+0xc010` / `hw+0x196cf0` |
| 6 event | flags, index, delay, then 72 bytes of `event_args_t` | queued by the same function `svc_event` and `svc_event_reliable` call (`hw+0x1e910`; inlined, calling `hw+0x1aa750`) |
| 7 weapon animation | sequence, body | `pfnWeaponAnim`, the function `cl_enginefuncs` slot 66 points at (`hw+0xc990` / `hw+0x1963e0`): it sets the view model's sequence and body, and writes them to a demo being recorded. HLAE detours this function (§12.3), so with that hook in, a recorded type 7 frame runs through HLAE |
| 8 sound | channel, a name length **clamped to 255**, that many bytes, attenuation, volume, flags, pitch | the sound is started (`hw+0xf8ed`). As with type 9, a longer recorded name is not skipped: the rest of it is read as the next frame header |
| 9 `DemoBuffer` | a length clamped to 32,768, that many bytes | handed to the client's `Demo_ReadBuffer` export, if it has one (`hw+0xc120` / `hw+0x1972a0`); the engine reads none of it |

The HLTV flag in the type 4 row is `docs/goldsrc_ex_interp.md`'s flag
(`0x2d5df84` / `0x1140e9f4`). On the pre-Anniversary build nothing ever sets
it, so a POV demo's and an HLTV demo's `ClientData` angles are both applied; on
the Anniversary build `svc_hltv` sets it, so an HLTV demo's are not. Same
build split as the `ex_interp` ceiling.

### 14.5 The `ConsoleCommand` filter on the Anniversary build

§13.3's two gates hold there too. The `exec` test is skipped when a flag is
set, and the only writes to that flag (`0x10531150`, two sites) follow a
comparison of the game directory with `tfc`, as on the pre-Anniversary build.
The `cl_filterstuffcmd` value is read right after the always-on lists, where
the pre-Anniversary build reads it. One layout difference: the Anniversary build's 64-byte command
buffer ends at the function's stack cookie, so a command that fills all 64
bytes is read on into the cookie (random, rarely containing a zero) and the
saved frame pointer — the pipeline's strictly-under-64 rule matters there for
the same reason as on the old build.

### 14.6 The directory entry: what playback reads

Every function that loads the current-entry pointer or the entry array (ten on
the pre-Anniversary build, nine on the Anniversary one) was followed through
the registers those land in, and every field access listed:

| field | read on playback? | what for |
| --- | --- | --- |
| `+0x04` description | yes | shown as on-screen text as the segment starts, when flag `1` is set |
| `+0x44` flags | yes | `1` title text; `4` CD track (`cd play` at the start, `cd stop` on leaving); `8` / `0x10` a 2 s / 0.5 s fade in at the start; `0x20` / `0x40` a 2 s / 0.5 s fade out near the end |
| `+0x48` cdtrack | yes | the `cd play` argument |
| `+0x4c` time | yes | only to time the fade out |
| `+0x54` offset | yes | where `playdemo` and `NextSection` seek |
| `+0x50` frames | **no** | written by the recorder only |
| `+0x58` length | **no** | written by the recorder only (end position − `offset`) |

So **playback never consults an entry's frame count or length**, on either
build. A tool that inserts or removes frames does not have to keep them
consistent for the engine to play the file; only `offset` must be right, and
the flags decide which of the title, CD and fade effects run. (That says
nothing about `DemoPlayer.dll`, which reads the directory itself.)

### 14.7 HLAE's writes through pointers that are not keys (closes §12.2's "not proven")

§12.2 could not rule out a store into already-writable memory through a pointer
HLAE computes at run time. A store that *redirects* anything has to put an HLAE
address there — a function or a vtable — so the module was searched for every
way one can travel (a linear sweep of `.text`, restarting past any byte
capstone cannot decode):

- **Stores of an HLAE code address**, as an immediate or through a register
  loaded from one: 15. Eight go into HLAE's own globals (its static import-hook
  objects and function-pointer variables it calls through), six into one HLAE
  object (§12.2's six), one into a stack descriptor that registers a console
  command.
- **Code addresses passed as arguments** (178, leaving out the 138 that are
  only a C++ prologue's exception-handler push): they go to HLAE's own command
  registry (67), Detours' `DetourAttach` (40), the C runtime's `atexit` (37),
  the write primitives already in §12.2's table and their helpers — the jump
  writers, the import-hook manager, the `cldll_func_t` slot setter (3), the
  command-handler swapper (4) — and the rest to C runtime internals and one
  HLAE-internal callback list. None reaches engine memory any other way.
- **Stores of a vtable address** (120): every one belongs, by HLAE's own RTTI,
  to an HLAE class (campath interpolators, capture streams, import-hook
  objects) or to the C++ library (`std::ostringstream`, exceptions,
  `rapidxml`). None is a class shaped like an engine interface, so HLAE
  replaces no engine object's vtable.

**So §12.2's census is complete for redirections, proven within the sweep.**
HLAE still writes plain *values* into engine memory — `msg_readcount`
(§12.3) is one — but a value is data, not a hook, and does not change which
code runs. This search does not list those.

### 14.8 HLAE's unhook paths: there are none

- **Detours:** `DetourDetach` is not in the module. Detours' pending-transaction
  state is touched by exactly four functions (begin, `DetourAttachEx`, commit,
  update-thread), and all 30 transactions contain at least one attach.
- **`cldll_func_t` slots, command handlers, import slots:** each saved original
  is written once, when the hook goes in, and afterwards only called through.
  The slot setter has three callers, all installs; the command-handler swapper
  four, all in the one function that runs after `Host_Init`; the import-hook
  manager's only writes store the new pointer after saving the old one.
- **Span patches and jumps:** the jump writers have only their installers as
  callers, and the bracketed writes are §12.2's twelve. The one write that puts
  something back is by design and per call: `skytextures` is swapped back after
  each sky draw.

Every HLAE hook therefore lasts for the life of the process. That turns §12.5's
*inferred* "neither side restores its saved value" into a proven one for HLAE;
`goldsrc-hooks` has no restore path for the three shared slots either
(`hook_import`, `cmd_list::wrap` and `swap_slot` only ever install).
So the three shared slots are chain-safe in either install order, and stay so.

One detail of the swapper: for `startmovie` and `endmovie` HLAE throws the old
handler away rather than keeping it, so those two commands are replaced, not
wrapped. Nothing of ours wraps either.

### 14.9 Landmarks

The shortest byte run that is unique in `.text` at each address (absolute
addresses inside the runs make them build-specific; they locate, they are not
our signatures):

| | pre-Anniversary | 25th Anniversary |
| --- | --- | --- |
| message wrapper (§14.1) | `hw+0x1151d` `e8 de 11 02 00 85 c0 75` | `hw+0x199cc0` `e8 2b 7d 02 00 85 c0 0f` |
| frame reader | `hw+0x1104d` `55 8b ec b8 74 00 01 00` | `hw+0x199d20` `55 8b ec b8 58 02 01 00` |
| 64-byte command read | `hw+0x111c3` `6a 40 52 e8 55 aa 02 00` | `hw+0x199f34` `6a 40 50 e8 b4 e1 02 00` |
| `NextSection` | `hw+0xf36d` `a1 60 e2 f2 02 83 f8 01` | `hw+0x199e85` (inlined) `a1 e0 ea 45 11 83 f8 01` |
| segment start (CD, fade in) | `hw+0xf28d` `55 8b ec 81 ec 80 00 00 00 a1 a0` | inlined in the reader |
| `playdemo` | `hw+0x105fd` `55 8b ec 81 ec 00 01 00 00 a1 7c` | `hw+0x199890` (20 bytes; prologue + cookie) |
| `timedemo` | `hw+0x10b1d` `83 3d 7c 82 d0 02 01 75 47` | `hw+0x19c530` `83 3d 00 cc 24 11 01 75 4f` |
| `viewdemo` | `hw+0x1093d` `55 8b ec 81 ec 04 01 00 00 a1 7c` | `hw+0x19c590` (22 bytes; prologue + cookie) |
| `host_framerate` step | `hw+0x56f86` `d9 05 b0 9d e4 01 d8 1d` | `hw+0x1d43fd` `f3 0f 10 0d 3c b6 31 10` |
| `ClientData` consumer | `hw+0xc010` `55 8b ec 51 a1 70 ed f2` | `hw+0x196cf0` `55 8b ec a1 50 ef 45 11` |

Nothing in `goldsrc-hooks` patches any of these, so there is no `verify_*`
tool for them; the one-off scripts that produced §14 disassembled these
functions, followed the directory pointers, and swept `AfxHookGoldSrc.dll` for
code and vtable addresses, and were not kept.

### 14.10 What is still not surveyed

- `DemoPlayer.dll`'s own reader, the one `viewdemo` uses (§14.1).
- The 436-byte demo-info block's fields, beyond its size.
- Most of `hw.dll`, as before.
