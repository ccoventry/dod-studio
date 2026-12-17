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
| #621's tags and a "Worth a look" filter | Spike proposed | The rows the owner keeps but kill count ranks low are 1-2 kill lives with a reason a tag could find; #621's tags: noscope, cap, prefire and wall reached 79-97% recall against the WSOD25 notes; nade, jump, double and flick 59-68%, long shot 40% (#621); never scored against the owner's Keep/Skip marks |
| Commercial auto-clippers (CS2) | Nothing to adopt | They key on kill events, multi-kills and clutches, the signals Studio already reads, and none reads GoldSrc demos |

## The spike as proposed

Time box 4 h, no game. Merge `dev` into `rnd/highlight-detection` (#621's branch), run its probe over
the demos the owner has marked, and test the rule "show every life of 3 or more kills, and a 1-2 kill
life only when it has a tag". It passes if it hides at least half of the marked rows and keeps at
least 90% of the Keeps (hiding every 1-2 kill life hides 80% and loses 38%). A pass leads to tag chips
and the filter on the Highlights page (#621's options 1 and 2); a fail keeps today's list and records
here which tags fell short.
