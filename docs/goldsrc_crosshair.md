# The crosshair: hiding it, and matching it while spectating

`ds_hud_hide_crosshair`, the crosshair half of `ds_spec_match_pov`,
each player's crosshair from Studio's Players table (§3),
`ds_hud_crosshair_scale` (§4) and the drawn border (§5).
Split out of `docs/goldsrc_hud_suppression.md` (which holds the shared
patch-instead-of-edit-a-file pattern and the per-frame re-apply loop, there §4
and §1). Same method and verification: offline analysis of DoD 1.3's
`client.dll`, checked by `goldsrc-hooks/tools/verify_voice_crosshair_offsets.py`
and `verify_spectator_crosshair_offsets.py`.

§2 is the odd one out: it puts something *back* rather than taking it away. It
lives beside §1 because it patches the same function, and because the reason it
is needed at all is the fork §1 had to map.

---

## 1. `ds_hud_hide_crosshair`

### Why the stock cvar is not enough

DoD registers a `crosshair` cvar. Setting it to 0 appears to work for one
frame. `CHud::Redraw` **silently forces the value back** every frame — it is
one of three cvars in that enforcement block
(`docs/goldsrc_client_dll_survey.md` §8, step 3). The other two in the same
block, `r_drawentities` and `cl_lw`, do not merely reset: they quit the game,
which is why `native/src/game_config/cfg_scan.rs` refuses them as typed commands.

So the gap is not "there is no setting". It is "the setting is overwritten
before it can take effect".

### The patch

`CHudDoDCrossHair` is an ordinary HUD element, reached through `CHud::Redraw`'s
element walk with `Draw` in vftable slot 3. Its `Draw` begins:

```asm
client+0x2cd20  mov  eax, [esp+4]      ; 8B 44 24 04
client+0x2cd24  push esi               ; 56
client+0x2cd25  push eax
client+0x2cd26  mov  esi, ecx
client+0x2cd28  call client+0x2d2b0
```

Writing `33 C0 C2 04 00` over the first five bytes makes it
`xor eax, eax; ret 4` — **byte-for-byte `CHudBase::Draw`**, the do-nothing base
implementation at `client+0x21940` that every element inherits and most
override. The element stays in the list, still gets called, and does what an
element that draws nothing does. Reverting restores the five bytes the
signature already proved were there.

### Why the function and not the vftable

Issue #265's idea — write `CHudBase::Draw`'s address into vftable slot 3 — is
one dword and cheaper. It also needs the vftable's address at runtime, which
means resolving RTTI in the loaded module or signature-matching the constructor
that stores it. Patching the function needs neither. The general
`dodstudio_hudelement` command in #265 (shipped as `ds_hud_hide_element`, retired in #342, see `docs/goldsrc_hud_elements.md`) was a separate thing; this is not it and
did not block it.

### Both the POV and the spectator crosshair

One function draws both, and the stub is at its first instruction, so both die.
`Draw` branches on the observer-mode global at `client+0x1e88d4`:

