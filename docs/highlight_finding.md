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
  headshot mark (#1128) and flag tags (#1132). A POV demo lists its recorder's, an HLTV demo
  everyone's (#247's D18). `native::patch::scanner::capture_streaks` turns them into the Highlights
  page's rows.
- **Picking:** the owner reviews the rows and marks each Keep, Maybe or Skip. Nothing ranks or tags
  lives beyond the headshot and flag chips; the Highlight Finder (#621) is parked.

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
- **How the owner picks:** 2,511 marked highlights over 226 demos and 33 players (284 Keep). The keep
  rate rises with kills: 3% of 1-kill lives, 10% of 2, 18% of 3, 47% of 4, 62% of 5, 76% of 6 or
  more. Ordering by kill count puts 186 of the 284 Keeps in the top quarter; adding the pace between
  kills does not improve that, though within one kill count fast lives are kept more often (3 kills:
  32% fast, 7% slow). 109 Keeps (38%) are 1-2 kill lives; the owner's notes on them name a lucky
  first bullet, a headshot, a prefire, a wall shot, a flick, a noscope or a knife.

## Alternatives checked

| Alternative | Decision | Why |
|---|---|---|
| Another GoldSrc demo parser | Keep ours | Parses every real demo measured, about a second each |
| Analyse every map of a multi-map demo | Not now | First-map-only matches what `viewdemo` plays (#217), and only a few demos are affected; a note pointing to Split is the cheaper fix (#1938) |
| Rank by kill count, or kill count and pace | Already enough for ordering | Measured on the owner's marks above; pace adds nothing to the top quarter |
| #621's tags and a "Worth a look" filter | Spike failed (#2095, below) | The rows the owner keeps but kill count ranks low are 1-2 kill lives with a reason a tag could find; #621's tags: noscope, cap, prefire and wall reached 79-97% recall against the WSOD25 notes; nade, jump, double and flick 59-68%, long shot 40% (#621); never scored against the owner's Keep/Skip marks |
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
library keys them), so each mark meets its exact row. It ran over 188 of the 226 marked demos
(180 POV, 8 HLTV): 2,024 of the 2,511 marked rows, 260 Keep, 92 Maybe, 1,672 Skip. The other 38
demos (24 Keeps) were not on a drive the spike read. The rows are 31 player names: 17 are the owner's
own names (1,670 rows, 198 Keeps), 14 belong to 11 other players (354 rows, 62 Keeps). 79% of the rows
are 1-2 kill lives.

| Filter (a 1-2 kill life shows only when...) | Rows hidden | Keeps kept | Maybes kept |
|---|---|---|---|
| never (hide every 1-2 kill life) | 78.9% | 62.3% (162/260) | 52.2% |
| **it has one of the 8 tags (the rule under test)** | **37.9%** | **96.9% (252/260)** | **87.0%** |
| the same, without the headshot tag | 56.2% | 86.9% | 76.1% |
| the same, headshot counted only on 2-kill lives | 49.0% | 92.3% | 83.7% |
| it has any tag the probe makes | 13.1% | 100% | 96.7% |
| always for 2 kills; 1 kill needs one of the 8 tags | 30.1% | 98.5% | 92.4% |

The bar was at least 50% hidden and at least 90% of Keeps kept. The rule held for the owner's
own lives (39% hidden, 97% kept) and for other players' (32% hidden, 97% kept) alike.

**Per tag, on 1-2 kill rows** (keep rate = Keeps among the marked rows that carry the tag; with no
rule tag at all it is 1%: 8 Keeps in 768 rows):

| Tag | Rows | Keeps | Keeps no other rule tag saves | Keep rate |
|---|---|---|---|---|
| headshot | 546 | 62 | 26 | 11% |
| wall | 184 | 30 | 8 | 16% |
| prefire | 72 | 12 | 0 | 17% |
| jump (airborne, crouch-hop) | 139 | 10 | 0 | 7% |
| double (multi, quick-double) | 55 | 6 | 0 | 11% |
| flick (POV only) | 37 | 9 | 1 | 24% |
| melee | 16 | 14 | 6 | 88% |
| noscope (POV only) | 4 | 3 | 2 | 75% |
| long-range (not in the rule) | 58 | 14 | - | 24% |

- **Headshot is the problem:** it is on a third of all small lives and only 11% of those are kept,
  yet 26 small Keeps have no other rule tag. Without it the filter hides enough but loses Keeps.
- **Melee and noscope are near-certain keeps**, flick and long-range about one in four, jump and
  double no better than an untagged 2-kill life.
- **Fitting a tag set to these marks only reaches the bar's edge:** the best set of up to three tags
  (headshot, melee, flick) hides 50.1% and keeps 91.9%, but fitted on half the demos and scored on
  the other half it passed in 6 of 20 random splits (Keeps kept 77-94%, median 90.6%; hidden median
  51%). Not a rule to ship.
- **The 8 Keeps every filter loses** are what the tags cannot see: a blooper, a "randy" (lucky) shot
  while running, a bar shot across a long bridge, kills worth it for a cap or an edit idea.

**Decision:** keep today's list; no "Worth a look" filter. Tag chips that say why a life is worth a
look (#621's option 1) remain possible on their own, without hiding anything: melee and noscope earn
one, headshot and the jump and double tags do not set a small life apart.
