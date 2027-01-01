# The spectator camera under `spec_match_pov`: following one player, the in-eye height, and the death cam

Five fixes to where the camera sits while watching a player from an HLTV
demo, all part of the `ds_spec_match_pov` / `spec_lock` / `spec_target`
family in the hook DLL: which player the camera is on (#206, first section),
how high the in-eye camera is when that player goes prone (#329, second) and
as they crouch (#1144, third), which way it looks while they crawl prone
(#1892, fourth), and what it shows when they die (#709, fifth). The first two
were `goldsrc_spectator_follow.md` and `goldsrc_spectator_eye_height.md`.
Another,
`ds_spec_fix_chase_culling` (on by default, a fault fix, #2042), makes the chase cameras
draw the players around them (#918), and `ds_spec_fix_stuck_pitch` (on by
default, #1958) keeps the in-eye view from staying level after a POV demo.
`ds_spec_grenade_cam` (last section) takes the view off the players
altogether and puts it on a thrown grenade.

---

## Keeping the camera on one player in an HLTV demo (#206)

Two settings in the hook DLL (`goldsrc-hooks/src/spectator_follow.rs`):

| | |
| --- | --- |
| `ds_spec_lock 1` | the camera stays on the player being watched when they die, instead of moving to the next player four seconds later. A cvar, off by default. |
| `ds_spec_target <player>` | puts the camera on a player, by number. `ds_hud_deathmsg players` lists the numbers. With no number it says who the camera is on. A command. |

Both act on HLTV demo playback only. A first-person demo's view is the
recording player's own.

### What moves the camera

Not the demo. An HLTV recording carries no camera commands: its `svc_director`
messages are `START`, a 16-second `STATUS` heartbeat and title cards, and the
proxy is not sent `iuser1`/`iuser2`. The player being watched is a plain
global in `client.dll`, `g_iUser2`, and only the client's own code writes it:
the viewer's keys, the spectator panel's dropdown, a reset when a demo loads,
and one routine that runs on its own.

That routine is `CHudDoDCommon::Draw` (`client+0x2c6f0`; it draws nothing).
Each frame it looks up whether the watched player is dead, and four seconds
after they die it issues the keypress a viewer would:

```text
+0x2c762  mov eax, [g_iUser2]
+0x2c771  mov al, [player * 48 + g_PlayerExtraInfo.dead]
+0x2c777  test al, al
+0x2c779  je   +0x2c7af              ; alive: clear the timer
...                                  ; dead for 4s:
+0x2c7a1  push "+attack;wait;-attack"
+0x2c7a6  call [pfnClientCmd]
```

Seen live, with `ds_debug_log_spectator_target 1`, on
`monday-wsod25_r07_m1_h1_hltv`:

```text
587.778  the watched player (2) dies
591.767  client.dll ClientCmd: "+attack;wait;-attack"
591.773  g_iUser2 = 3
```

### The lock

One byte: the `je` at `+0x2c779` becomes a `jmp`. To this routine alone the
watched player is always alive, so the timer never starts and the keypress is
never issued. Nothing is put right after the fact, so no frame is drawn from
the wrong player. The viewer's own `+attack` and the dropdown still change
player.

With the lock on, the same stretch of the demo has no `ClientCmd` line and
`g_iUser2` stays 2. While they are dead the view is the game's own for a dead
target (near the ground where they fell); it is their view again when they respawn,
6.6 seconds later in that stretch.

### The viewer's buttons during a review

Every spectator button reaches the camera through
`CHudSpectator::HandleButtonsDown(int buttons)` (`client+0x386a0`, thiscall,
`ret 4`), called only from the nine `+` commands' down handlers: `+attack`
(1) and `+attack2` (0x800) step to the next or previous player, `+jump` (2)
cycles the mode, `+duck` (4) opens the spectator menu, `+use` (0x20) toggles
the inset, and the four moves (8, 0x10, 0x200, 0x400) do nothing outside the
map modes DoD doesn't have. The death switch's `+attack` goes through it too.
The console's `spec_mode`, the spectator panel's dropdown and ESC do not.

While Review highlights runs (#826), `spectator_buttons.rs` writes `ret 4`
over its first instruction (`sub esp, 0xc`, three bytes) and puts it back
when the review ends, so a stray click or jump can't move a highlight's
camera. `goldsrc-hooks/tools/verify_spectator_buttons_offsets.py` checks the
function and its nine callers.

The function also ignores a press until the client clock passes
`m_flNextObserverInput` (`[this+0x1b18]`, set to the clock + 0.2 by every
press it takes), which only `Init`/`InitHUDData` clear. While `viewdemo`
loads, the client runs ahead through the demo, then playback starts again
from the beginning, so a click or Space during the load left that time far
ahead of the restarted clock, and every spectator button did nothing until
playback caught up (#1296, both builds; a seek back restarts the demo and
clears it). `spectator_input_gate.rs` sets it back to 0 (to the clock, while the clock
is below 0, as it can be after a jump past a demo's end: #1464) whenever it
is more than a second ahead of the clock, or at or above 0 while the clock is
below it;
`goldsrc-hooks/tools/verify_spectator_input_gate_offsets.py` checks its two
patterns.

### The target

`ds_spec_target <player>` writes `g_iUser2`. The in-eye camera, the
viewmodel and the spectator panel read it every frame, and the view is on the
new player on the next frame:

```text
573.790  ds_spec_target: the camera is on player 9
573.796  g_iUser2 = 9
573.803  anim_fix: now spectating idx 9 (was idx 2)
```

It refuses a number outside 1-32, a number with no player, a first-person
demo, and a demo whose spectator view is not up yet.

`g_iUser2`'s address comes from the routine above (the operand of its first
`mov`), not from a fixed offset. `client.dll` is the same file in the
pre-Anniversary and 25th Anniversary builds, and both were tested.

### Not covered

- Rewinding a demo to before a death, which was reported to move the camera
  as if the player were still dead. Not reproduced here; with the lock on the
  death switch cannot fire, which is the only unprompted writer found.
- The view while the player is dead is the game's own for a dead target
  unless `ds_spec_deathcam` is on, which gives it their recording's death
  cam first (third section).

---

## The in-eye camera and a prone player (#329)

Watching a player in first person from an HLTV demo, the camera stays at
crouch height when they go prone. Their own view drops to the ground.
`ds_spec_match_pov 1` makes the spectated view do the same. The code is
`goldsrc-hooks/src/spectator_eye.rs`.

### Why the game gets it wrong

`V_GetInEyePos` (`client+0x50c90`, the same in both builds) puts the camera at
the spectated player's origin plus a height picked from two replicated fields:

```text
if curstate.solid == SOLID_NOT   roll 80, z -= 8      (dead)
else if curstate.usehull == 1    z += 18              (small hull)
else                             z += 22
```

A prone player is in the small hull, the same one as a crouched player. Their
own client knows they are prone because the server sends it `view_ofs` and
`iuser3` in `clientdata`; neither is sent for other players
(`dod/delta.lst`).

### What the player's own view does

Read out of POV demos with
`cargo run --release -p analysis --example crosshair_pov_probe -- <demo> 0`
(fields `view_ofs[2]`, `eye`, `camera_z`, `origin_z`, `usehull`):

| stance | eye above the origin |
| --- | --- |
| standing | 22 |
| crouched | 18 |
| prone | **-6** |

- Going prone: `view_ofs[2]` becomes -6 on the same update that starts the
  body's `get_down` and sets `usehull` to 1. The camera is 28 lower on the
  next frame, then falls another 18 over 0.2s as the origin drops into the
  small hull.
- Getting up: `usehull` returns to 0 on the update that starts `get_up`, and
  the camera is at standing height 0.12s later.

Neither follows the body animation (`get_down` runs 1.3s, `get_up` 2.0s).

### What the fix reads and writes

Prone, for a spectator, is `usehull` 1 together with a sequence only a prone
player has: body `get_down`, `prone_*`, `bipod_*` (a machine gun deployed
prone) or `hs_prone_*` (hand signals), or gait `prone_idle` / `prone_forward`.
`get_up` is left out on purpose: `usehull` is already 0, so the game's own
+22 applies.

The patch is one operand. `fadd dword [18.0]` at `client+0x50d5b` is made to
read a float in the hook DLL instead, which holds 18.0 or -6.0. The code is
written once when the switch turns on and once when it turns off; from frame
to frame only the float changes. The standing and dead branches are untouched.

### Checked

`monday-wsod25_r07_m1_h1_hltv`, in-eye on the player who goes prone behind a
wall at about 9:15, recorded with the switch on and off, on both builds. On:
the camera is at ground level and the wall fills the view. Off: the camera
looks over the wall from crouch height.
`ds_debug_log_weapon_model 1` logs each change of stance it sees.

---

## The in-eye camera through a crouch (#1144)

Watching a player crouch in first person from an HLTV demo, the camera drops
about four times faster than their own view does. `ds_spec_match_pov 1` eases
it at their own view's speed. The code is
`goldsrc-hooks/src/spectator_eye/crouch.rs`.

### The survey

`analysis/examples/crouch_eye_probe.rs` prints each frame's camera and origin
from a POV demo and every player's origin and `usehull` from each snapshot.
Pairs: `wsod25_grp2_h1_*` (5 POVs) and `wsod25_grp4_h1_*` (6 POVs) against
their halves' HLTV demos, 6 players; 12 more `solifotw-*` POVs from 12 other
players for the POV curve alone. On-ground crouches with the key held 0.7 s:

| | camera starts | half-way | 95% |
| --- | --- | --- | --- |
| going down, POV, from the key | +0.03 s | +0.20 s | +0.35 s |
| going down, HLTV in-eye | +0.41 s | +0.49 s | +0.51 s |
| getting up, POV | at once | +0.04 s | +0.11 s |
| getting up, HLTV in-eye | at once | +0.09 s | +0.11 s |

(254 paired crouches and 498 stand-ups; 606 and 915 more POV-only.)

- **POV going down** eases the camera all 22 units (58 to 36 above the feet)
  over 0.4 s while the player is still in the standing hull:
  `22 x smoothstep(t / 0.4)`, the same in all 18 players. The server flips
  `usehull`, and the gait to `dod_crouch_idle`/`dod_crawl`, when the ease
  ends. That flip is the first thing an HLTV demo shows, so the in-eye camera
  cannot start before it.
- **HLTV going down** then drops 4 at once (22 to 18) and 18 more as the
  interpolated origin falls into the small hull, over the interpolation
  time.
- **Getting up** both rise in about 0.11 s.
- **In the air** (57% of the flips in `wsod25_grp2_h1_hltv`: crouch-jumps,
  and ducks held after a duck-tap)
  the origin doesn't move at the flip and both views drop 4 at once.
  On the ground the snapshot origin jumps 18 at the flip, against the motion
  before it, which tells the two apart.
- **After a duck-tap** (`docs/goldsrc_dod_quirks.md`) the motion before the
  flip is the tap's 18-unit pop, and the duck held in the air after it
  barely moves the origin, so against that motion it reads as an 18-unit
  step. A flip into the small hull after more than 9 units of motion in the
  snapshot before it is never read as on the ground (#1900): over 17 HLTV
  demos the ground crouches came after at most 5.12, the pops from standing 14.47-20.25.
  The limit is per snapshot, so it depends on the demo's snapshot rate: the
  survey's snapshots were 0.009-0.054 s apart, and the steepest slope
  crouch in 40 HLTV halves (5.59 units in 0.035 s, `philan_day3_hltv-playoffs-soul_vs_under_harrington_half1`, soul! stamp at 15:02.24 on the bar)
  moves 8.6 at 0.054 s.
  Below about 18 snapshots a second such a crouch passes 9 and gets the
  game's own camera instead of the ease, which is safe.
  `crouch_motion_split_over_real_hltv_demos` (ignored, in
  `goldsrc-hooks/src/spectator_eye/crouch_replay_tests.rs`) prints the split
  and each demo's snapshot interval.

### What the fix does

The camera follows POV's curve on the demo clock, at POV's speed. With the
look-ahead below it starts 0.41 s before the flip arrives and ends with it,
as POV's does; without it (the first second or so of a demo, a file it can't
read) it starts at the flip and ends 0.4 s after POV's (the game's own drop
ends about 0.1 s after). Getting up, it rises at POV's rate from wherever
the ease had got to, so a crouch let go half-way down comes straight back up.

`V_GetInEyePos` adds 18 or 22 to the interpolated origin. Both `fadd`
operands (`+0x50d5b`, `+0x50d65`) read floats in the hook, set each frame
just before `V_CalcRefdef` to `22 + shown - depth`, where `depth` is the
eased drop (0 to 22) and `shown` is how much of the 18-unit origin step the
interpolated origin already shows, read off the origin between the last
standing snapshot and the first crouched one. So the camera moves only as
`depth` does, as long as `shown` is read right. That is the hard part: the
drawn origin has to have reached the step for its height to say anything
(below), and how often that is misread depends on `ex_interp`, the update
rate, how late snapshots are seen and the frame rate.

It settles at the game's heights, with no ease, on a seek, a switch of player,
a teleport, an in-air flip, while prone (#329's height wins), and when the
switch is off or a POV demo plays.

Not covered: a duck tapped for under 0.4 s never flips `usehull`, so an HLTV
demo shows nothing of it (on flat ground it can show as a duck-tap's pop of
the origin, which the game's camera follows); and POV's eye sometimes sinks from 18 to 0 for
about 0.2 s on a duck-jump landing, which HLTV has no trace of.

### When the drawn origin has reached the step (#1791)

The interpolated origin can sit between a flip's two snapshot heights while
it is still in an earlier interval (climbing stairs into a crouch), so a
step counts only once the drawn origin has reached its start, the last
snapshot's height before the flip: it is within 1 unit of it now, was within
1 unit of it on the frame before the flip arrived, or is on the other side
of it from where it was on that frame. Until then the step shows nothing; a
step not crossed 0.35 s after its flip arrived is taken as crossed.

The frame before the flip arrived is what #1791 added. The frame that first
sees a flip can already be several units into the step: after a hitch, with
frames further apart than the snapshots, or when the snapshot is seen late.
In #1791's trace (POST, `hltv-ktps5-wk5-gold-saints-over-vs-bandits-half1`,
BAN m00cat, frames 0.05 s apart) the drawn origin was at the step's start on
the frame before and 2.45 units in on the frame that saw the flip; read as
not reached, the camera sat 18 units under crouch height (the feet + 18;
prone is + 12) for 0.35 s. In the per-frame traces on POST and PRE, the frame
that first saw a new snapshot was from 0.04 s before to 0.06 s after its
`msg_time`.

A lower `ex_interp` makes it common at any frame rate. The drawn origin then
runs close behind the newest snapshot, and past it when the next one is
late: it carries on along the last two snapshots for up to a fifth of their
gap (3.6 units past an 18-unit step), then holds; the camera follows that
overshoot as the game's own does. At `ex_interp 0.05` (0.034-0.049 s
measured behind the clock), about 160 fps:

| `ex_interp 0.05`, per-frame trace | before #1791's fix | after |
| --- | --- | --- |
| POST, the demo above, 20:00-20:12, BAN m00cat | 155 frames 18 under crouch height and 75 frames 18 over standing, 0.30 s at a time | none past the game's own overshoot |
| PRE, `wsod25_grp4_h1_hltv`, 13:40-13:54, dicE element | 57 frames 18 over standing (stand-ups), 0.30 s at a time | none |

At the default `ex_interp 0.1` and a normal frame rate it needs a slow frame
at the flip: in a 160 fps trace on POST, 0 of 861 snapshots arrived with the
drawn origin over 1 unit into the interval.

Each waiting step keeps the drawn origin from the frame before its own flip
arrived. A step queued behind another must not take later frames instead:
when the first step is given up, the queued one would start from wherever
the drawn origin had got to, often past its start, and wait out its own
give-up too (a short crouch on a rising ramp: the camera 18 over standing
height 0.1 s longer).

Still wrong, filed as #1792:

- **A flip seen late on a slope or stairs**, when the drawn origin comes
  toward the step's start from the side the step goes to (a crouch at the
  top of a ramp walked up, a stand-up at the bottom of a ramp crouch-walked
  down): the frame before is more than 1 unit short of the start and the
  first frame after a hitch is already inside the step, on the same side, so
  nothing marks it reached: 18 off for 0.35 s. A wider rule (also reached
  when the drawn origin is past the start and moved further in since the
  last frame) fixes those but showed a duck-tap's duck, read as a ground
  step, before the drawn origin got there. #1900's ground test no longer
  reads that duck as a step; the wider rule hasn't been measured since.
- **A crouch under 0.35 s whose crouched origin moves off the down step's
  end** (a tap, or a short crouch on a rising ramp): the down step is never
  seen fully crossed and waits for its give-up, the camera up to 18 over
  standing height.
- **An early reach:** the drawn origin can pass a step's start while still
  in an earlier interval (a crouched landing just before a stand-up, a
  crouch-jump onto a ledge), and the step is read as reached early. Over the
  survey's demos that put the camera at most 7.4 units off for 0.07-0.2 s;
  the test `a_stand_up_right_after_a_crouched_landing_is_off_by_a_few_units_at_most`
  pins it under 8 units and 0.2 s.

#1792's other case, which it called a jump take-off followed by a crouch,
was a duck-tap's duck read as a ground crouch: #1900's ground test leaves it
to the game.

### Measuring the reach rule

`goldsrc-hooks/src/spectator_eye/crouch_replay_tests.rs` is an ignored test
that replays the ease over real HLTV demos, so the next change to the rule
can be measured the same way:

    cargo test --release -p goldsrc-hooks --lib crouch_replay -- --ignored --nocapture

It reads 13 HLTV demos named in the test (from `DOD_ANALYSIS_DEMOS`, else the
PRE and POST installs' `dod` folders): 157 player-halves of 97 player names,
70.9 hours, about 22 s in a release build. For every player who changes hull
it takes each snapshot's height and `usehull` on the `svc_time` clock. Then,
per setting, it plays frames at a frame rate (with a chance per frame of a
0.03-0.15 s hitch), sees each snapshot a set time after its `msg_time`,
draws the origin the way the game interpolates it at the setting's
`ex_interp` (overshoot included), and runs `CrouchEase` on every frame,
once without the look-ahead and once with it (#1900). A reference that
knows the render time says exactly how much of each ground step the drawn
origin shows; a frame whose `shown` is more than 2 units off it is bad. The
reference reads ground steps with the ease's own test, so a change to that
test moves it too. Bad frames without the look-ahead, of 5.1 million
(20 fps) to 70.8 million (300 fps):

| fps, hitch chance, seen late, `ex_interp` | dev before #1791 | #1793 as first opened | before #1900 | now |
| --- | --- | --- | --- | --- |
| 20, none, 0, 0.1 | 20,784 | 17,110 | 16,786 | 14,259 |
| 20, none, 0.02 s, 0.1 | 42,960 | 18,542 | 18,162 | 15,305 |
| 30, none, 0.02 s, 0.1 | 32,858 | 21,037 | 20,420 | 18,231 |
| 60, none, 0, 0.1 | 20,597 | 20,467 | 19,567 | 19,144 |
| 60, none, 0.02 s, 0.1 | 24,318 | 22,594 | 21,518 | 21,040 |
| 60, 2%, 0.02 s, 0.1 | 48,132 | 27,167 | 26,120 | 24,307 |
| 144, none, 0.02 s, 0.1 | 11,576 | 10,284 | 7,441 | 6,687 |
| 144, 1%, 0.02 s, 0.1 | 79,183 | 29,078 | 26,470 | 22,244 |
| 300, 0.3%, 0.02 s, 0.1 | 117,437 | 45,044 | 39,268 | 30,821 |
| 20, none, 0.02 s, 0.05 | 209,590 | 17,920 | 17,154 | 14,756 |
| 60, 2%, 0.02 s, 0.05 | 483,998 | 21,966 | 20,495 | 18,978 |
| 144, none, 0.02 s, 0.05 | 1,121,339 | 9,022 | 7,106 | 6,857 |

What is left is mostly #1792's cases. Against #1793 as first opened, the
steps that keep the frame before their flip are better in every setting;
the 0-27 worse stretches per setting were all a duck-tap's duck read as a
ground crouch, which #1900's test no longer does. With the look-ahead the
`shown` counts are the same to within 4 frames.

With the look-ahead the replay also checks the frames where the snapshots
say the player stands (from 0.2 s after their last flip), against its own
read of the next flip into the small hull, which knows what comes after it:
a ground crouch drops the origin at least 12 units at the flip and doesn't
fall more than 15 below that over the next 0.3 s. A frame is **sunk for
nothing** when the camera is more than 2 units under standing height with
no such crouch due within the look-ahead's 0.41 s lead, and **off POV's
curve** when one is due and the camera is more than 2 units off POV's curve
ending at its flip:

| fps, hitch chance, seen late, `ex_interp` | sunk for nothing, before #1900 | now | off POV's curve, before #1900 | now |
| --- | --- | --- | --- | --- |
| 20, none, 0, 0.1 | 5,650 | 30 | 1,901 | 1,894 |
| 20, none, 0.02 s, 0.1 | 5,675 | 30 | 1,903 | 1,896 |
| 30, none, 0.02 s, 0.1 | 8,618 | 41 | 2,134 | 2,114 |
| 60, none, 0, 0.1 | 17,346 | 82 | 3,467 | 3,448 |
| 60, none, 0.02 s, 0.1 | 17,401 | 82 | 3,397 | 3,378 |
| 60, 2%, 0.02 s, 0.1 | 15,386 | 135 | 6,539 | 6,519 |
| 144, none, 0.02 s, 0.1 | 41,923 | 195 | 6,152 | 6,152 |
| 144, 1%, 0.02 s, 0.1 | 36,127 | 329 | 13,219 | 13,183 |
| 300, 0.3%, 0.02 s, 0.1 | 79,903 | 515 | 22,776 | 22,776 |
| 20, none, 0.02 s, 0.05 | 5,706 | 30 | 1,816 | 1,809 |
| 60, 2%, 0.02 s, 0.05 | 15,475 | 135 | 6,279 | 6,279 |
| 144, none, 0.02 s, 0.05 | 41,923 | 195 | 5,828 | 5,828 |

The sinks left, as far as checked (every one at 20 fps), are crouches with
the full 18-unit step followed by a drop, walking off an edge crouched,
which the replay's own read calls in the air; the ease is right there. Two
were single frames of an ease left part-way. What is off POV's curve has
not been looked into; #1900 moves it by at most 36 frames a setting, all
fewer.

### Look-ahead: starting with POV (#1154)

Nothing the game holds says a crouch is coming before its flip: the watched
player's newest snapshot lands within 0.02 s of the game's clock, and the
flip comes when POV's ease is already over. But a ground flip only ever comes
0.40 s after the key (p10 0.394 s, p90 0.406 s over 267 crouches of 5
players), so the flip dates the key, and the demo file has every flip ahead
of playback.

So when an HLTV demo plays, `goldsrc-hooks/src/lookahead.rs` reads the `.dem`
at each play on a thread of its own at below-normal priority, a frame at a time
through `dem-patch`'s parser with about 1 MB of the file held at once, and
keeps each player's ground flips (and body sequence changes, for the gun's
sprint let-go, #704) by `svc_time`: about 1 s and 155 KB for a 40 MB,
33-minute half (111-192 KB over 35 HLTV demos). The same read runs for a POV
demo played with `ds_view_hide_screen_shake` on, keeping the recorder's own
view on every frame for its stair smoothing (#1745): 0.24-0.64 s and about
4-6 MB a demo over 38 POV demos. The crouch ease asks it each frame for the
watched player's next flip and starts 0.41 s before it is due. The game's
clock (and every `msg_time`) is not `svc_time` under `viewdemo`, and a seek
doesn't move it, so the lookup goes through the demo player's world clock
minus the game's, read every 0.1 s; a looked-ahead flip arrived a mean 0.001
s after it was due (sd 0.010 s) on PRE and POST. About 1 µs a frame on the
engine thread.

| `wsod25_grp2_h1_hltv` vs its 5 players' POVs | camera within 2 units of POV |
| --- | --- |
| the game | 51.7% |
| ease from the flip | 42.5% |
| ease from the look-ahead | 82.3% (81.2% with the live timing error added) |

(Measured before #1900. In that half 17 of these five players' flips were
a duck-tap's duck that the look-ahead eased toward while they stood, 13 of
them stealthlol's; #1900 leaves those to the game, which should raise the
look-ahead row. Not re-measured: the comparison was a local probe, not a
test in the repo.)

The look-ahead lists only the flips the crouch ease reads as on the ground,
with the same test, so a duck-tap's duck (`docs/goldsrc_dod_quirks.md`) is
not eased toward. Before #1900 it was: of the 15,670 crouches the file
listed over 17 HLTV demos, 1,479 (9.4%) were such ducks, and the camera
eased toward each one they had stood still before, sinking the full 22 units
over the 0.4 s before the duck while they still stood (28 more were a
crouched player going small again one snapshot after standing up, with no
step, which is not a crouch either). Rejecting a listed crouch whose origin
then falls more than 15 units within 0.3 s, which the look-ahead could see,
was considered and left out: after the motion limit no duck-tap is left for
it, and the 10 crouches it would still drop over 17 demos are real ones
walked off an edge.

Guards: no ease starts that this view didn't see start on time (after a seek,
a switch of player, or a timeline that lands mid-crouch, the flip is waited
for), a looked-ahead flip that hasn't come 0.15 s after it was due lets the
camera back up, and so does one the file stops promising while it is still
0.1 s off (a seek moved the world clock). `ds_debug_status` says which demo
the look-ahead has read, or why it has none.

---

## The in-eye camera while a prone player crawls (#1892)

Watching a prone player crawl in first person from an HLTV demo, the camera
levels out while they move and snaps back to where they were looking when they
stops. Their own view keeps looking where they look. The fix is part of
`ds_spec_match_pov`, in `goldsrc-hooks/src/spectator_eye/prone_pitch.rs`.

### Why the game gets it wrong

`V_GetInEyePos` (`client.dll+0x50c90`, one file on both builds) takes the
watched player's drawn angles (`cl_entity_t::angles`, `+0xb54`) and turns
their body pitch into a view pitch by multiplying it by -3. While a player is
prone and moving (gait `prone_forward`, or body sequence `get_down` while they
still moves), the server sends their body `angles[0]` as exactly 0.0 (and
`blending[1]` as 127, the middle). Their real pitch comes back on the first
snapshot after their speed reaches 0. So the camera goes level for the whole
crawl, the engine's interpolation sliding it there and back over
`ex_interp` at each end. A standing or crouched player's 0.0 is left alone.

A prone player not moving at exactly 0.0 comes in two kinds, scored apart
from the crawl in the survey below (125 frames in its kept demos). 89 are
the first snapshots of a `get_down` from a standstill: the player's own
view is off level there (median 3.54 degrees, p90 7.88), and the straight
line below brings them to 0.21 (p90 0.93), so they count as sent as 0. 36
have them lying still in a prone aim (`prone_idle`): their own view is level
there to within the game's own (median 0.03, p90 0.44), so they are left as
sent. HLTV demos have long ones of those: player 10 in
`wsod25_ply2_m1_h1_hltv` goes prone on the spot at 6:04:79 and lies still
at 0 with their mouse untouched (yaw 182.263 on all 376 snapshots) until they
crawls at 6:17:22; filled in, the camera drifted about 1.9 degrees toward
the crawl's end pitch while they lay there.

The yaw sways too, about ±3 degrees per crawl cycle, but that is DoD
swaying the player's own `cl_viewangles`: POV shows the same sway, and the
body yaw an HLTV demo gets follows it within 0.35 degrees. The view bob is
the viewer's `cl_bob` on the snapshot velocity, tiny at crawl speed (50
units/s at most). Neither is a difference.

### The survey

`analysis/examples/prone_crawl_probe.rs` prints every frame's recorded view
and every player entity's replicated fields. A POV demo's recorder's own
entity rows carry the same body angles an HLTV demo gets, so one POV demo
holds both the reference (their recorded view) and what an HLTV camera would
be built from, with no lining up of two demos. The rule, run over the
probe's rows:

- **Frames scored:** a recorded view at prone eye height (`view_ofs[2]`
  -6) whose newest own-entity snapshot is prone (the hook's `is_prone` on
  the model's labels) with its body pitch exactly 0 and them moving (their
  origin moved across the ground since their last snapshot, or gait
  `prone_forward`). The frames of a player not moving at 0 are scored apart
  (above).
- **Error:** the recorded view pitch against the camera pitch each way
  gives (-3 x the body pitch it fills in), taken at that newest snapshot's
  time, without the engine's interpolation.
- **Demos kept:** only those whose own entity follows the recorded view
  while they lie still (median under 0.5 degrees over prone frames at under
  1 unit/s with a real pitch): some POV demos' own rows are stale.

81 POV demos tried (the WSOD25 group and player POVs of six dicE players
and the `solifotw-*` set); 42 have prone frames at pitch 0, 8 of those are
dropped as stale, and 34 are kept: 19 players, five of them dicE (element's
demos were all dropped or had none); a 35th, `solifotw-m00cat2`, has still
frames only. 11,899 moving frames, weighted by frame, so the five dicE
players give 45% of them. Error against the recorded view pitch in
degrees:

| fill-in | median | p90 | p99 | max |
| --- | --- | --- | --- | --- |
| the game (level) | 4.43 | 9.77 | 23.39 | 70.87 |
| hold the last real pitch | 1.19 | 8.18 | 24.49 | 39.41 |
| **straight line, last real pitch to the next one, by time** | **0.53** | **3.70** | **17.01** | **25.52** |

The hook's own way (the end only from up to 8 s ahead, the line kept for
the run) gives the same numbers here: no surveyed run's end was out of
reach. A crawling player still turns their view, and the straight line
follows a slow turn where the hold doesn't. Against the game, the line wins
on the pooled median, p90 and p99 and in 32 of the 34 demos (median); the
hold wins on the pooled median and p90 only, and loses at p99 and in 7
demos.

### What the fix does

The next real pitch is ahead of playback, so the look-ahead read of the
`.dem` (#1154, above) keeps each player's resumes: the `svc_time` and pitch
of every snapshot that ends a run sent as 0 in the small hull while their
origin moves (it has no labels, so many of them are a crouched player's
level crossings, which are never asked for; in `wsod25_grp2_h1_hltv` 164 of
the 229 ends a probe dump counts, the reader's 225 less a few runs it
forgets when the player drops out of the snapshots). Each frame, from
`V_CalcRefdef`'s trampoline, the fix keeps the watched player's snapshots
from just before the engine's draw time on, twice over: as sent and as they
should have been. A snapshot sent as 0 while prone and moving (judged from
its own hull, body, gait and origin) gets a straight line from the last
real pitch to the resume, by time, and the line stays for the run: when the
resume only comes into view part way (a run over 8 s, the look-ahead
landing mid-crawl, a lookup that misses once), or the end it had passed
over 0.1 s ago with them still crawling (the lookup runs up to a snapshot
behind, so after a one-snapshot pause it can give the pause itself), the
line starts there, from the pitch the camera showed, so it never jumps. An
end not after the snapshot is never taken.

The snapshots are the engine's position history (`cl_entity_t::ph`), on its
own clock: `CL_UpdatePositions` pushes an entry with the snapshot's
`curstate.animtime`, not `msg_time` (0.007 s earlier at the median, up to
0.041), and none when the animtime did not change (to 1 ms; 100 of 1,712
logged snapshots). The fix finds the two entries either side of the time
the engine draws them (the clock minus `ex_interp`) and shows the pitch part
way between their filled-in ones. Where the two were sent with different
pitches (a crawl's first or last snapshot), how far along is read off the
engine's own drawn pitch; two sent alike hold a drawn pitch equal to what
they sent, and go by the draw time on the `msg_time` clock the line is on
(by the history's clock the camera stepped up to 2.6 times the line's slope
between frames, its entries being 0.01 s apart where the messages are
0.033). A zeroed snapshot's own filled-in pitch is its line read at its
history entry's time, where the engine draws it, so the pairs either side
of a run pick the line up where the draw time has it: read at its message
time, the camera stepped by the line's slope times that gap on the one
frame it passed from one pair to the next (#1895: PRE `wsod25_grp2_h1_hltv`,
player 3 at 8:18.5, 0.20 degrees in a 6 ms frame where a crawl went on
after a pause, 3.6 times the line's slope, and a 0.11 degree step back
against it). A drawn pitch that the clock's pair doesn't hold
but the pair before or after does is taken as drawn from that pair: the
engine's draw time runs up to a snapshot from the estimate (by the clock
alone the camera dipped 0.8 degrees for two frames at a crawl's start on
PRE, and 1.5 degrees for a frame each time a crawl's 0 flickered in at 100
updates a second on POST). A frame with no zeroed snapshot around it keeps
exactly the engine's value. A draw time older than anything kept (after a
seek or a switch of player only the newest is) is left alone, unless that
snapshot is filled in and the engine already draws what it sent: then it
gets the filled-in pitch at once. Just after a switch the engine's clock can
also run ahead of the draw time, drawing from the first two kept already: a
drawn pitch between them is read from them as anywhere else
(`wsod25_ply2_m1_h1_hltv`, player 10 getting down at 6:04, where the camera
otherwise went level for 0.06 s, 0.28 degrees).

The pitch as sent is read from the position history, not from
`curstate.angles`: right after the push `CL_ProcessEntityUpdate` divides a
player's `curstate.angles[PITCH]` by -3 (PRE `hw.dll+0x1207c`..`+0x1208b`,
an x87 `fdiv` by -3.0; POST `+0x19feb0`..`+0x19fec9`, `divsd`), so a sent
359.10 reads back from `curstate` as 0.30 and from the history as 359.10.
The pitch is written into `+0xb54`
for `client.dll`'s `V_CalcRefdef` and put back right after it, before their
body draws: nothing in `client.dll` is patched, and the body still lies as
the server sent it.

Without a resume (no look-ahead for this demo, or none yet) a zeroed
snapshot holds the last real pitch; coming onto them mid-crawl (a switch of
player, a seek) it takes the resume's pitch, and with neither it is left as
sent. A seek starts over: under `viewdemo` every `msg_time` runs on through
one, so it is told by the demo player's clock moving against the game's
(more than 0.25 s), by a frame more than 0.25 s from the last, or by their
drawn origin moving more than 64 units in a frame (the crouch ease's rule).
A clock that goes back (a new load) starts over too; a switch of player
starts over without counting as a seek. Under `playdemo` the demo player's
clock doesn't run, so the resumes can't be placed and every crawl holds the
last real pitch; `ds_debug_status` says so. `ds_debug_log_weapon_model 1`
logs when a fill-in starts and ends, each new line, each start-over, and
per snapshot (the first 100 of each crawl) the camera pitch the engine drew
and the one put in its place.

### Not covered

- **The pitch between the two ends.** The straight line is a guess: a
  player who looks down and back up mid-crawl shows neither (the p99 and
  max above; `solifotw-hopper2` crawls looking far down and turns, 12.02
  degrees median even with the fix).
- **The recording rate.** The resumes come at the server's snapshot rate,
  so the end of a crawl is as sharp as the demo is.
- **Free look entered mid-crawl.** `client.dll` calls `V_GetInEyePos` from
  two places outside `V_CalcRefdef` (`+0x389aa`, switching from in-eye to
  free look, and `+0x39bd2`), which read the pitch as sent, so free look
  entered mid-crawl starts from the level view.

---

## The death cam when the watched player dies (#709)

Watching a player in first person from an HLTV demo, the camera stays in their
eyes when they die: the game rolls it 80° and drops it 8 units, and the clip
shows the ground and their dropped weapon. Their own recording shows something
else. `ds_spec_deathcam 1` gives the spectated view the same, for 2.4 s.
A switch of its own rather than part of `ds_spec_match_pov`: a movie
wants it, a shoutcast following the fight does not. The code
is `goldsrc-hooks/src/spectator_deathcam.rs`.

### What the player's own view does

Measured from the recorded `ref_params` of two POV demos (`wsod25_grp2_h1_m00cat`,
19 deaths; `wsod25_grp2_h1_element`, 28), by a script kept outside the repo:

- A third-person camera, from the first dead frame: 64 units behind a point
  17 above the body's origin, along its own view direction, pulling back to at
  most 168 (shorter where a wall is close).
- No roll, no gun (`viewmodel` 0 on every dead frame).
- The angles turn smoothly from where they were looking toward the killer.
- It lasts until the server respawns them or gives them an observer view of a
  teammate: 2.43 s on every death in one demo, 1.81 s in the other.

### Why the spectated view differs

That camera is DoD's own `V_GetDeathCam` (`client+0x503d0`, the same in both
builds):

```text
v_lastDistance += v_frametime * 96;  if (v_resetCamera) v_lastDistance = 64;
v_lastDistance = min(v_lastDistance, 168);
head = ent1->origin + (0, 0, 17)
target angles = toward ent2, or straight down when ent2 is NULL
V_SmoothInterpolateAngles(v_lastAngles, target, angles, 120);
V_GetChaseOrigin(angles, head, v_lastDistance, origin);
v_lastAngles = angles
```

`V_CalcRefdef` reaches it from `V_GetChasePos` only when the chase target is
the local player, with `ent2` the entity `iuser3` names (the killer). A
spectator's target is never the local player, and HLTV sends no `iuser1..3`
for players, so the in-eye camera takes its own dead branch instead
(`V_GetInEyePos`: `curstate.solid == 0`, roll 80, z -= 8).

### What the fix does

After the game's `V_CalcRefdef` each frame, while the camera is in a dead
player's eyes (`solid` 0, or their body playing a `die_*`/`dead_*` sequence,
since an HLTV demo can be late with `solid`):

- On the first dead frame, `v_resetCamera` is set so the pull-back starts at
  64, and `v_lastAngles` is put back to their last living view angles (the
  frame's own `V_CalcNormalRefdef` has just stored the rolled dead-eye angles
  there).
- `V_GetDeathCam(body, killer, angles, origin)` is called once per frame time
  (the picture-in-picture inset calls `V_CalcRefdef` twice a frame and reuses
  the result), the view is overwritten with its answer, and `v_resetCamera`
  cleared as `V_GetChasePos` does. The killer is the last `DeathMsg` naming
  them as the victim; the world or themselves means NULL, the game's look-down
  case. `deathmsg`'s handler stays installed while the switch is on for that.
- The viewmodel is moved 4096 units below the camera for the frame.
- After 2.4 s (what the measured recordings held it for, see below; the
  pull-back itself takes 1.1 s) nothing is touched until they respawn: the view is the
  game's own for the dead player, from their eyes, as without the switch. With
  `ds_spec_lock 1` a long reinforcement wait is spent there, not
  circling the body. A seek back across the death ends it too.
- Once they are solid again nothing is touched: the game's in-eye view is theirs.

No code is written. `V_GetDeathCam` is found by its first 30 bytes, and the
two globals come from its own `mov eax, [v_resetCamera]` and the `push
v_lastAngles` before its `V_SmoothInterpolateAngles` call, checked against the
`mov [v_lastAngles], edx` that stores the result.
`goldsrc-hooks/tools/verify_deathcam_offsets.py` checks all of it against a
`client.dll`.

### Known differences

- The death cam lasts a fixed 2.4 s. In the recordings it is constant per
  recording but not per server: 2.43 s on every death in
  `wsod25_grp2_h1_m00cat` (16 of 19; the other three were instant respawns),
  1.81 s in `wsod25_grp2_h1_element` (25 of 28), same half, same server. A
  server rule then, not the client's 4 s spectator switch (which is
  `CHudDoDCommon::Draw`'s, first section); why the two players differ is not
  explained. After it the recording shows a respawn or an observer view of a
  teammate; this one shows their dead eyes.
- Switching the camera to a player who is already dead starts a death cam
  from 64 behind their body.
- POV-only effects are not reproduced: the red screen of a head hit (#606)
  and the "killed by" centre text have no HLTV messages.

---

## Chase cameras draw the players around them (#918)

In locked or free chase the watched player, everyone else and most models
went missing while the world still drew, and came back in first person.
Stock behaviour: HLAE alone, with no hook DLL, loses them too (PRE,
`dod_clinic`, chase after free roaming).

### Why they went missing

In an HLTV demo both engine builds drop every entity outside the PVS of
`cl.simorg`, not of the camera:

- `CL_EmitEntities` marks the leaves visible from `cl.simorg` before it links
  the frame's entities, and re-marks the camera's leaves after (POST
  `hw+0x19d764` and `hw+0x19d82f`).
- `ClientDLL_AddEntity` (PRE `hw+0xbae0`, POST `hw+0x1969b0`) asks
  `HUD_AddEntity` first, then drops an entity whose box is in no marked leaf.
  Measured on POST: the watched player reaches `HUD_AddEntity` every frame and
  `StudioDrawPlayer` never.

The engine copies `ref_params_s::simorg` back into `cl.simorg` after
`V_CalcRefdef` (POST `hw+0x231df2`). DoD's `V_CalcRefdef` writes it in first
person (`V_GetInEyePos`) and free roaming flies the camera from it; the two
chase modes leave it where it was, which is the map's origin after first
person (`0 0 0` on every chase frame) or the roaming camera's last spot. How
much is lost depends on that point: on `dod_harrington` nearly every player,
whatever the route into chase; on `dod_clinic` nobody after first person
(probably because its origin is inside a wall, and the engine sees everything
from a solid leaf), but players after free roaming.

### What the fix does

`goldsrc-hooks/src/spectator_chase_pvs.rs` runs after the client's own
`V_CalcRefdef`. In a chase mode of an HLTV demo, on the main view (not a
picture-in-picture inset), it writes the camera's position into `simorg`, so
entities are culled from the camera, as the world is. No code is patched and
`hw.dll` is not touched, so there is no per-build table. On by default: players
missing around a chase camera are a fault nobody would choose, not a look
(#2042); `ds_spec_fix_chase_culling 0` turns it off, mid-demo too. `GOLDSRC_HOOKS_CHASE_PVS=0` turns it off for the session
whatever the cvar says.

Checked on PRE and POST (2026-10-22): `wsod25-po_r4_up_ko_f-soul_under_harr_h2`
(`dod_harrington`) from first person into locked chase, two target switches
and free chase, and `ktps9qf-dice_clinic_m1_armory_h1_hltv` (PRE) and
`hltv-2508021304-dod_solitude_b2` (POST) through free roaming into both chase
modes: the watched player and the players near them draw in every chase shot
but one, a target switch on `dod_solitude` after which the spectator bar named
no player either.

---

## The in-eye view stuck level after a POV demo (#1958)

Watching a player in first person from an HLTV demo, the camera turned left
and right but never up or down, while their gun still tilted. It came and went
with no pattern anyone saw, because the cause is the demo played before it.
`ds_spec_fix_stuck_pitch` (on by default) keeps it out. The code is
`goldsrc-hooks/src/spectator_stuck_pitch.rs`.

### The cause

`g_iUser3` (`client+0xe88dc`) has three meanings: a living player's stance (1
prone, 2 prone with the bipod down, 3 a deployed mortar), a dead player's
killer for about 2 s (the death cam turns to them), and the auto-director's
second target in an HLTV view. Three places write it:

| writer | when |
| --- | --- |
| `HUD_ProcessPlayerState` `+0x311bc` | every packet that carries the local player: POV demos and live play. An HLTV demo's local player is the proxy, which is never sent. In a POV demo under `dem_forcehltv 1` a player can hold that slot; their packets write 0, since the client data is empty there |
| `CHudSpectator::DirectorMessage` `+0x3810c` | a director EVENT, with `spec_autodirector` on |
| `CHudSpectator::SetModes` `+0x38947` | a mode change with no target yet, from the last EVENT's pair |

`CHudSpectator::InitHUDData` (`+0x3a120`) runs at each load and zeroes
`g_iUser1`, `g_iUser2` and the director's pair, but not `g_iUser3`, and
`client.dll` doesn't reload between demos. So an HLTV demo starts with what the
last POV demo ended on. Near its end `V_CalcNormalRefdef` asks `+0x22bf0`,
`CHud::IsInMortarDeploy`: is `g_iUser3` 3 and the player not dead? If so it
writes the view's pitch as 0 (`+0x5000a`), every frame. A POV demo left while
its recorder is dead, killed by the player in slot 3, therefore levels every
HLTV demo after it until another POV demo plays or the game restarts.

### The eased pitch

`HUD_ProcessPlayerState` also notes the client clock (`gHUD+0x6e278`) when the
value goes to or from 3 (`+0x3119d`, `+0x311ad`): the mortar deployed or put
away. For a second after that `V_CalcNormalRefdef` (`+0x5000f`..`+0x50072`)
multiplies the pitch by `3t^2 - 2t^3`, `t` the seconds since the noted clock. It
checks only that `t` is below 1, so with the clock behind the noted one the
factor is huge:

- **A leftover 3 overwritten during a load.** A POV demo switched to HLTV in
  place (`ds_demo_forcehltv_now 1`) while its recorder was dead, killed by slot
  3: the load took the 3 to 0 and noted 52.93 s, the clock then started again at
  12 s, and the in-eye pitch came out between -1.7 and 1.4 million until the
  clock had caught up.
- **A client clock below 0**, after a `dem_jump` past the demo's end
  (`docs/goldsrc_viewdemo.md`): the noted clock is the 0 each load writes. At
  about -7,900 s the pitch came out near 10^12 to 10^13, in POV demos too.

### Every reader, in an HLTV view

| reader | a leftover value there |
| --- | --- |
| `IsInMortarDeploy` `+0x22bf9`, from `V_CalcNormalRefdef` `+0x4ffc1` | **3: the in-eye view is level** |
| the same from `V_CalcNormalRefdef` `+0x4f8b6` and `StudioDrawModel` `+0x49f50` | 3: the viewmodel's `curstate` angles; the second only with the mortar in hand |
| `IsInMGDeploy` `+0x22ba0`, from the fire events of the MG42, MG34, .30 cal, FG42, Bren and BAR | **2: the watched player's gun plays its deployed firing animations**, whatever they are doing |
| `IsProne` `+0x22bc0`, and `IsInMGDeploy` again, from `GetWeaponRecoilAmount` | nothing: only `CL_AdjustAngles` uses the recoil, and not while spectating |
| `GetViewAngles` `+0x4ce97`, which turns DoD's own particles to the camera | **any value above 0: they face where a death cam from the watched player to that entity would look**, and the death cam's remembered angles and distance move with each particle |
| `V_GetChasePos` `+0x50b96` | any value, with `spec_autodirector` on: a chase camera frames that entity beside the watched player. This is the director's own use |
| `V_GetChasePos` `+0x50b2b`, the status bar `+0x47526`..`+0x475a4`, the spectator panel `+0x1df36`, `+0x1e12c` | nothing: only when the target is the local player |
| `HUD_TxferPredictionData` `+0x313d2` | copied into the proxy's own prediction data, which draws nothing |
| the crosshair's spread, the sprint meter, the movement, mouse and key code, `ClientProne`, weapon prediction | nothing: each is skipped while spectating |

So a leftover 1 shows only through the particles, a 2 also through the machine
guns, and a 3 through the level view. All three are the one fault. These come
from reading the code; only the level view was measured.

**A director EVENT can level the view by itself**, with slot 3 as its second
target: at once with the auto-director on, and with it off at the first camera
change made while no player is watched yet, which takes the last EVENT's pair
(`SetModes`). No demo surveyed holds an EVENT: 78 HLTV demos in two installs
have only START, STATUS and MESSAGE. It was confirmed with an edited copy of an
HLTV demo (below).

### What the fix does

Before each main view's `V_CalcRefdef`, while a demo plays as HLTV, `g_iUser3`
is set to 0, what it is in a game that has played no POV demo. The exception is
the director's second target while a chase camera is up: it is told from a
leftover by `CHudSpectator`'s own copy (`this+0x1b28`), taken out in the other
cameras and put back on the way into chase. A noted clock that would ease the
pitch is moved back to 2 s before the client's. No code is patched. A POV demo
played as POV and live play are never touched (so a POV demo's pitch is still
wrong past its end, #1970); a POV demo under `dem_forcehltv 1` counts as HLTV. A view
with nothing left over is not written to, so it looks the same at `0` and `1`.

`goldsrc-hooks/tools/verify_stuck_pitch_offsets.py` checks the patterns the
addresses come from, decodes every reference to `g_iUser3` to show the three
writers are still the only ones, and follows the view code to the noted clock.

### Checked in the game (2026-12-09)

Pre-Anniversary and 25th Anniversary installs, with `client.dll`'s own values
read about every 20 ms: the pitch `V_CalcRefdef` is given and the one it
returns. The POV demo ends with its recorder dead, killed by slot 3; the HLTV
demo is then watched in-eye on two players.

| case | pitch given | pitch returned |
| --- | --- | --- |
| HLTV demo first in a fresh game | -5 to 28 | the same |
| after the POV demo, setting never touched (`1`) | -7 to 16 | the same |
| after the POV demo, `0` | -7 to 16 | **0 in every in-eye sample** |
| `0` changed to `1` while it is level | 0 to 23 | the same at once |

The chase cameras and switching players worked at both settings. A POV demo
played after the HLTV demo kept its death cam (`g_iUser3` the killer's slot) and
its prone view (`g_iUser3` 1) at both settings.

The edited copy has its later STATUS messages turned into EVENT (13, 3). At `0`
the in-eye view is level, already before `spec_autodirector 1` is typed. At `1`
it is not, and the locked chase camera still gets 3 as its second target. An
EVENT must be exactly 9 bytes long: one padded to the STATUS message's 11 stops
the demo with `svc_bad`.

A second edited copy has events (13, 3), (13, 5) and (13, 0) in turn. At `1` the
in-eye pitch is the recorded one through all three, and locked chase gets 3, 5
and 0.

POV demos played with `dem_forcehltv 1`, loaded while the last demo's recorder
was dead, killed by slot 3: with nobody in the viewer's slot
(`wsod25_grp2_h1_warchyld`), with a player in it (`solifotw-pb2`), and switched
in place by `ds_demo_forcehltv_now`. At `1` the in-eye pitch is the recorded one
in all three.

---

## The grenade camera (part of #466)

`ds_spec_grenade_cam` puts the view on a thrown grenade and keeps it there
until it blows up. A cvar, off by default; its values are in
`dodstudio_commands.md`. The code is `goldsrc-hooks/src/spectator_grenade.rs`
(what the engine has each frame, and the view) and `spectator_grenade/`:
`ride.rs` (which grenade, on plain numbers), `hand.rs` (where it is in a
hand), `handover.rs` (when the view changes over) and `whose.rs` (whose next
one) and `console.rs` (what it prints).

### One grenade is several entities

A thrown grenade is an entity (`w_grenade`, `w_stick`, `w_mills`) with its
thrower as `owner`, and it is in the demo only while it is out. A player who
primes one rolls it out, which lights its fuse, catches it with USE and throws
it again; anyone in reach can pick a live one up. Each pickup takes the entity
out of the demo and the next throw is a new one. So an entity number does not
follow a grenade: over 56 HLTV demos 82% of the throws after a pickup came
under another number, and the rest under the same one by chance.

What does follow it, over 494 demos (56 HLTV, 438 POV):

- **Who picked it up.** The server plays `items/weaponpickup.wav` on them in
  the update the grenade leaves in. In the HLTV demos they are the nearest
  player in 99.7% of 14,157 pickups. 81 of those took someone else's.
- **Their next grenade is that one.** The live grenade is what they hold, so
  nothing else can be thrown first. 99.9% of the next throws in the HLTV demos
  came with no throw sound.
- **The fuse says it was the same one.** First throw to blast, with a pickup
  between, is 5.15 s in the middle and 5.08 to 5.20 s for 98% of 27,996.
  A throw with the throw sound has only just been lit, so it is never the live
  one.
  Only a grenade with the throw sound as it appears is known to be seen from
  its first throw; the others were already out.
- **The blast** is `events/effects/explosion.sc`, with the grenade's own
  entity number and place. The client passes only the place on: the sound it
  starts has entity 0 (pre-Anniversary, two explosions).

The probe is `analysis/examples/live_grenade_probe.rs`. It also puts the ride's
own rules on every grenade a demo shows from its first throw: in the two
fixtures 8 of 9 rides end at the grenade's own blast, and one with the holder
never throwing it again.

### What a demo leaves out

- **The grenade itself, often for the last half second.** In the two POV demos
  under `test-fixtures/` 6 of the 16 grenades stop being sent 0.18 to 0.54 s
  before their blast, up to 165 units from it. Others are left out for a
  moment and come back, 0.77 s later at most.
- **The blast.** An HLTV demo drops many of the events the game sends (about
  60% of the gunshots in one, `goldsrc_hltv_missing_gunshots.md`), and the
  blast with them: of 15,733 grenades in the 56 HLTV demos 44% go just as
  their fuse runs out (5.16 s in the middle) with no blast in the demo.
- **A first throw caught at once.** One caught within about 0.1 s can be back
  in the hand before any update has shown it: three of nine primed grenades in
  `wsod25_ply2_m3_h2_hltv`. The throw's sound and the pickup's are both there,
  on the same player, so those two within 0.25 s, and a grenade in their hand,
  start the ride in the hand.
- **The whole grenade, on a map that fills the snapshot**
  (`goldsrc_projectile_kills.md`). In the four `dod_lennon5_b1` halves 626 rides
  end as never thrown again, against 32 in the other 52 HLTV demos. 69 of them
  began on a grenade seen in the air, always number 48 (the only number a
  thrown grenade has in the half that was played), and 557 on the two sounds
  alone. By the numbers those are live grenades as well: 97% of the throws in
  the 56 demos are caught, and a throw that isn't has a pickup sound of its
  thrower's within 1.5 s in 3.7% of cases (`goldsrc_hltv_animation_fix.md`
  §13), so a false start comes to about one throw in a thousand. The view is
  right in the hand there. What's missing is the next throw: the view waits
  where it was last in the hand until the fuse is out, and the console says
  that the demo doesn't show the rest.

### How a ride ends

So a grenade that is gone is waited for, with the view where it was last seen,
until its fuse is out (5.4 s after the view took it). It can come back, under
the same number and owner. But the engine gives a number out again after half
a second, often to the same player's next grenade: one that comes back later
than that beside its thrower is a new one, and a blast under its number, or
with no number once its fuse is out, counts only within 400 units of where it
was last seen. The ride ends with:

- **The blast**: the sound of an explosion, for the grenade's own number or
  where it was. The client plays nearly all of them with no number, so another
  grenade's within 64 units ends the ride too. One before a pickup was another
  grenade's; a gun picked up beside the blast makes the pickup's sound too, so
  then only someone with a grenade in hand has it.
- **The fuse**: one that goes, or whose holder's hand is suddenly empty, 4.9 s
  or more after its first throw went off. The log says the demo has no blast.
- **Lost**: its fuse is out with no blast and no pickup.
- **Never thrown again**: picked up, and its holder's next throw never came
  before the fuse was out. A live grenade can't be put away, so a holder seen
  with something else threw it where the demo doesn't show it yet, or died
  with it: the view waits. One seen with a grenade again after 1.5 s has
  another one. A holder is seen without one for 1.35 s at most before 99% of
  the next throws. In a POV demo played as HLTV the client can hold a living
  player as dead (`forcehltv_camera.rs`), so their health has to say so too.

While it is missing the view flies on to where the newest update had it, at the
speed it was drawn flying, and waits there: the game draws a grenade about
0.1 s behind that, and in the two POV demos 3 of 5 gaps in flight last only
0.01 to 0.03 s, where going straight there was a leap and a step back. After a
blast it flies that last piece too.

A longer gap is not filled in. Where the grenade comes back is only known once
it is back, and a straight line to there is not its way: over 0.13 s it can be
some 40 units out at a bounce, over 0.87 s (the longest seen) it says nothing
of the fall and the bounces in between. So the view waits at the last known
place. When the grenade is back within 0.25 s and 64 units, the view makes the
rest good over 0.1 s, on a line between two places that are both in the open,
which a flat wall or floor never crosses. Otherwise it cuts to the grenade.

A gun makes the pickup's sound too. When someone picks one up beside a grenade
the demo leaves out for a moment, the ride takes them for its holder, and goes
back to the grenade when it returns under its number within 0.44 s: no other
grenade can have the number that soon.

The last two say so in the console. Under `viewdemo` the times are the demo
player's clock, which stands still in a pause; `playdemo` has none, and there
they are the playback's.

One that is already out when the setting goes on, or where a seek lands,
counts as the next one: a seek into the middle of a flight then works, and the
times logged count from there. Nothing is taken until the seek has landed
(`demo_seek::seeking`): it goes there in steps, one a frame, and its last ones
are 0.5 s each, which the clock alone doesn't show as a jump.

### In the hand

The demo says who holds it, not where. The place is read from the draw: when
the renderer hands the engine the held grenade's model, every bone is posed,
and the middle of the model's points is where the grenade is. That model is
drawn with its holder's entity number but not as a player
(`cl_entity_t::player` is 0), and so is a weapon on their back. That is after
the frame's view has been worked out, so the distance from the holder is kept,
turned with the way they face, and added to where they are on the next frame.
Until the first draw (one frame) the view stays where the grenade was picked
up, and with none for 0.1 s it goes to the holder's eyes (standing, crouched or
lying down, `spectator_eye.rs`). One caught before the
demo showed it has no such place, so there the eyes come first. The renderer
skips a player outside the view, and this view looks away from its holder, so
`studio_draw.rs` answers its check (`StudioCheckBBox`, studio API slot 21) with
yes for the holder and what they carry. The holder is posed but not
drawn, as a throw swings the hand behind their head.

A POV demo's file has its recorder at the map's origin, with what they hold but
no place, and some demos leave them out altogether. Played with
`dem_forcehltv 1` the demo player most likely puts them where the recorded view
was (ReHLDS's does), and then their hand is followed like anyone's. One case is
different: a recorder, or any other player, in the last slot, which is the
viewer's own there (`goldsrc_forcehltv_pov.md`). That player is drawn where the
last frame's view was, most likely from `cl.simorg`. Followed, the view was at
their eyes, 22 units over its own last place, on every frame: it climbed 6,900
units in 1.1 s (`dodstudio_benchmark_anzio`, recorder in slot 12 of 13). So they
count as having no place, the view waits where they picked the grenade up, and
their body, which would be in front of the view, is left out. A throw of their
own that they catch before the demo has shown it has no such place either, and
is followed from their next throw on.

### What it takes from the player who was watched

In first person the picture has the watched player's zoom, and a sniper's
scope with it. While the view is on a grenade every zoom is kept out of the
client's table and put back after (`hltv_fov::hold_zooms`). Free Look flies on
from `simorg`, which the view writes so that the right players are drawn, and a
chase camera leaves `simorg` as it is, so the game's own is kept and put back
too.

The client picks a frame's zoom, and leaves the watched player out of it,
before the view is worked out. So a ride shows from the second frame it has a
place to be, and one that ends while anyone is zoomed keeps its last view for
one frame (`spectator_grenade/handover.rs`).

### HLAE

HLAE reads the view after `V_CalcRefdef`, so `mirv_camexport_mode 1` saves
this one, and its own `mirv_campath` still wins over it. HLAE can list
entities (`mirv_showentities`: number, model, distance) and turn the view
towards one (`mirv_entity_jump <number>`, `mirv_aim_layers` and
`+mirv_aim`), but nothing of it moves the camera with an entity, and the number
is another one after each pickup.