| observer mode | what happens |
|---|---|
| `0` (not spectating) | the POV crosshair — **the only path that reads the `crosshair` cvar** |
| `3` or `4` | `client+0x2d1f0`, the spectator crosshair (roaming and in-eye in HL's numbering) |
| anything else | nothing is drawn |

**This answers the open question in #219.** POV and HLTV first-person differ
because the spectator branch never consults the `crosshair` cvar. Even if
`CHud::Redraw` were not forcing the value back every frame, `crosshair 0` could
not have hidden the spectator crosshair — no code path reads it there.

### What is not covered

DoD also calls the engine's own `pfnSetCrosshair` (`gEngfuncs[13]`) from its
weapon-sprite code, once with a null sprite (clearing it) and once with a real
one. That is a second, engine-drawn crosshair, this does not touch it, and
whether it is ever visible has **not** been established. A live test settles it
in seconds: if anything is still on screen with this set to 0, that is what it
is.


---

## 2. The spectator crosshair (`ds_spec_match_pov`)

> This had a cvar of its own, `dodstudio_match_pov_crosshair`, until
> 2026-10-01. It is now one of the things `ds_spec_match_pov` turns
> on. Where the text below says `dodstudio_match_pov_crosshair`, read
> `ds_spec_match_pov`.

The other half of §1's finding. Mapping the fork to prove the hide covered both
crosshairs also showed *why* they never look alike:

```text
mode 0        POV. Reads cl_xhair_style. Non-zero -> client+0x2ced0, which
              draws a 64x64 tile out of customXHair.spr. Zero -> the HUD
              sprite list's crosshair at client+0x2cda0.
mode 3 or 4   client+0x2d1f0. Hardcodes crosshairs.spr and a 24x24 rect, and
              reads no cvar at all.
```

So a custom crosshair set up for play is simply absent while spectating, and
what you get instead is a 24x24 tile of a 128x128 sprite — 576 pixels to make a
crosshair out of.

### Nothing needs loading

`CHudDoDCrossHair::VidInit` loads **both** sprites unconditionally:

```asm
client+0x2cc82  call pfnSPR_Load     ; "sprites/crosshairs.spr"
client+0x2cc88  mov [esi+0x60], eax
client+0x2cca0  call pfnSPR_Load     ; "sprites/customXHair.spr"
client+0x2cca6  mov [esi+0x74], eax
```

The custom sprite's handle is already on the object, unused on this path.

### Five fields in one 57-byte span

```asm
client+0x2d205  mov dword [ecx+0x64], 0x18   ; left   = 24
client+0x2d20c  mov dword [ecx+0x6c], 0      ; top    = 0
client+0x2d213  mov dword [ecx+0x68], 0x30   ; right  = 48
client+0x2d21a  mov dword [ecx+0x70], 0x18   ; bottom = 24
...
client+0x2d23b  mov eax, [ecx+0x60]          ; the sprite handle
```

`0x60` becomes `0x74`, and the four immediates become the selected tile.
Swapping the handle alone would sample a 24x24 corner out of a 256x256 sprite;
changing the rect alone would sample off the end of a 128x128 one. One change,
one patch, one signature.

### The grid is DoD's, not ours

`client+0x2ced0` — the POV path — computes its rect as:

```text
if (style > 16) style = 16;
style--;
col = style % 4;  row = style / 4;
left = col << 6;  right  = (col + 1) << 6;
top  = row << 6;  bottom = (row + 1) << 6;
```

A 4x4 grid of 64x64 tiles, which is exactly how the shipped `customXHair.spr`
is laid out (256x256, one frame, sixteen crosshairs — read straight out of the
`.spr`). `spectator_crosshair::tile_rect` reproduces that arithmetic rather
than inventing a layout, so the spectator view gets the *same* tile the player
sees, whatever they set.

`cl_xhair_style 0` is not tile 0: zero sends the POV path to a different
function entirely, the red crosshair below.

### `cl_xhair_style 0`: POV's red crosshair (#308)

`client+0x2cda0` draws POV's default crosshair: five `SPR_DrawHoles` blits (a
dot and four arms) out of `dodcross.spr`, through `hud.txt`'s
`cross_style_2_dot`, `_horiz` and `_vert` rects, with a gap between the dot
and the arms that it asks `client+0x2cfb0` for once a frame. The red is the
sprite's own; the tint is white.

The spectator branch never reaches it, so for style 0 the span's first eight
bytes become a tail call into it:

```asm
client+0x2d205  add esp, 0x10        ; undo the spectator draw's sub esp
client+0x2d208  jmp client+0x2cda0   ; its ret returns to Draw
```

`ecx` still holds the HUD object there, which is all the draw takes, and the
gate before the span runs first, so the zoom skip and the hide above work for
it unchanged. The rest of the span keeps its stock bytes. A Players-table
crosshair for the player on screen (§3) wins: the span keeps the stock rect
for `player_crosshair` to swap.

