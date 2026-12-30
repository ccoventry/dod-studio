# Highlight finding and analysis

How Studio turns a demo into a list of highlights, what that costs, and what the step-back review of
this area checked ([step_back_reviews.md](step_back_reviews.md), area 4). The parser's internals are in
[goldsrc_demo_salvage.md](goldsrc_demo_salvage.md), load speed in
[demo_analyzer_load_performance.md](demo_analyzer_load_performance.md), which life a grenade kill
belongs to in [goldsrc_projectile_kills.md](goldsrc_projectile_kills.md).

## The current way

- **Parse:** `dem-patch` reads frames and engine messages, `dod` decodes DoD's user messages, and
  `analysis` runs every analyzer in one pass (`run_analyzers` in `analysis/src/lib.rs`). Only a demo's
  first map is analysed (`analysis/src/segment.rs`, #217), the same part `viewdemo` plays; later maps
  are reached by Split.
- **Lives:** `use_kill_streak_updates` in `analysis/src/kill.rs` cuts each player's kills at their
  death, at a round reset and at a change of slot; a grenade or rocket kill just after a respawn joins
  the life it was thrown in (#1091, #1591; rockets sharing the grenade bounds is the open #1620).
- **Highlights:** `analysis/src/highlights.rs` makes one highlight per life with kills, with a
  headshot mark (#1128) and flag tags (#1132). Each kill also keeps the way of a
  bullet that went through something solid first ("Wallshots", below). A POV demo lists its recorder's, an HLTV demo
  everyone's (#247's D18). `native::patch::scanner::capture_streaks` turns them into the Highlights
  page's rows.
- **Picking:** the owner reviews the rows and marks each Keep, Maybe or Skip. Nothing ranks
  lives; the tags on a highlight's card (#621, `studio/src/highlight_tags.js`) only describe it. A
  review can play the unmarked ones of a few ticked kinds first (Likely Keeps,
  `studio/src/likely_keeps.js`, the unfinished new look only); the rest stay listed and unmarked. The rest
  of the Highlight Finder (#621) is parked.

## What the 2026-12-17 review measured

- **Parse speed:** 36 `solifotw-*` demos (24 recorders), one process each with the release
  `dod-studio-cli analyze`: every one parsed, 0.7 to 2.0 s per demo (median about 0.9 s), 49 to
  125 MB/s. A Studio scan of 1,291 demos took 5 min 43 s on several threads (308 MB/s).
- **Parse failures:** in that 1,291-demo scan, all 9 failures were copies whose first bytes are zeros
  (not a demo any more). Two demos from a build-2693 server that failed before #1456 now parse.
  Nothing else failed in a month of scans.
- **Multi-map demos:** of 146 in the analyzer cache, 143 hold their match in the first map. The few
  that start with a short warm-up on another map show few or no highlights until split (#1938).
- **How many rows:** over 1,600 demos (1,365 POV, 235 HLTV, 167 recorders) a demo lists a median of
  15 highlights, 161 at the 90th percentile (HLTV demos list everyone's). 55% of them are one-kill
  lives.
- **How the owner picks:** 2,225 marked lives over 205 demos, under 33 player names but 7
  SteamIDs: almost all the owner's own lives (255 Keep, 101 Maybe, 1,869 Skip). A life is counted
  once: the review library holds 2,511 marks over 226 demos, but 286 of them are the same life (same
  SteamID, kill frames and weapons) marked again in another copy of a demo (21 copies of a marked
  demo, 18 of them `_split` copies, and one life shared by two cuts of one recording), so the whole
  demo's row and mark are kept and the repeat is dropped. The keep rate rises with kills: 3% of
  1-kill lives, 10% of 2, 18% of 3, 46% of 4, 65% of 5, 73% of 6 or more. Lives of 3 or more kills
  are 20% of the rows and hold 155 of the 255 Keeps (61%). Ranking by kill count, the top quarter
  (556 rows) is every life of 3 or more kills (155 Keeps) plus 113 of the 593 2-kill lives, so it
  holds 155 to 216 Keeps depending on which 2-kill lives come first, about 167 at random; ordering
  them by pace (mean gap, fast first) gives 163, no better. Within one kill count fast lives, those
  with a mean gap at or under the median for that count, are kept more often (3 kills: 25% fast, 11%
  slow; 6 or more: 90% and 55%). 100 Keeps (39%) are 1-2 kill lives; the owner's notes on them name
  a lucky first bullet, a headshot, a prefire, a wall shot, a flick, a noscope or a knife.

## Wallshots (#621)

`KillPosition::wallshot` (`analysis/src/wallshot.rs`): the killing bullet went through a wall or
another solid object before it reached the victim. It keeps the bullet's way (`BulletPath`: the killer's eyes,
the holes, the doors that had moved and what had been shot out), and the scan asks the demo's map what that was
(`native/src/maps/wall_check.rs`): the **Wallshot** and **Corner shot** tags.

**What a demo holds.** The server sends a `TE_GUNSHOTDECAL` for each surface a bullet reaches after the
first one it hit, with that surface's entity (0 is the world), in the packet of the shot. A kill in the
open can mark the victim, where the bullet left them, and what is behind them. A kill through a wall
marks the wall's far side and the victim.

**The rule.** In one packet: a hole on the victim within 48 units of where they stand, and a hole on
something that is not a player between the killer and that hole, at most 24 units off the line. The
`DeathMsg` is reliable and the holes are not, so it can come some packets after its shot. The newest
packet with a hole on the victim decides, up to 75 ms before the kill's: 45 ms in an HLTV demo and for the
MG42 and MG34.

**Measured 2026-12-24** without the game, on three sets of POV demos (28, 33 and 36, a few of them in two
sets) and 28 HLTV demos:

| Checked against, kills with both players placed | Found |
|---|---|
| Kills with a movie note that says they went through something (WSOD25) | 30 of 33 |
| The same from another set of notes (some of the kills are in both) | 29 of 31 |
| Real wallshots among 26 HLTV kills looked at in game (#449) | 6 of 7 |
| Kills judged not to be one among those 26 (the 0.15 s rule had flagged all) | 6 of 10 marked, wrongly |
| The same 733 kills in the players' own demos and in the match's HLTV demo (one-packet look-back) | 730 judged alike |

It marks 865 of 7,648 gun kills with both players placed in the HLTV demos and 354 of 3,688 in the 36 POV
demos.

- **The six wrong hits.** The map is solid on the bullet's line in all six: a door frame, a corridor wall,
  a corner, two windows and a see-through railing. The bullet did go through something, but a viewer sees
  at least part of the victim.
- **The look-back.** With one packet and 45 ms the rule missed four noted kills whose holes came 29, 30, 38
  and 66 ms before the kill. The longer one finds them. In the three POV sets it adds 87 marks, 36 of them at
  46 to 75 ms, all with rifles, the BAR, the StG 44 or a pistol. None is an MG42's or MG34's, so their
  shorter limit is untested.
- **The five noted kills it still misses** have no hole that would show a wall before the kill, or the note may
  mean another kill.

A newer packet with only a hole on the victim ends the search, so another player's bullet there can hide a
wallshot.

**What it can't say.** `None` is not "in the open": a kill whose killer or victim the demo never placed,
a later `DeathMsg`, and holes a recording lost read as `None` too. `Some` is not "through a wall": most
of these bullets clip an edge, and the holes on a window and on a wall often both belong to entity 0, the
world.

**With the map.** The map's `.bsp` says what the solid at the hole is and how far to the side it ends. The
numbers below are from a side script (branch `rnd/wallshot-check-621`) that the app's check was taken from.
Both call a kill a wall when that is 16 units or more (6 for a door), a corner when it is less, and leave out
a victim in plain view and a hole on glass or a railing. Of the 865 HLTV kills, 101 are a wall, 546 a corner,
103 in plain view, 39 see-through, and for 76 the map has nothing at the hole.

Twice, kills from the HLTV demos were judged from in-game pictures before the script's answer was opened.
The first 32 set the 16 units and showed three faults, since fixed: a crouched killer's eyes were 10 units
too low (they are 18 above the origin, see `goldsrc_spectator_camera.md`), the way to an edge read wrong when
the bullet met the wall at an angle, and a hole on the front of a solid, left by another bullet, counted as
one through it. The fixed script then ran on 29 others (2026-12-25), 4 of them noted kills it had met in
a POV demo:

| The fixed script said | Pictures: wall | Pictures: corner or door frame |
|---|---|---|
| Wall (17) | 16 | 1 |
| Corner (12) | 2 | 10 |

Without those 4, all judged a wall, it is 12 of 13 and 10 of 12. 5 of the 29 verdicts were close calls. What
this leaves open:

- **Only walls and corners were drawn**, 4 units or more from an edge, so these 29 don't test the
  see-through and plain-view answers. None lies 9 to 11, 17 to 23 or 33 to 43 units in, and they were drawn by
  distance, so 16 of 17 is not a rate for all 101. On the first 32, where the faults were found, 6 of its 7
  walls are now right and no kill judged see-through or open is one.
- **The wall that looked like a corner** is a wall on the map: the corner in the picture is about 8 units away,
  but from there the same block goes on 7 units deeper, to 49 units. The table keeps the blind verdict. The sure
  corner among the first 32 that the script calls a wall is one too: the opening starts 20 units above the hole.
- **12 to 15 units is a toss-up**: of the 7 kills there in both sets, 3 were judged a wall and 4 a corner. The
  judge drew the line at about 12, and 2 of the 3 are one player's shots through the same board. Only 11 of
  the 865 fall there.
- **Known kills.** The noted kills through a door are all 8 units or more from its edge and the noted corners
  all 4 or less. 6 of the 36 other noted ones end 2 to 11 units from an edge, so they read as corners. Of the
  26 kills of #449, none of the 6 real ones the rule marks is a wall by the script, and one judged not to be
  is, 64 units from the edge. That bullet hit the sill about 1 unit below an open window, whose wooden
  shutters had been shot out: the map still has them, so the script counted them as wall. Since then it reads
  as a corner.
- **Shot-out things** are left out when they broke at least 0.25 s before the kill. A player's demo also lacks
  what is out of view, so there only the server's break message (`TE_BREAKMODEL`, with its place and size)
  counts, for a brush that leaves the snapshot within 0.25 s of it: a break out of the player's range is
  missed. An HLTV demo is sent everything, so there a breakable it has stopped sending, or not sent yet, is
  gone. On the same 28 HLTV demos (2026-12-25) that changed what the map shows around 14 of the 865 kills: one
  went from wall to corner (the one above) and two from corner to plain view. None of the 61 judged kills
  changed kind. The script differs in two
  ways: it takes how an entity is drawn from the demo, the app from the map, and it counts any break message
  that fits, also for a brush that had left the snapshot before. In all 28 every breakable missing at the end had been sent before, so "not sent yet" is untested.

## Flicks (#621)

`RecorderShot::turn` (`analysis/src/view_turn.rs`): how far the recording player's view turned into each of
their kills in a POV demo, over the last 0.25 s and 0.6 s, and its fastest moment, all as seen on the screen (a
shot fired zoomed in has its whole turn scaled by 90 over the field of view). The **Flick (WIP)** tag is told
from it, for rifles and sniper rifles only: 16 degrees or more, a peak of 240 degrees a second or more, and at
least 70% of the 0.6 s turn in the last 0.25 s.

**What a flick is** is a matter of taste, so the cutoffs come from one player's: the mouse moves really fast, in
one motion, to hit the target. Measured 2026-12-25 with the probe on branch `rnd/flick-automatics-621` (counted
by `tag_survey.mjs` at `4b26ddd51`) over 155 POV demo files from six recorders at one event,
a kill that is also in a piece cut from its demo counted once:

| Checked against | Tagged |
|---|---|
| Clips the player called a flick, on seeing them | 3 of 3 |
| Clips they called maybe one | 1 of 2 |
| Clips they said were none | 1 of 6 |
| Kills a movie note calls a flick | 12 of 15 |
| All rifle and sniper rifle kills | 74 of 2,306 (3%) |

The figures are the probe's. The app measures the same way but rounds after scaling where the probe rounded
before, which can move a kill or two at the cutoffs. A few of the 2,306 are in no highlight Studio lists.

- **Why it says work in progress.** Only five of the tagged kills were judged: three yes, one maybe, one no.
  That is no rate. The one wrong tag turned 22 degrees at 369 a second, more than one clip that got a yes and
  faster than another, so no line through turn and speed leaves it out and keeps those two.
- **Most of the notes and of the tagged kills are one recorder's**, so another player's style is hardly tested.
- **The zoom is the shot's.** A quickscope's turn from before the scope was up is scaled too, so a slow, small
  one can pass; and a shot fired before the server's zoom arrived isn't scaled at all.
- **The peak depends on the demo.** A POV demo's frames are the packets it got, not the player's own frames
  (25 ms apart in `ci_fixture.dem`), and a longer step averages the speed over more time, so a demo with fewer
  packets a second misses flicks.
- **The three notes it misses** are without a scope, at peaks of 176 to 210. The peak could be anywhere from
  226 to 243 with the same answers on every judged clip.
- **A looser line** (16 degrees at 200, without the one motion) found 13 of the notes and tagged 116 of 2,303
  kills in an earlier count of the same demos.
- **Automatics are left out.** None of the notes is on one. With the same rule 24 of 844 automatic kills are
  tagged when the turn is measured to the round that killed, 36 to the first round of the burst and 17 both
  ways: which of the two is a flick isn't settled. Of 141 pistol kills 3 pass.

## Flag tags (#1132)

`analysis/src/flag_moments.rs` tags two big moments. A kill made while capping, or on someone
capping, is not one: those tags were taken out again. Measured with
`analysis/examples/flag_moment_probe.rs` over 575 demos on 27 maps (441 POV, 134 HLTV; several are
copies or other players' demos of one match, so the counts are of demos, not of matches).

- **Cap out.** In all 1,040 rounds the survey saw a team win, that team's own capture came at most
  0.56 s before, so that capture is the cap out. (The survey missed a win that was the last thing in
  its demo, since fixed in `round.rs`.) "Holds every flag" would not do: 16 captures in the middle of
  a demo left one team with every flag and no win. The cappers of the last flag made 87 kills a second
  (over all demos) in the 15 s before it and 28 in the 15 s before that, which is where the 15 s comes
  from. Within 1,000 units of the flag everyone else's nearly double too, from 38 a second to 67;
  further off they rise by only about a fifth, so those don't count. That tags 230 kills of the POV
  demos' recorders, in 155 of their 802 cap outs, and leaves out 125 made further off.
- **Saved the last flag.** Most flags are taken with a touch, so the demo shows no attempt to stop: a
  timed capture of the last flag was broken by a kill in one match out of all 575 demos. So the tag
  goes by place, on a map with three flags or more: the enemy lacks one flag, the victim falls within
  500 units (about two seconds' run) of it, and the enemy doesn't take it in the next 20 s. A demo that
  stops within those 20 s keeps the tag. That tags 76 kills of recorders in 59 demos; 14 more were that
  near, but the flag fell anyway.
- **What it misses.** A flag's place is where its cappers stood, since `InitObj`'s own is not a world
  position. For 190 of the 1,429 flags that were some demo's last one the demo never shows anyone
  taking it (nobody did, or out of the recorder's sight), so there is no place. The demo can't say
  whether the victim was going for the flag either, which is why the tag is marked (WIP).

## Alternatives checked

| Alternative | Decision | Why |
|---|---|---|
| Another GoldSrc demo parser | Keep ours | Parses every real demo measured, about a second each |
| Analyse every map of a multi-map demo | Not now | First-map-only matches what `viewdemo` plays (#217), and only a few demos are affected; a note pointing to Split is the cheaper fix (#1938) |
| Rank by kill count, or kill count and pace | Already enough for ordering | Measured on the owner's marks above; pace adds nothing to the top quarter |
| #621's tags and a "Worth a look" filter | Spike failed (#2095, below) | The rows the owner keeps but kill count ranks low are 1-2 kill lives with a reason a tag could find; #621's tags: noscope, cap, prefire and wall reached 79-97% recall against the WSOD25 notes; nade, jump, double and flick 59-68%, long shot 40% (#621); scored against the owner's marks they hide 38% of rows where the bar was 50% (#2095) |
| Commercial auto-clippers (CS2) | Nothing to adopt | They key on kill events, multi-kills and clutches, the signals Studio already reads, and none reads GoldSrc demos |

## The spike as proposed

Time box 4 h, no game. Merge `dev` into `rnd/highlight-detection` (#621's branch), run its probe over
the demos the owner has marked, and test the rule "show every life of 3 or more kills, and a 1-2 kill
life only when it has a tag". It passes if it hides at least half of the marked rows and keeps at
least 90% of the Keeps (hiding every 1-2 kill life hides 80% and loses 38%). A pass leads to tag chips
and the filter on the Highlights page (#621's options 1 and 2); a fail keeps today's list and records
here which tags fell short.

## Spike result (#2095): fail

The rule as proposed keeps the Keeps but hides too little, because the headshot tag lets most
small lives through. Measured 2026-12-17, no game.

**Data.** `highlight_probe` from #621's branch, merged with `dev` and changed to tag the Highlights
page's own rows (`analysis::highlights`, keyed by slot and first and last kill frame, as the review
library keys them), so each mark meets its exact row. It ran over 188 of the 226 marked demos; the
other 38 (24 Keeps) were not on a drive the spike read. 17 of the 188 are a copy of another marked demo (16
`_split` copies, one renamed copy) with the same lives marked again, so a life (same SteamID, kill
frames and weapons) counts once, from the whole demo (its mark too): 1,798 rows over 171 demos
(163 POV, 8 HLTV), 233 Keep, 87 Maybe, 1,478 Skip.
The rows carry 31 player names but 7 SteamIDs: the owner's two (1,760 rows, 208 Keeps) and five
teammates (38 rows, 25 Keeps, hand-picked and too few to score alone). So this measures one player's
play and one reviewer's taste. 79% of the rows are 1-2 kill lives.

| Filter (a 1-2 kill life shows only when...) | Rows hidden | Keeps kept | Maybes kept |
|---|---|---|---|
| never (hide every 1-2 kill life) | 78.7% | 61.4% (143/233) | 51.7% |
| **it has one of the 8 tags (the rule under test)** | **37.6%** | **96.6% (225/233)** | **88.5%** |
| the same, an unknown headshot counted as one | 35.9% | 97.4% | 88.5% |
| the same, without the headshot tag | 56.2% | 86.3% | 77.0% |
| the same, headshot counted only on 2-kill lives | 49.0% | 92.3% | 85.1% |
| it has any tag the probe makes | 13.3% | 100% | 97.7% |
| always for 2 kills; 1 kill needs one of the 8 tags | 30.0% | 98.3% | 93.1% |

The bar was at least 50% hidden and at least 90% of Keeps kept.

**Per tag, on 1-2 kill rows** (keep rate = Keeps among the marked rows that carry the tag; with no
rule tag at all it is 1%: 8 Keeps in 676 rows):

| Tag | Rows | Keeps | Keeps no other rule tag saves | Keep rate |
|---|---|---|---|---|
| headshot | 493 | 58 | 24 | 12% |
| wall | 165 | 28 | 7 | 17% |
| prefire | 66 | 11 | 0 | 17% |
| jump (airborne, crouch-hop; POV only) | 125 | 9 | 0 | 7% |
| double (multi, quick-double) | 45 | 4 | 0 | 9% |
| flick (POV only) | 31 | 8 | 1 | 26% |
| melee | 14 | 12 | 6 | 86% |
| noscope (POV only) | 4 | 3 | 2 | 75% |
| long-range (not in the rule) | 49 | 13 | - | 27% |

- **Headshot is the problem:** it is on a third of all small lives and only 12% of those are kept,
  yet 24 small Keeps have no other rule tag. Without it the filter hides enough but loses Keeps.
- **Melee and noscope are near-certain keeps**, flick and long-range about one in four, jump and
  double no better than the average 2-kill life (12%; a 2-kill life with no rule tag is kept 3%).
- **HLTV rows:** on the 8 HLTV demos (81 rows) the headshot is unknown for 74 rows, and no HLTV row
  can carry the POV-only tags.
- **Fitting a tag set to these marks does not pass either:** the best set of up to three tags
  (headshot, melee, noscope) hides 50.6% and keeps 90.6% on the same marks, but fitted on half the
  demos and scored on the other half it passed in 2 of 20 random splits (Keeps kept 79-95%, median
  87.8%; hidden median 50.6%). The split kept a demo with its `_h1`/`_h2` partner on one side (8 such
  pairs); the allies and axis recordings of one match could fall on either side, but no life is on
  both. A larger greedy set (11 tags, 50.0% / 93.6% on the same marks) does no better: 5 of 20
  (median 88.6%). Not a rule to ship.
- **The 8 Keeps the rule loses** are what its tags cannot see: a blooper, a "randy" (lucky) shot
  while running, a bar shot across a long bridge, kills worth it for a cap or an edit idea, and two
  HLTV lives whose headshot is unknown.

**Decision:** keep today's list; no "Worth a look" filter. Tag chips that say why a life is worth a
look (#621's option 1) remain possible on their own, without hiding anything: melee and noscope earn
one, headshot and the jump and double tags do not set a small life apart.
