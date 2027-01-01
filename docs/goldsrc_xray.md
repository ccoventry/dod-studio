# X-ray: players through walls (#1297)

`ds_spec_xray_show 1` draws every player behind a wall as a soft silhouette in
their team's colour while a demo plays, like the X-ray of CS:GO's and CS2's GOTV.

## What CS:GO and CS2 do

- **The switch.** `spec_show_xray` (0/1), a client setting for spectators,
  GOTV and demos: "If set to 1, you can see player outlines and name IDs
  through walls - who you can see depends on your team and mode" (the cvar's
  own help text). A live spectator toggles it with a key (X by default).
  CS2 adds `spec_xray_dropped_defusekits` and `spec_xray_dropped_unoccluded`
  for the bomb and defuse kits.
- **What is drawn.** A glow in the player's team colour around their whole
  body: the Source glow, a soft, blurred outline with a faint fill. CT blue,
  T yellow-orange. The player's name shows through the wall too.
- **Only where hidden.** The glow is drawn where the player is occluded,
  not where they are in plain view: a player in the open looks normal, one
  behind a wall glows through it, one half behind a box glows only where the
  box hides them.
- **Who.** Every living player, both teams, for a spectator or a demo.
  The player the camera looks out of (first person) is not drawn at all, so
  has no glow; in the free and fixed cameras the selected player's glow
  turns white.