**The gap follows the spectated player.** `client+0x2cfb0` (matched against
dod13-client's `GetCrossHairWidth`):

```text
cl_dynamic_xhair < 1                       -> 4, fixed
weapon 13-16 (grenades), 29-31 (rockets)   -> 4, fixed
spread = deployed ? alt : base             (IsInMGDeploy: bipod or sandbag)
speed > 105 u/s: spread += moving
target = 2 + trunc(200 * spread)
[this+0x98] steps toward target by at most 3 px a frame
```

`base`, `moving` and `alt` are the weapon's row of `P_WpnInfo` (`.data+0xca210`,
0x15c bytes a row; the row's viewmodel path is at +0x20 of the row, the floats
at +0x150). All three inputs are things a spectator sees, so this is not
prediction-only state: `crosshair_gap.rs` points the draw's gap call
(`client+0x2cda9`) at a hook, and while spectating `spectator_crosshair_gap.rs`
works the gap out for the watched player. In a POV demo the hook runs the
game's own function with the recorded velocity when
`ds_hud_crosshair_follow_dynamic` is on (below); in live play it is
the game's own, untouched.

| input | POV | spectated, from |
| --- | --- | --- |
| weapon | the local weapon id | the viewmodel, matched to the table row's own viewmodel path |
| deployed | `g_iUser3 == 2` (prone with the bipod down) or the sandbag flag | body `bipod_*` / `sandbag_*` |
| speed | the local predicted velocity, 3D (in a POV demo, the recorded one) | horizontal origin change over the newest 0.3 s of snapshots |

**Deployed is not prone.** A prone rifleman keeps their standing gap; only the
bipod and the sandbag swap `base` for `alt`.

The gaps, worked from the table (`2 + trunc(200 * spread)`):

| weapon | resting | moving | deployed |
| --- | --- | --- | --- |
| Garand, M1 Carbine, K43 | 5 | 25 | - |
| Thompson, MP40, STG44, Grease gun, Sten | 7 | 27 | - |
| Colt, Luger, Webley | 9 | 29 | - |
| K98, Enfield | 4 | 34 | - |
| BAR, FG42, Bren | 7 | 27 | 5 or 6 |
| MG42 | 42 | 62 | 7 |
| MG34, .30 cal | 42 | 62 | 5 or 6 |

"5 or 6": 0.02 as a float is 0.0199999995, so `200 * 0.02` truncates to 3 at
the x87's double precision and rounds to 4.0 at single. The hook reads the
x87 control word on the HUD's thread and works it out at the game's precision;
`ds_debug_status` says which.

Where it can differ from POV: the speed is the horizontal origin change, so a
stair step (18 units up in one snapshot, while the game's own velocity stays
level) does not widen it, and neither does a plain fall, which POV's 3D
velocity would. The easing runs per frame, as in POV, so the arms move at the
frame rate in both.

**A POV demo widens it too, with `ds_hud_crosshair_follow_dynamic 1`
(`pov_crosshair_gap.rs`, off by default, #1823).** The game reads the
speed from the velocity at `client+0x1080f8`, and its one writer is
`HUD_WeaponsPostThink` (`client+0x12360`), copying in the client's own
prediction, which does not run while a demo plays. So the stock game keeps a
POV demo at the resting gap however fast its recorder runs: warchyld's K43 in
`wsod25_grp2_h1_warchyld` stayed at 4 to 6 px over 40 s of the first round's
rush (326 frames with the crosshair), where the spectated view of them in
`wsod25_grp2_h1_hltv` opened to 25 px whenever they ran. The weapon (the HUD's
`CurWeapon`) and the deploy terms (`g_iUser3` and the sandbag flag, from the
recorded entity state) are recorded and always showed.

At the default `0` the hook leaves the call alone and a POV demo keeps that
stock resting gap: a moving crosshair changes the demo's look (docs/hook_setting_rules.md,
"Stock look by default"). While a POV demo plays with the setting on, the
gap call goes to a hook that puts the view's
velocity (`ref_params_s.simvel` at `V_CalcRefdef`, the recorder's predicted
velocity as recorded) in that slot for one call of the game's own function,
then puts the old value back. Everything else is the game's: the weapon
table, the fixed 4 px for grenades, rockets and `cl_dynamic_xhair 0`, the
3D speed, the easing and the x87's precision. Live play and HLTV demos
never reach it. The same 40 s now open to 25-26 px while they run, ease 3 px a
frame, settle at 5 at rest and hold the fixed 4 on a stick grenade, frame for
frame with the spectated view of them; `cl_dynamic_xhair 0` holds 4 (4 to 5
measured) as before. As for §2's hides, both views follow live play.

