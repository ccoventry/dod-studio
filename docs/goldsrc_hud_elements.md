# HUD elements: the vftable stub and the CHudDoD* element notes

Split out of `docs/goldsrc_hud_suppression.md` (the shared pattern, voice
muting and the per-frame re-apply loop stay there; the crosshair is in
`docs/goldsrc_crosshair.md`). References below point at those
two docs (the shipped spectator bars hide is
`docs/goldsrc_spectator_bars.md`).

Same method as the rest: offline `client.dll` analysis, plus
`goldsrc-hooks/tools/verify_hudelements.py`.

---

## The vftable stub -- the general case

`ds_hud_hide_element <name>` hid any of the nine elements below by name until
#342 retired it: where a stock cvar already does the job, the docs point at
it instead, and the rest went to settings named after what they hide (the
table at the end; the user-facing list is `dodstudio_commands.md`'s "Hiding
HUD parts with the game's own cvars"). The mechanism stays, in
`goldsrc-hooks/src/hudelement.rs`, for `ds_hud_hide_teammate_info`, which
stubs `statusbar`.

The voice mute, the crosshair hide and the spectator crosshair each patch one function for one purpose, and the crosshair hide's
own module doc says why it is not this: patching a function needs no vftable
address and reverts to bytes its own signature already proved were there. Fine
for one element; not a plan for twelve.

`CHud::Redraw` walks a linked list and calls each element's **vftable slot 3**,
`Draw`. `CHudBase::Draw` is `xor eax, eax; ret 4` -- a complete no-op with the
right calling convention, which five of the twenty-two elements already use
unchanged because they never override it.

So hiding any element is **writing that one address into its slot 3**. No
signature, no detour, no stub, no relocation, nothing left mid-instruction.
Showing it again is writing back the dword that was there.

### Why the vftable and not `m_iFlags`

Clearing bit 0 of an element's `m_iFlags` is per-*instance*, which sounds
better. The game writes that field itself from `Init`, `VidInit`, `Reset` and
in some cases `Draw`, so it would have to be re-applied against the game's own
writes. A vftable is written once by the constructor and never touched again.

### Fixed RVAs, verified by name

This is the one module here built on fixed offsets rather than a signature,
because a vftable has no code to sign. What replaces the signature is better
than one: DoD's `client.dll` ships **MSVC RTTI**, so `vftable[-1]` is a
complete object locator whose type descriptor carries the class' decorated
name. Every entry in the table names the class it expects
(`.?AVCHudSayText@@`), and nothing is written until the loaded module agrees.
A wrong build fails loudly, by name.

`goldsrc-hooks/tools/verify_hudelements.py` checks the same thing offline, and
adds the check the DLL cannot make for itself: **completeness**. It finds every
class in the image whose `Init` calls `CHud::AddHudElem` and which overrides
`Draw`, and fails if any of them is missing from the table (or a documented
exclusion). On the shipped `client.dll` that is 22 registering classes, 17 of
which draw -- 10 in the table, plus seven deliberately excluded below.

### The five that are not listed

`CClientEnvModel`, `CHudTextMessage`, `CParticleShooter`, `CVoiceStatusHud` and
`CWeatherManager` do not override `Draw`. They are on the list to receive user
messages and to be ticked, not to draw, so hiding them is already true and
offering it would only invite the question of why it did nothing.

`CVoiceStatusHud` is also the one element with **two** vftables (`+0xabb48` and
`+0xabb24`), because it inherits from both `IVoiceHud` and `CHudBase`; only the
second is the element's. Worth knowing before anyone adds an entry.

### The seven that override `Draw` and still aren't listed

Each of these registers itself and overrides `Draw`, so each would fail the
completeness check above like a genuine miss unless named as an exception.
None of them is a miss, but for three different reasons.

`CHudAmmo` draws (the ammo counter and the weapon-select menu) for real:
disassembly of `client+0x28b00` (`CHudAmmo::Draw`, 2604 bytes) shows every
`FillRGBA`/`SPR_Draw` pair in the function landing after one of its four
`CHud::ShouldDraw(3)` calls, and nothing drawing before the first one. The
stock `cl_hud_ammo` cvar already hides all of it -- unlike
`crosshair`/`r_drawentities`/`cl_lw`, `cl_hud_ammo` is not one of the cvars
`CHud::Redraw` forces back every frame (`goldsrc_crosshair.md` §1), so setting it from a config
actually sticks. `objectives` and `icons` were checked the same way and kept,
because both draw something *before* their own `ShouldDraw` gate. #342's
survey then found that for `objectives` that something is only "Warmup Mode",
which `ds_hud_hide_clan_text` owns, so the stock `cl_hud_objectives`,
`cl_hud_objtimer` and `cl_hud_reinforcements` cover the rest; `icons`' icons
are `ds_map_hide_asset`'s by their `hud.txt` names (#808).

The other five don't draw anything at all, in this build, regardless of any
cvar or hook:

- `CHudDoDCommon::Draw` (`client+0x2c6f0`, 412 bytes) is not the "shared HUD
  backdrop" the name implies. No `FillRGBA`/`SPR_Draw` call anywhere in it --
  instead it fires `+attack;wait;-attack` four seconds after the player you're
  spectating dies (cycling the observer target), copies two per-team gameplay
  flags (paratrooper mode, infinite lives) other elements read, and clears the
  sniper scope after a server-driven camera-view event ends. Confirmed against
  the real DoD 1.3 client source, `whamemer/dod13-client`'s
  `cl_dll/dod_common.cpp` -- `CHudDoDCommon::Draw` there matches the
  disassembly instruction for instruction. Live testing this element bore
  that out: nothing observable changed either way, because there was nothing
  to see.
- `CHudDoDMap::Draw` (`client+0x2e560`) is `mov eax, 1; ret 4` -- eight bytes,
  no calls. The overview map is rendered some other way entirely; not yet
  found, plausibly VGUI2 like the scoreboard. *(Update: the map's placement is
  cached geometry in `.data`, not drawn by a `Draw` override, and
  `ds_hud_overview_layout` (`goldsrc-hooks/src/overview_map.rs`, see
  `docs/goldsrc_client_dll_survey.md` §5) moves and resizes it. Hiding it
  outright is still not done.)*
- `CMortarHud::Draw` (`client+0x3e720`) calls one `gHUD` helper that checks a
  flag byte and an observer sub-mode value, then returns a plain boolean.
  Neither function contains a `FillRGBA` or `SPR_Draw` call. There is no
  mortar aiming HUD in this build to hide.
- `CHudSpectator::Draw` (`client+0x38000`) is 45 bytes ending in a real
  `ret 4` immediately followed, with no padding, by an unrelated function --
  a naive linear disassembly scan folds the two together and badly overstates
  the size, so measure carefully if re-checking this one. The real function
  checks observer mode and conditionally calls a method on what looks like a
  VGUI2 interface pointer, plausibly telling a panel to hide, but never draws.
- `CHudScope::Draw` (`client+0x46590`, 22 bytes) reads one flag and one
  observer-mode global, then unconditionally returns 1. The `ScreenFade` in
  `CHudScope::Think` (vftable slot 4) is only the black blink when a `Scope`
  message changes the rifle. The scope itself is
  `CHudScope::DrawTriApiScope` (`client+0x46690`): the rifle's `scope_*.spr`
  as four TriAPI quads, refused outright while a demo plays
  (`IsPlayingback()`, `+0x46701`), which is why no demo showed it.
  `ds_hud_show_scope 1` (off by default, #1770) lifts that gate, so the scope shows in a
  POV demo whenever the recorder zoomed, and in-eye it gives the watched
  player's rifle instead of the Springfield DoD forces there (#307,
  `goldsrc-hooks/src/demo_scope.rs`). Hiding it needs nothing: it already
  draws only on request.

Writing `CHudBase::Draw` over a function that already draws nothing changes
nothing observable, so offering these five would only mislead.

One more is excluded for a third reason -- it draws for real, but nothing has
ever been seen to make it draw:

- `CHudStatusIcons::Draw` (`client+0x471c0`) loops over four icon slots and
  calls `SPR_DrawAdditive` for any that hold a sprite handle -- a genuine
  draw, unlike the five above. What populates a slot is the `StatusIcon` user
  message (`(enable byte, icon-name string, [r,g,b] if enabling)`, confirmed
  against `client.dll` itself via `MsgFunc_StatusIcon`/`EnableIcon`, not just
  source). That message never appeared in 661 real demos checked: the local
  test library, four demos purpose-recorded trying to trigger it, and 622
  more from a full install scan. The one lead disassembly turned up --
  `EnableIcon`'s `strstr(name, "grenade")` hack that plays `weapons/timer.wav`,
  suggesting a grenade-cook countdown icon -- doesn't hold up: that sound file
  doesn't exist in any install, and `sprites/hud.txt` has no sprite registered
  under the plain name `"grenade"` for `GetSpriteIndex` to resolve against.
  Excluded because there is nothing left to test it against, not because it
  is proven dead the way the five above are.

### `CHudVGUI2Print`: what draws through it

`CHudVGUI2Print` has two queueing methods and a drawing method. Only the
queued text went through the vtable slot the old `vgui2print` hide stubbed:

- `CHudDoDCommon` (key `Dod_mg_reload` -- "Deploy your machine gun to
  Reload!") calls a *queueing* method (`client+0x3a990`, `__thiscall`, six
  stack arguments, `ret 0x18`) that only writes text/position/color/expiry
  into `CHudVGUI2Print`'s own fields; the pixels are drawn later, when
  `CHudVGUI2Print::Draw` runs and reads that state. That call
  (`client+0x3c011`) is the only one that queues `Dod_mg_reload`, so since
  #342 `ds_hud_hide_mg_hint` (`ds_hud_hide_hints` until #1819) points it
  at a filter that drops the prompt
  (`goldsrc-hooks/src/mg_reload_hint.rs`) and leaves the rest of the element
  drawing.
- A second queueing method (`client+0x3a830`, the same fields) takes every
  centre-print: each `HUD_PRINTCENTER` `TextMsg` (`MsgFunc_TextMsg`'s
  destination-4 branch, `client+0x4c3e9`), which includes the spectator
  camera mode's name (`CHudSpectator::SetModes` calls `MsgFunc_TextMsg`
  directly), and the clan-match countdown (`DrawClanTimer`,
  `client+0x2d3f7`). `CHudVGUI2Print::Draw` (`client+0x3aa10`) draws these
  too. The narrow switches are `ds_hud_hide_center_text` (server centre
  text), `ds_spec_hide_text` (the camera mode's name) and
  `ds_hud_hide_clan_text` (the countdown).
- `CObjectiveIcons` (key `clan_warmup_mode` -- "Warmup Mode") calls a
  *drawing* method (`client+0x3a3f0`) that renders immediately via a shared
  low-level helper (`client+0x3a4b0`) at a fixed address, never touching
  `CHudVGUI2Print::Draw` or its vtable slot.
- `CHudMenu::Draw` calls that same low-level helper directly too, for its
  own rich-text menu list (`\`-prefixed color/newline escape codes,
  word-wrapped one call per word).

### Text menus

`CHudMenu` draws only `ShowMenu` text menus: DoD's voice-command menus and
server plugin menus (AMX Mod X menus, votes). The team and class menus are
VGUI2. `dod.dll` sends no `ShowMenu` but the nine voice menus, so every other
one is a plugin's. Both are hidden by clearing `HUD_ACTIVE` on the element
after the game handles the message, not by stubbing `Draw`, so a recorded
number press still goes to the menu rather than to weapon selection:
`ds_hud_hide_command_menus` the voice menus, `ds_hud_hide_plugin_text` the rest
(`goldsrc-hooks/src/voice_menus.rs`).

### Where each element went (#342)

| element | what it draws | hidden now by |
| --- | --- | --- |
| `saytext` | chat | stock `hud_saytext_internal 0`: `CHudSayText::Draw` (`+0x459e0`) tests it first and draws nothing at 0, the same reach the stub had. Registered with flags 0, so not saved. `ds_hud_chat_move_up` moves it (`chat_position.rs`, #266) |
| `objectives` | objective icons and capture bars, the objective timer, the reinforcement clock, "Warmup Mode" | stock `cl_hud_objectives 0` (icons), `cl_hud_objtimer 0` (timer), `cl_hud_reinforcements 0` (clock, never drawn while spectating); "Warmup Mode" is `ds_hud_hide_clan_text`'s. All three are `FCVAR_ARCHIVE` |
| `deathnotice` | the kill feed | stock `hud_deathnotice_time 0`: `MsgFunc_DeathMsg` stamps each new notice to expire that many seconds on, and `Draw` drops an expired one before drawing it. Notices already on screen keep their time. `FCVAR_ARCHIVE` |
| `icons` | MG deploy, capture area, blood, bandage, TNT, marker arrow (`CHudDodIcons`, one 1507-byte `Draw`, which is why #288 and #289 were one switch) | `ds_map_hide_asset add icon_mg_deploy` / `icon_blood` / `icon_bandage` / `hud_mapmarker`, `sprites/tnt.spr`, and the capture area's sprite by path |
| `message` | every `HudText` message | `ds_hud_hide_map_text`, `ds_hud_hide_plugin_text`, `ds_hud_hide_clan_text`, `ds_spec_hide_text`, `ds_spec_hide_hltv_messages` |
| `statusbar` | the aimed-at teammate's name and health | `ds_hud_hide_teammate_info` (this mechanism). `CHudStatusBar::Draw` (`+0x477a0`) returns at once while spectating (`+0xe88d4`) or dead, so the line only ever shows for a living POV player's teammate |
| `menu` | `ShowMenu` text menus | `ds_hud_hide_command_menus`, `ds_hud_hide_plugin_text` (above) |
| `train` | tram controls | nothing: no map in use has trams |
| `vgui2print` | queued centre text and the MG reload prompt | `ds_hud_hide_center_text`, `ds_spec_hide_text`, `ds_hud_hide_mg_hint` (above) |

The objective-icons element is coarser than its name suggests:
`CObjectiveIcons::Draw` also owns the reinforcement-wave countdown clock (a
separate, internally-gated block inside the same function, distinct from
`CHudDodIcons`'s own reinforcement icon). The stock cvars split them, which
the stub could not.

None of this reaches the VGUI2 spectator bars (`goldsrc_spectator_bars.md`)
or the auto-help panel (#286, `ds_hud_hints_follow_ah`, #1819): those are not HUD
elements. Nor the overview map, a mortar aiming HUD, or the sniper scope --
see the five exclusions above, none of which turned out to be drawn by any
`Draw` override at all.