- **Brightness follows noise.** A quiet player glows dimmer than one who
  just made a sound: `spec_glow_full_time` (1 s at full brightness after a
  noise), `spec_glow_decay_time` (then 2 s down to) `spec_glow_silent_factor`
  (0.4 in CS2's list, the "lurking player" level), `spec_glow_spike_factor` /
  `spec_glow_spike_time` (a brief pop on the noise). No health tint.

Sources: the cvar list with help texts in
[OhLasFar/CS2-ALL-Console-Commands-Repository](https://github.com/OhLasFar/CS2-ALL-Console-Commands-Repository)
(`spec_show_xray`, `spec_glow_*`, `spec_xray_*`);
[totalcsgo.com: spec_show_xray](https://totalcsgo.com/commands/specshowxray)
("showing the outlines of players through walls", demos and Overwatch);
[csdb.gg: spec_show_xray](https://csdb.gg/command/spec-show-xray);
the Counter-Strike wiki's
[Spectator](https://counterstrike.fandom.com/wiki/Spectator) page (the X key,
"the team-colored silhouette of all players is shown through the walls").

## What DoD Studio does

`ds_spec_xray_show` (off by default; the Settings tab of the DoD Studio window
has it under Spectating):

- `1`: every living player on a team shows through whatever hides them as
  a soft silhouette in their team's colour, shaded by the game's own light on
  them so arms, gear and legs read apart, a little see-through, with no
  outline: Allies
  green (60 190 60), Axis red (205 50 50) (the kill feed's hues, bright
  enough to read on a dark wall; before #1742 they were dimmer, for the lit
  shell; set your own with
  `ds_spec_xray_allies_color` / `ds_spec_xray_axis_color`, "R G B" 0-255
  like the game's `con_color`, console only). A player in plain view looks
  as they always do, one half behind a crate shows only where the crate
  hides them. As in CS:GO.
- `2`: the same, and the players in view get a thin outline in their
  team's colour too.
- The player the in-eye camera looks out of has none (they aren't drawn).
  In the chase cameras the watched player shows through a wall like anyone
  else.
- Never in a live game, where it would be a wallhack: demo playback only.

What isn't CS:GO's: no names through walls (`ds_spec_show_player_info` draws
those in HLTV demos, through walls too), no dimming of quiet players, no white selection
highlight, nothing for dropped items.

### How it is drawn

Before the renderer draws each player (`StudioDrawPlayer`, wrapped in
`strafe_twitch.rs`), `spec_xray.rs` draws them once more as a silhouette
(#1742): their own model through the engine's plain model path (render mode
and render fx normal for the pass), so nothing is pushed out and the gun,
arms and pose read as they are. The old look was the game's glow shell
(`kRenderFxGlowShell`: the model pushed out along its normals by `renderamt`
x 0.05 units and added to the picture), which swelled thin parts into blobs,
washed towards white on a bright wall and faded on a dark one. Each part of
the model goes through the engine's `StudioDrawPoints`, wrapped in the
`engine_studio_api_t` before the client copies it (`spec_xray/gl.rs`), and
is drawn once more, as **the silhouette**: the model in the team colour,
shaded by the engine's own light on it, laid over the picture at 85 %, with
no outline of its own. Its edge is the model's own polygon edge, so it is
exactly as smooth as every other model and wall edge in the same frame (see
Edges, below).

How the shade is made. The engine works out a light value for every vertex
of a model and hands it to GL as the vertex colour (`StudioDrawPoints`,
fixed-function, on both builds). The pass keeps that light and drops the
skin, on two texture units:

- **unit 0, the shade:** a grey between 0.35 (unlit) and 1 (lit), the light
  taken twice and clamped at full: `GL_COMBINE`'s `GL_INTERPOLATE` by
  `GL_PRIMARY_COLOR`, then `GL_RGB_SCALE` 2. A model's light
  sits mostly between a third and a half of full, so taken once the silhouette
  came out dark brown in game. So 65 % of the shade is light and 35 % white;
- **unit 1, the colour:** the shade times the team colour times 0.85, with
  alpha 0.85, both from the unit's constant colour. GL skips a unit with no
  texture bound, so a one-texel texture of our own is bound there; it is never
  read.

Blending lays that over the picture at 85 %: `glBlendFunc(GL_ONE,
GL_ONE_MINUS_SRC_ALPHA)`, the colour whole (it holds the 85 % already) and
the picture under it at 15 %. Fog is off for the pass. Until #1759 fog mixed
the light with white and `glBlendColor` put the team colour on. Both come
after every texture unit, out of reach of HLAE's alpha matte (In a
recording, below); the sums are the same, and drawn on Mesa's software GL the
two ways differ by at most 1 of 255. So a part the
engine lights more (an arm or a gun turned to the light, in front of a chest
turned away from it) is a lighter shade of the same colour, never another
hue, and nothing is outlined. Where two layers of the model overlap on
screen (an arm over the chest) the overlap is a touch more opaque as well.
In game 0.4 of the light left the shading too faint to tell an arm from the
chest, 0.9 turned a player in shade brown, and 80 % opacity showed the
overlaps as patchy facets on a near player. Light above half of full clamps
to the whole team colour after it is taken twice, so a model lit very
brightly all over would lose its shading; in game it held at both ends of
the range checked on PRE: the movie installs' `brightness 10`, `gamma 3`,
`lightgamma 2` with the player in sunlight, and the stock `brightness 1`,
`gamma 2.5`, `lightgamma 2.5` indoors.

`glActiveTexture` is GL 1.3 and not one of `opengl32.dll`'s exports: it is
asked of the driver once (`wglGetProcAddress`), where the engine's context is
current. A driver without it has no `GL_COMBINE` either, so it gets no
silhouettes. The hook log says which, once, at the first pass, and so does the
x-ray line of `ds_debug_status`.

The renderer draws a player part by part (body, helmet, head, gear, then the
gun), each through its own `StudioDrawPoints`. Nothing in the pass writes
depth, so parts paint in draw order, not by distance: a gun or pack on the
far side of the body is laid over it all the same (Limits). Each step sets
the whole of its GL state before its draw, not only what changed since the
last one: between two parts the renderer turns texturing back on and binds
the next skin, and the engine's `GL_StudioDrawShadow`, which runs after
every part, turns depth writes on.

The texture units are saved and put back round each part, not round the whole
player: between parts the renderer runs, and a unit it switches itself (off
after the world, whose light sits on unit 1) has to stay as it left it.
`glPopAttrib` of `GL_TEXTURE_BIT` alone would also put back the skin from
before the part, behind the engine's record of what it last bound, so its next
draw would skip the bind and use the wrong one: the unit and the skin the
engine has at the end of the part are set again after it.

**Edges.** The silhouette has the frame's own anti-aliasing and nothing
more: under HLAE (how Studio captures) the game draws without any unless the
NVIDIA driver's override is on (`direct_to_video_capture.md`, "Anti-aliasing
comes from the NVIDIA driver"), and then its edges are smoothed like every
other edge. Drawing a soft edge ourselves would take either `GL_POLYGON_SMOOTH`
(needs the model sorted back to front, which the engine's draw is not) or a
blur over a mask (What a clean CS:GO outline would take). No line is drawn
round the body or inside it: a 1 px dark rim, drawn as lines, read as a
stair-stepped border without anti-aliasing and drew stiff lines wherever one
part overlapped another.

The silhouette is drawn with:

- the depth test turned round (`GL_GREATER`), so it only lands where
  something already drawn is in front of the player; drawn before the
  player themselves, so their own body never hides their other limbs;
- after every solid entity (#1603). The engine draws the solid entities in
  one pass over its visible list (`R_DrawEntitiesOnList`, PRE `hw+0x44860`,
  inlined at POST `hw+0x244354`, 7561 `hw+0x43750`), brush entities and
  players mixed in list order, so a crate, door or `func_wall` later in the
  list wasn't in the depth buffer yet and hid a player with no silhouette. A
  player who shows through is held back from that pass (`spec_xray/defer.rs`)
  and drawn, silhouette then body, at the start of `HUD_DrawNormalTriangles`,
  which the engine calls right after it (PRE `hw+0x463cc`, POST `hw+0x244590`,
  7561 `hw+0x4526c`), before the transparent entities and the view model. The
  engine turns fog off for that call (DoD's `cl_fog`, on by default, leaves
  `GL_FOG` on for the world and the solid entities); it is turned back on for
  those players when it was on in the pass, with the plain `GL_FOG` switch:
  the Anniversary engine's own fog switch (`hw+0x24c080`) also sets a uniform,
  but only on its world shaders, which never draw a model. The renderer reads
  the player from the engine's `currententity`, set for each one: its
  address is read at run time from the engine's `GetCurrentEntity` (studio
  API slot 6, `mov eax, [currententity]; ret` on every build: PRE
  `hw+0x87d60`, POST `hw+0x1f3840`, 7561 `hw+0x864e0`) and kept only inside
  `hw.dll`'s writable data; each held-back draw is checked against it and
  against the `entity_state_t` the engine passed. When those bytes are
  anything else players are drawn in place as before (walls and earlier
  entities only). Should a view ever start with players still held back (the
  flush never came), the hook log says so and nobody is held back for the
  rest of the session; `ds_debug_status` shows `GAVE UP`.
  `tools/verify_xray_draw_order.py [--build-7561 <folder>]` checks the
  engine facts this rests on. A player in a transparent render mode is drawn
  with the transparent entities, after every solid one, so they need no
  holding back;
- no depth writes, so nothing drawn later sees the silhouette, and a later
  step simply paints over an earlier one. The engine's `StudioDrawPoints`
  turns depth writes back on itself for a mesh with a masked texture
  (`STUDIO_NF_MASKED`: alpha test and `glDepthMask(1)` before its
  `glBegin`, PRE `hw+0x86d97`, POST `hw+0x1f5653`, left on for the rest of
  the part) and after one with an additive texture (`STUDIO_NF_ADDITIVE`,
  which also turns blending on). With depth written behind the wall, the
  player's own draw then put their real, textured weapon through the wall on
  top of the silhouette: stock DoD's `p_luger.mdl`, `p_pschreck.mdl` and
  `p_pschreck_l.mdl` have a masked texture. So for each silhouette draw
  those two flags are cleared in the model's texture table and put back
  right after it (`spec_xray/textures.rs`); the model is the one the client
  last handed `StudioSetHeader` (studio API slot 35, wrapped like slot 25).
  A masked mesh then fills its whole polygons, which on a weapon is a few
  pixels more silhouette. A model whose textures sit in a separate `T.mdl`
  has none in its header and is left as it is; no stock one with a `T.mdl`
  has either flag (`.mdl` survey of the stock, PRE and POST `dod\models`);
- `r_shadows` held at 0 for the pass: `GL_StudioDrawShadow` (PRE
  `hw+0x88370`, POST `hw+0x1f3e60`) draws each part's shadow blob with its
  own depth test, so the pass would draw it too, in its own colours, on the
  floor in plain view, under every x-rayed player (in the team colour, seen
  when fog made the colour).
  The player's own draw keeps their shadow;
- no fog, and the blending above, back afterwards with
  `glPushAttrib(GL_FOG_BIT | GL_COLOR_BUFFER_BIT)`. Models are drawn with
  the fixed-function pipeline on both builds (the Anniversary engine's
  shaders draw the world only; #1629 saw fog fade the old shell on both), so
  the same calls work on both. The player themselves keeps their fog.

With `2` another step comes first: the model as lines
(`glPolygonMode(GL_LINE)`, 3 px wide at 1080 lines, `height / 360`, 2 to
8 px) in the flat team colour (the same two units with no light in the
shade; blending off), with
the frame's own depth test, so only where they are in view. The player, drawn
next, covers their inner half, which leaves a crisp outline in their team's
colour. Where they are hidden the lines fail the depth test, so none show
inside their see-through silhouette; before the silhouette was see-through
they were drawn whatever the depth and the opaque fill covered them. A crate
or door in front of them hides the outline as it hides them. The old outline
was the shell drawn whatever the depth with the player over its middle: on a
player standing in a dark spot that ring was a faint, dark red, which read as
a "ghost" beside the bright glow of players behind walls (#1743).

**Every player on the map, in an HLTV demo.** The engine drops each entity
outside the PVS of one point before the renderer sees it (`ClientDLL_AddEntity`,
PRE `hw+0xbae0`, POST `hw+0x1969b0`; see `goldsrc_spectator_camera.md`). That
check is skipped while `dev_overview` is set (PRE `hw+0x20920`, POST
`+0x1ad020`: `dev_overview` and, in an HLTV demo, no `sv_cheats` needed), and
`HUD_AddEntity` runs inside the same function, just before it. So for each
player who shows through, `dev_overview`'s value is 1 for that one check and 0 again
from the next entity on, and before `V_CalcRefdef` at the latest, so
nothing is drawn with it set. Only the value is written, never the string,
and only when it is 0. No `hw.dll` code or address is touched: the same on
both builds. A POV demo carries only the players the recorder's server sent
them (their own PVS), so those are all it can show.

### Limits

- **See-through brush entities** (#1642): a brush entity in render mode 1,
  2, 4 or 5 (fences, grates and foliage with `{` textures, glass, and walls
  or doors in mode 2 at amount 255, which look solid) is drawn with the
  transparent entities, after the silhouette, so it hides a player with no
  silhouette:
  seen on both builds behind a bush in `wsod25_grp4_h2_hltv` (#1629). Mode 4
  brush entities are on 226 of the 251 maps in the PRE install.
- **A player behind another x-rayed player** (#1643): players are drawn
  silhouette then body, one after the other, so the one behind shows through
  the one in front only when the engine draws them second.
- **Parts paint in draw order** (#1742): no step writes depth, so each part
  is laid over the parts drawn before it whatever is nearer; a gun or pack
  behind the body still shows over it, in its own shade, and a silhouette
  from behind reads much like one from the front. The shading follows the
  light, not which way they face.
- **Edges are the frame's own** (#1742): no anti-aliasing of their own, see
  Edges above.
- **HLAE 2.153.1's split streams** (#1654): that build files a draw under
  the entity stream only inside its own `R_DrawEntitiesOnList` hook, so
  with x-ray on the held-back players and their silhouettes land in the world
  stream (PRE; 2.153.1 doesn't run on the Anniversary engine). HLAE 2.192.4
  files them by `GetCurrentEntity()` and gets them right.

### What a clean CS:GO outline would take

CS:GO draws its glow as a screen-space effect: each player into a stencil
mask, the mask blurred, the blur kept only outside the body. HLAE's GL
context on PRE has no stencil bits (`GL_STENCIL_BITS` 0, measured), so that
route is closed there. The `2` outline is drawn as wide lines round the
model instead, which needs no stencil and no push-out: a hard edge, not a
soft one. A soft outer edge would need our own blur pass over a mask, a
render-to-texture step GoldSrc's fixed-function GL can do but this crate
doesn't have yet.

Tried and dropped, with the old glow shell (before #1742):

- a texture bound for the shell that is dark in the middle and bright at
  the rim: the engine's shell ignores it, the result was identical to the
  flat shell;
- the stock shell (the game's chrome sprite, shimmering): sparse dots, and
  it moves every frame;
- stacking three shells of growing thickness for a soft edge: brighter
  where they overlap, no softer.

### Cost

One extra `StudioDrawPlayer` call a frame for each player who shows through,
inside which each model part is drawn once (the soft silhouette; twice with
`2`, the outline first). The newest figures come first, then the soft
silhouettes', then the flat ones with a dark rim they replaced, then the
older glow shell (one shell draw a part).

Colour set by the two texture units (#1759), measured 2026-12-31 against
the soft silhouettes before it: `k4_ktps10w4_h2` paused at 5:02 with two
silhouettes in view, 1280x720, no fps limit, 6 s samples. Average fps with
`1`: PRE 511 before, 466 after; POST 538 before, 485 after. That is about
0.2 ms more a frame, from setting both units and putting them back for each
model part, so more silhouettes cost more. With `0`, and with `fps_max 300`,
both ran the same. A capture waits for its frames to be encoded and written
(about 170 a second at 2560x1440, `direct_to_video_capture.md`), so there
0.2 ms a frame is at most 0.6 s on a 10 s clip at 300 fps; that part is
worked out, not measured.

Soft silhouettes (#1742), measured 2026-12-05 the same way as the flat ones
below, against the flat-with-rim DLL, three rounds. The PC was in use
(video, OBS, voice chat) during these samples, so `0` swings by up to 100
fps between rounds; read them as a range, not a percentage. Average fps:

| | DLL | `0` | `1` | `2` |
| --- | --- | --- | --- | --- |
| PRE | flat with rim | 291 / 249 / 348 | 115 / 219 / 251 | 200 / 190 / 241 |
| PRE | soft | 442 / 481 / 524 | 299 / 329 / 305 | 273 / 313 / 273 |
| POST | flat with rim | 281 / 384 / 386 | 249 / 282 / 292 | 228 / 272 / 269 |
| POST | soft | 348 / 358 / 382 | 217 / 258 / 297 | 193 / 261 / 278 |

With one draw a part instead of two (two instead of three with `2`) the
soft silhouette is not measurably costlier than the flat one, and every
sample but one stays above 190 fps. The noise is too large to say more: an
idle-PC run (#1766) will replace this table.

Flat silhouettes (#1742), measured 2026-12-05: `wsod25_grp1_h1_hltv` at
2560x1440, the chase camera pulled back (`mirv_cameraofs_cs 0 600 -900`) at
3:00 so most of the 12 players are on screen, `gl_vsync 0`, `fps_max 1000`,
6 s samples of `ds_debug_record_frame_times`, three rounds of x-ray `0`, `1`,
`2`, the dev DLL and this branch's in turn. The demo kept playing between
samples, so rounds drift; compare within a round. Average fps:

| | DLL | `0` | `1` | `2` |
| --- | --- | --- | --- | --- |
| PRE | dev (glow shell) | 433 / 436 / 517 | 256 / 271 / 284 | 261 / 282 / 289 |
| PRE | flat | 425 / 437 / 520 | 232 / 242 / 269 | 221 / 238 / 249 |
| POST | dev (glow shell) | 357 / 361 / 401 | 246 / 245 / 281 | 250 / 268 / 272 |
| POST | flat | 346 / 331 / 390 | 221 / 240 / 250 | 202 / 213 / 239 |

Off costs the same with both DLLs. The flat silhouette's two or three draws
a part cost about 5-11% more than the glow shell with `1` and 10-20% more
with `2`, and both stay above 200 fps here. At 1280x720 every setting sits
on the 1000 fps cap.

Glow shell, measured on `wsod25_grp1_h1_hltv` (`dod_armory_b6`,
12 players), in-eye, `fps_max 1000`, 6 s samples alternating off and on
(`ds_debug_record_frame_times`): PRE off 232.2 / 238.9 / 238.4, on 239.5 /
237.4 / 238.7; POST off 238.9 / 239.5 / 239.8, on 238.6 / 238.2 / 238.6. Both
sit on the same ~239 fps ceiling, so no cost shows below it.

Measured again after #1603 drew the glowing players after the solid entities
(#1629): same demo, in-eye, 6 s samples off/on, the dev DLL and the branch's
in turn, two runs each, with no build or other game running (checked every
5 s). At `fps_max 1000` every sample sits at 236-240 fps on both builds and
both DLLs. Uncapped (`gl_vsync 0`), two pairs a run:

| | dev | branch |
| --- | --- | --- |
| PRE | 796/663, 676/428; 706/725, 699/450 | 692/690, 666/471; 650/665, 636/475 |
| POST | 923/854, 870/470; 759/732, 769/525 | 809/828, 812/479; 781/785, 780/527 |

The two DLLs are within each other's spread, so holding the players back
costs nothing measurable. The second pair's drop (x-ray on) is the same on
both: where the camera is then, x-ray draws many more players.

### In a recording

The silhouette is drawn into the frame like any model, so HLAE records it: the
probe's `shot`/`clip` steps are HLAE recordings (`mirv_streams`), and show
it on both builds. With HLAE 2.192.4's split streams (`mirv_movie_splitstreams
3`) and its key matte (`mirv_matte_method 1`, the default) the silhouettes
land in the entity stream and not the world stream (with a
`mirv_matte_entities` list the world stream has the players not on it).

What follows was read in HLAE 2.194.0's source; without HLAE's cvars nothing
here applies and silhouettes are see-through.

**Key matte.** In the entity stream the world is the matte's black, so a
see-through silhouette would show black through it, not the wall: before #1759
the Axis red came out about 130-147 of 255 in red there, measured on both
builds, and keyed over the world stream it was a darker shape than in the main
picture. So in that stream silhouettes are drawn solid, in the team colour's
own shades. HLAE has no cvar for which stream it is drawing
(`spec_xray/hlae_matte.rs`): it calls `R_RenderView` once more for the entity
stream at the buffer swap, without a new `V_CalcRefdef`. So the views are
counted from `V_CalcRefdef`: the first is the world stream and the second the
entity stream, or the second and the third when the HUD is recorded separately
(`mirv_movie_separate_hud`). In the entity stream's, silhouettes are solid when
`mirv_movie_splitstreams` is 2 or 3 and `mirv_matte_method` is not 2. Outside a
recording there is no second view, so the preview is as see-through as ever.
Only players held back from the solid entities are drawn solid: one in a
transparent render mode is not held back and stays see-through.

**Alpha matte** (`mirv_matte_method 2`). The entity stream is a mask, and
silhouettes are white in it, like the players (#1759). HLAE whitens an entity
as it draws it: a white texture on unit 2, set to replace what units 0 and 1
made (`GlPrimMods.cpp`, `Replace::OnGlBegin`). Fog and the blend's constants
come after that, which is why the colour has to be made on units 0 and 1. That
texture has no alpha, so the silhouette's 0.85 stays; the blend adds the
colour whole, so white stays full white. The world stream is the whole ordinary
picture with this method.