Measured on both builds with `game_probe.py` clips (5 fps, frame-locked) and
a scan of each frame for the first red pixel of each arm: resting 5 px, running 25 px, a stick
grenade the fixed 4 px, a K98 34 px moving, the Colt 9 and 29.

### When it is hidden

The spectator branch draws its crosshair whenever the camera is in a player's
eyes. The player's own view does not: `ShouldDrawCrossHair` (`client+0x2d0e0`)
hides it while the gun is lowered and for weapons that have none. With
`ds_spec_match_pov 1` the spectated view hides it in the same states
(#310).

**The reference is the game being played, not a POV demo.** The two differ.
Recording POV demos to frames and looking for the crosshair in each one
(about 13,000 frames, six demos) gives:

| state | playing live | in a POV demo | spectated, with the switch |
| --- | --- | --- | --- |
| sprint key held and moving | hidden | hidden, to the frame | hidden |
| in the air after a jump (not a plain fall) | hidden | **shown** (2 of 35) | hidden |
| going prone, getting up | hidden | hidden 1.53s from the start | hidden 1.5s |
| prone and moving | hidden | hidden, to the frame | hidden |
| on a ladder | hidden | hidden | hidden |
| knife, spade, Springfield, scoped K98, scoped Enfield | hidden | hidden | hidden |
| MG42, MG34, .30 cal not deployed | hidden | hidden, back the instant it deploys | hidden |
| dead | hidden | hidden | hidden |
| 0.5s after drawing a weapon (0.8s K43, 0.68s Colt, 1s Webley and rockets) | hidden | **shown** (4 of 706 frames hidden) | hidden |
| switching to or from a grenade | shown | shown | shown |
| reloading | hidden | **shown** (0 of 75) | hidden |
| 1.6s after a bolt rifle's shot | hidden | **shown** (0 of 132) | hidden |

The four that differ are driven by the player's own client predicting their
weapon and their jump (`flBoltHideXHair`, `g_iinjump`), and none of that runs
while a demo plays. Shown both, the user chose live play (2026-10-01). Until
then this matched the POV demo; that version is #556's second commit.

The switch times come from dod13-client's `dlls/wpn_shared/*.cpp`: most
weapons deploy through `DefaultDeploy` (0.5s), and the `TimedDeploy` ones set
their own. Switching *from* a grenade would start the timer by the code, but
the user saw no hide either way when playing, so neither direction starts it.

Every state it does hide is read from what an HLTV demo carries for each
player (`anim_fix/crosshair_rule.rs`):

| POV's test | read from |
| --- | --- |
| sprint key and a move key | gait `dod_sprint`. On the same player in their POV demo and the HLTV demo of that half, the HLTV gait matched their sprint key 99.7% of the time |
| jump | body `jump`, from take-off until landing |
| weapon switch | the viewmodel changing, plus the weapon's switch time |
| reload | the body playing a `*_reload` sequence |
| bolt cycle | a shot from the K98 or Enfield, then 1.6s |
| prone transition | 1.5s from the body entering `get_down` / `get_up` (those run 1.3s and 2.0s, so neither length is the answer) |
| prone and a move key | gait `prone_forward`. Gait `dod_crawl` is the *crouched* walk and hides nothing |
| ladder | `movetype` 5 |
| weapon | the third-person model held |
| machine gun deployed | body `sandbag_*` / `bipod_*` |

Where it is not exact: crawling can read up to half a second long (the gait
stays `prone_forward` while the player slides to a stop); fully underwater
and the scoped FG42 while zoomed are left out, because nothing replicated says
so reliably.

The hide costs no new hook. The spectator draw (`client+0x2d1f0`) already has
a gate of its own, 13 bytes just before the rect: it skips the crosshair while
the view is zoomed (`0 < fov < 90`). While the player's own view would have no
crosshair, those 13 bytes become a jump to the same exit; when the state ends,
the stock bytes go back.

That zoom gate is why a zoomed sniper in-eye shows no crosshair with or without
`ds_spec_match_pov`, and with `ds_hud_show_scope 0` the middle of the view is
empty, as in the stock HLTV view. Seen in game on both builds (#1776):
`wsod25_grp4_h2_hltv` from 10:18, in-eye on the scoped K98 player, with both
settings at 0 and with Match POV on. Unzoomed, stock draws the `+` and Match POV
hides it, as POV shows none for a sniper rifle; zoomed, neither draws one.

An empty rect does **not** work, and was the first attempt: the engine takes a
rect with no size to mean the whole sprite, so all sixteen tiles of
`customXHair.spr` appeared below and right of the screen centre.

To check it against a recording: `goldsrc-hooks/tools/crosshair_frames.py`
finds the crosshair in recorded frames, and compares them with the hook's own
trail (`hook`) or with a POV demo's state from
`analysis/examples/crosshair_pov_probe.rs` (`pov`). It looks at the screen
centre only, which is how the whole-sheet draw got past it at first; look at a
frame too. On `monday-wsod25_r07_m1_h1_hltv`, in a stretch where the spectated
player sprints, goes prone, crawls and gets up, the frames and the trail agree
on 884 of 919 (pre-Anniversary) and 929 of 967 (25th Anniversary); every miss
is the one frame at a change.

### It loses to §1, by construction

`ds_hud_hide_crosshair` stubs `Draw`'s prologue, so neither branch runs. This
patches instructions *inside* a function that is then never reached, so hiding
wins with no interlock written anywhere.

### What this does not answer

#219 asks why the POV and HLTV first-person crosshairs differ. §1 found half of
it — the spectator branch never reads the `crosshair` cvar. This is the other
half: it never reads `cl_xhair_style` either. The third was *when* it draws,
answered above. The accuracy spread the red crosshair shows turned out to be
weapon, deployed and speed only, all of which a spectator sees (#308, above);
the one input it approximates is the speed.

---

## 3. Each player's crosshair (Configuration > Players, #428)

`ds_player_overrides 1` and a crosshair in Studio's Players table give
the crosshair on screen a sprite and tile per player: the in-eye target's
whenever the in-eye camera is up (`spectator_target::in_eye_target`), in an
HLTV demo and in a POV demo whose dead recorder watches a teammate (#1321),
else the recorder's in a POV demo.
`goldsrc-hooks/src/player_crosshair.rs`.

### No patch: the sprite calls are already hooked

Both branches of §1's fork draw through the engine's sprite API: `SPR_Set`
with the handle, then one `SPR_Draw*` with the rect, centred on the screen.
`hud_sprites.rs` (#808) already redirects those five pointers in client.dll's
own `gEngfuncs` copy, so a draw can be changed as it happens without touching
`CHudDoDCrossHair` or `hw.dll`. client.dll is byte-identical across installs,
so there is no per-build table.

A draw is the crosshair's when its sheet is `customXHair.spr` (only this
element uses it: the POV tile path, and the spectator path under
`ds_spec_match_pov`), or when it is exactly the stock spectator rect of
`crosshairs.spr` (left 24, right 48, top 0, bottom 24) while the in-eye camera
is up. Then the hook sets the table's sprite, draws its tile -- §2's
`tile_rect`, DoD's own 4x4 grid of 64x64 -- moved by half the size difference
so its centre stays where the game centred its own rect, and sets the game's
handle and colour back for whatever draws next.

### Loading the sprite

Once per level, from `HUD_Frame`, with the engine's `SPR_Load` (past the
hook, so it doesn't count as the HUD reloading): handles are reused across a
level load, and the HUD's own load of `customXHair.spr` in `VidInit` is the
signal to load again. The file is checked first (in the `-addons` folder, then
the game folder; `IDSP`, version 2), so a missing or broken sprite is said in
the log and the game's crosshair stays, rather than the engine meeting it.

Studio's crosshair lists read the same two folders (`player_overrides::list_sprites`,
the addon's copy first). The Players tab's **Add a crosshair file…** (#842)
takes the `customxhair.spr` Vertex's crosshair creator downloads, alone or
from its ZIP, and copies it to `<game>_addon\sprites\customxhair-<name>.spr`
(`native/src/crosshair_import.rs`): never into the game folder, and never
over a file already there.

### What it leaves alone

When the crosshair shows. `ShouldDrawCrossHair`, §1's stub and §2's gate all
decide whether a draw happens; this only changes what an existing draw draws.
In a POV demo with `cl_xhair_style 0`, DoD draws its classic dynamic
crosshair (`client+0x2cda0`), which has no `customXHair.spr` tile, and the
table's crosshair does not appear.

The draw path reads three atomics; the decision (the player, their row, the
handle) is made once a frame in `HUD_Frame`.

---

## 4. `ds_hud_crosshair_scale` (#1335)

Every crosshair draw is a small rect's pixels, and a `customXHair.spr`
tile is 64x64, so at 2560x1440 no crosshair can pass 4% of the frame's height.
Vertex's creator stops at the tile too: fully cranked, the arms reach the
tile's edge and leave no room for a border.

`crosshair_scale.rs` wraps each of the crosshair's draws in `gl_zoom`, the
modelview zoom the kill feed's scale uses, about the screen's centre. Both
paths in §1's fork centre on that point, so one centre serves the tile, the
spectator rect and all five pieces of the red crosshair, whose gap scales with
it. The zoom sits in `hud_sprites::draw_through`, around §3's swap, so what is
drawn and when are decided as before, and §1's hide and §2's gate still win.

### The engine's sprite draw is not pixel for pixel

The game's own draw, at any scale and on both builds, does not put a rect's
texels on its pixels. For a draw of a `w`-px rect at `(x, y)` the engine draws
a `w`-px quad from `(x + 0.5, y + 0.5)`, textured from half a texel inside the
rect's left edge to half a texel inside its right, so `w - 1` texels cover
`w` px with linear filtering. Screen point `p` (pixel `px`'s middle is
`px + 0.5`) samples texel coordinate `0.5 + (p - x - 0.5) * (w - 1) / w`,
where texel `j`'s middle is `j + 0.5`. So a 64x64 tile:

- draws a pixel bigger than its art, and about every second pixel is a
  near half-and-half blend of two texels (a 23-px crosshair came out 24 px,
  with a 1 px black outline smeared over 2 px);
- has its middle half a pixel down and right of the centre the game gave
  it: texel 32's middle lands on the corner (1281, 721) at 2560x1440, not
  on pixel (1280, 720). The game centres the tile at (1248, 688), so texel
  32 should be pixel 1280.

Measured from `customxhair-diceWSOD2.spr` captures at scale 1: every blend
checked matches the formula to within 0.02 (tile 7's left tip predicts 0.76
of the pink and measured 0.77), the same on the 25th Anniversary and the
pre-Anniversary builds.

The colours alone cannot tell this draw from a quad at `(x, y)` textured
over texels 0 to 63: both give the same picture. The alpha test can. With
the fix below zoomed about `(x, y)`, every colour texel landed exactly, but
each pixel's sample sat `1 / (2w)` of a texel past its texel's middle, and
with `gl_spriteblend 0` the alpha test let that sliver of the next texel
through: every left and top edge of the art grew one black pixel, and no
right or bottom edge did. Moving the zoom's point right and down showed the
only point with no extra pixel on any side at 1/128 px past `(x, y)` for a
64-px tile, `0.5 * (1 - 63/64)`: the zoom about `(x + 0.5, y + 0.5)`, the
quad's own corner. 1/256 px still grew the left and top pixels and 1/64 px
grew the right and bottom ones instead (POST, `gl_spriteblend 0`). With
`gl_spriteblend 1` (blending, no alpha test) the sliver is invisible, so
PRE's default showed no extra pixel either way.

### The fit, and the zoom about the centre corner

With `ds_hud_crosshair_pixel_perfect 1` (off by default, #1740),
`crosshair_scale.rs` zooms every crosshair draw, at the game's size too, by
`(w - 1) / w` across and `(h - 1) / h` down about `(x + 0.5, y + 0.5)`, the
rect it draws being the one that is drawn (the Players table's 64x64 tile
when §3 swaps it, the stock spectator's 24x24, each red crosshair piece's
own). Texel `j` then lands on the middle of pixel `x + j`: the art draws at
exactly its own pixels, an odd-sized crosshair centred on texel 32 centres on
pixel (W/2, H/2), and an even one on that corner. The rect's last texel row
and column (texel 63 of a tile) are no longer drawn; the creator's tiles
leave them clear, but `dodcross.spr`'s pieces don't: its arms are 10 texels
of red end to end, so the red crosshair now draws 9 px arms 1 px thick
(before, 10 px smeared over two rows at about 67%), a 1 px dot on
(W/2, H/2) and four equal gaps of `gap - 1` px (before, `gap - 2` left and
top, `gap - 1` right and bottom). Which edge texel drops depends on how the
GPU settles pixels exactly on a quad's edge: measured on NVIDIA only; a GPU
that settles them the other way drops texel 0 instead, which leaves the
tiles exact but the red crosshair's gaps a pixel uneven.

At a scale above 1 the zoom is about the centre corner (W/2, H/2), which
keeps even-sized art where it is; odd-sized art (centred on texel 32's
middle) moves (S - 1) / 2 px right and down as the scale grows, as it did
before the fit (1.5 px at 4, 3.5 px at 8). Its sampling stays mirror
symmetric either way.

`ds_hud_crosshair_pixel_perfect 0`, the default, leaves the fit off (#1740):
at scale 1 the crosshair is the engine's untouched draw (no GL call at all,
so it is the draw without the hook), and at any other scale that draw zoomed
about the point its middle sits on, half a pixel down and right of the
centre corner, so the middle lands on the corner and a sheet's border comes
out as thick on every side, as #1348 had it. The fit is opt-in because it
changes the game's look, and it takes away what `gl_spriteblend 0`
does to a crosshair. With blending (`gl_spriteblend 1`) the stretched draw's
in-between pixels are half see-through and the crosshair looks soft; with the
alpha test (`gl_spriteblend 0`) every in-between pixel whose alpha passes
draws at full strength, so a 1 px line draws about 2 px thick: the bolder
crosshair players set it for, and that bold look needs the fit off. Fitted
at scale 1, each crosshair pixel is one screen pixel, so there is nothing to
blend and `gl_spriteblend` does nothing to the crosshair: both values draw
the same picture. At a bigger scale the fitted art is stretched again and
`gl_spriteblend` applies again (below). Measured at 1920x1080 on both builds
(`k4-ktps9w1-gskill-axis`, the red `cl_xhair_style 0` crosshair and a
`customxhair.spr` tile with a black border): fitted, the red arms are 1 px
and identical at 0 and 1; unfitted, 2 px and solid red at 0, 2 px and
see-through at 1; the tile's border unfitted is solid black at 0 and a grey
blur at 1. #467's sprite-upload patch (`ds_view_fix_dark_sprites`) plays no part: with it off and
`gl_spriteblend 0` from launch (PRE), the same draws look the same.

With the fit on (`ds_hud_crosshair_pixel_perfect 1`), measured at scale 1
on both builds (`wsod25_grp5_h1_m00cat` and
`wsod25_grp5_h1_hltv`, 2560x1440): tiles 6, 8 and 9 of
`customxhair-diceWSOD2.spr` (27, 23 and 25 px) and tile 8 of
`customxhair-diceWSOD.spr` draw every colour and black texel on its own
pixel with no blend and nothing outside the art, the odd ones centred on
pixel (1280, 720) and the even one on that corner, with `gl_spriteblend` 0
and 1. Before, the same tiles came out 24, 26, 28 and 33 px with 76 to 88
blended pixels each. The stock spectator `+` of `crosshairs.spr` (POST: 13
px, 1 px lines) drew as 36 px, every line 2 px thick, and now as its 13; the
spectator's matched `customXHair.spr` tile and the Players table's swapped
tile draw exactly too. PRE's crosshair sits 9 px lower than POST's (pixel
row 729 at 1440p) and PRE's `crosshairs.spr` is its own smaller `+`; both
draw exactly. The red `dodcross.spr` pieces get the same fit by their own
rect sizes but no capture caught them.

With the fit on, at any other scale S it is folded into the zoom: the draw is
fitted, then zoomed S times about the screen's centre corner (W/2, H/2).
Fitted, the tile's middle (texel 32's left and top edge, the corner the
creator draws its crosshairs about) is exactly on that corner, so it stays
there at any scale and the crosshair mirrors both ways (#1348). With the fit
off, the zoom is about the point the unfitted middle sits on, half a pixel
down and right of the corner, so that middle lands on the corner: on each
axis `to = c + S * (from - c - 0.5)` where the fitted draw has
`to = c + S * (from - c)`. A zoom about the corner itself puts the unfitted
middle `0.5 * S` px off (1 px at 2, 4 px at 8), and at 1.25 it had left a
sheet's 1-texel border 1.5 px on the top and left and 2.3 px on the bottom
and right (#1348; back for a while in #1757's first version).

Away from scale 1 linear filtering still blends: at 2 every pixel samples a
quarter-texel from a texel's middle, so each texel edge is a 25% blend, and
at 0.7 a 2-texel arm covers 1.4 px. Measured on tile 8 of
`customxhair-diceWSOD.spr`: at 1.5 and 2 the arms' tips now come out the
same as their sides (1.5: 2 black px then 49% colour at both, where the
tips were 1 px then 7% before), and at 0.7 the tip's pixel inside the black
fell from 73% colour to 50% while the sides stay full colour. Every edge at
0.7 lands at a different fraction of a pixel, so its tips cannot match its
sides under linear filtering; it mirrors both ways. Drawing scaled
crosshairs crisp would take nearest filtering on the sheet's texture,
which this does not change (#1762 closed it as intended).

So with the fit on, `gl_spriteblend` applies again above scale 1, and only
at the art's outer edge. Measured on both builds at 1920x1080 (#1757's
review, `k4-ktps9w1-gskill-axis`, a `customxhair.spr` tile with a black
border and a plain orange one): at 2 and 3 with `gl_spriteblend 0` the
outer edge is crisp (the orange tile's 1-texel gaps are 2 px of background,
no in-between pixel; the black border meets the background with none),
while where the black border meets the white bar the pixels are blends at
either value (64 and 191 grey at 2, 85 and 170 at 3: a quarter and three
quarters, a third and two thirds). With `gl_spriteblend 1` the outer edge
blends into the background as well, so the crosshair looks soft.

`ds_debug_status` says the fit applied to the last crosshair rect, or that
the fit is off; with it on, e.g.
`ds_hud_crosshair_scale 1: the crosshair draws pixel for pixel, its 64x64
rect fitted by 63/64 x 63/64 so each texel is one pixel`.

The bars and any border in the sheet scale with the crosshair. A thin border
on a big crosshair is §5's job.

---

## 5. `ds_hud_crosshair_outline_size` and `_color`

The kill-feed icons' outline is part of their art. A crosshair sheet has no room
for one, and a border in a sheet doubles with §4's scale, so `crosshair_outline.rs`
draws it: the crosshair's own `SPR_DrawHoles`, once for each pixel offset out to
the size, then the crosshair on top. The offsets are applied outside §4's zoom,
so the border stays that many of the frame's pixels at any scale, and a 128 px
crosshair can have a 2 px edge. The offsets are also applied after §4's zoom,
so at scale 1 a copy lands on the same pixels as the crosshair, moved; with
the fit on (`ds_hud_crosshair_pixel_perfect 1`) a 1 px border
is exactly the art's 1 px dilation (144 of 144 pixels on tile 9 of
`customxhair-diceWSOD2.spr`, both builds). With the fit off, the default,
a border of 1 or 2 px is the same thickness on every side of every arm at
scale 1, for a `customxhair.spr` tile with its own 1-texel black border (2
and 3 px of black in all) and for the red crosshair (2 px), with
`gl_spriteblend` 0 and 1; with 1 the border's outermost pixel is a faint
blend with the background (measured on PRE and POST at 1920x1080, #1757's
review). At 4 the tile's border is 5 px on all four sides of every arm.

They fill the whole square, not its rim: an arm thinner than the border would
otherwise leave a gap to its copy. That makes corners square, like the borders
in the creator's sheets.

`SPR_Set`'s tint multiplies the sprite, so it can make a tile black but not
white. A `GL_COMBINE` texture stage set before the draw changes nothing: the
engine's draw sets the stage itself (measured on both builds). So the copies
draw under GL fog at full strength, which replaces a fragment's colour after
texturing and leaves its alpha, the crosshair's shape, alone.

`SPR_Draw` and `SPR_DrawAdditive` draws get no border: `SPR_DrawAdditive` has no
mask, so a copy would be the whole rect.

Each of the red crosshair's five pieces gets its own border, so a border wider
than half the gap covers the piece next to it where the two meet.
