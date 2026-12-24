# Grenade and rocket kills: which life threw them

A grenade or rocket can kill after its thrower has died, and even after they have respawned. `analysis/src/kill.rs` gives such a kill to the life it was thrown in with time bounds (`fired_in_the_life_before`, #1091, #1591): a projectile kill by a dead killer, or one landing at most 2.5 s after their respawn and 5.5 s after their death, goes to the life before. #1620 asked whether a demo records the throw itself, so the kill could be given to the life it was thrown in directly. This is the measurement. Probe: `analysis/examples/projectile_throw_probe.rs`.

**Verdict: the throw is in the demo, but not for every kill, and where it decides the life, it agrees with the bounds every time.** Nothing was built: the link would change no kill in the survey.

## What a demo carries

- **The projectile is an entity with an owner.** A thrown grenade is `models/w_grenade.mdl`, `w_stick.mdl` or `w_mills.mdl`; a rocket is `w_bazooka_rocket.mdl`, `w_pschreck_rocket.mdl` or `w_piat_rocket.mdl`. Their `entity_state_t` deltas carry `owner`, the thrower's entity index (the `DeathMsg` killer index), in POV and HLTV demos alike (field names read from the demos' own delta descriptions).
- **It appears at the throw, beside the thrower** (within 128 units of their origin; a POV recorder's own origin is in `svc_clientdata`, since their entity in the snapshot has none), and **it leaves the entity list when it explodes**: of the 10,827 linked kills in the survey below, the projectile was gone in the same update as the `DeathMsg` for 9,515 (88%), between 0.25 s before and 0.15 s after it for 95%, and 0.25-0.5 s before it for another 4.5% (a POV recording losing sight of it just before it goes off).
- A primed grenade is two entities: the first throw, gone again when it is caught (`docs/goldsrc_hltv_animation_fix.md` §13), then the live one thrown later. The second is the one that kills, and its appearance is the throw that counts.
- `weapons/grenthrow.wav` also marks a plain throw with the thrower's entity index, but not a primed one; the entity covers both.

## How the probe links and counts

- **Linked:** a projectile of the killer's, of the kill's kind (a grenade model for a grenade kill, of either side since a player can throw the other side's; a rocket for a rocket kill), left the entity list between 0.5 s before and 1 s after the kill. When several did (426 kills, 3.9%), the nearest removal wins.
- **Counted once per recording.** Six POV demos and the HLTV demo of one half count one grenade up to seven times, so the kill figures are recordings of fewer moments. Byte-identical files are read once (12 copies in the pool skipped). Team kills are left out (1,513), as `kill.rs` leaves them out of streaks.
- **A projectile out of a POV recording's view and back** (same model and owner, within 6 s, not in its owner's hand) is taken for the same one, which can join two grenades of one player. So the life is decided from the sighting that started the projectile's last stretch in view; both figures are below.
- **The bounds are re-implemented in the probe** (`Life::bounds_say_before`), on frame times and per slot, with `mortality.rs`'s rules for death and spawn. Round resets, which open a new streak for everyone in `kill.rs`, and reconnects into another slot are not modelled; see the check against the real analysis below.

## How often a kill links to its projectile

Surveyed: every demo in the PRE install's `dod\` folder plus `test-fixtures/ci_fixture.dem` and the owner's #1591 demo (`k4-draft91325-nutty-saints-axis`, POST). After 12 byte-identical copies, 4 demos that don't parse and 4 whose frame times are all zero (`primer_test`, `wsod25_ply2_m3_h2_m00cat`, `dodstudio_1134_pre_hltv_saved`, `dodstudio_1134_pre_pov_saved`; the probe skips these itself), 475 demos remain, on 26 maps. HLTV means the demo carries `svc_hltv`.

| | demos | projectile kills | linked |
| --- | --- | --- | --- |
| HLTV | 50 | 1,978 | 1,787 (90.3%) |
| HLTV, without the four `dod_lennon5_b1` halves | 46 | 1,796 | 1,770 (98.6%) |
| POV, the recorder's own kills | 425 (341 with one) | 1,385 | 1,280 (92.4%) |
| POV, every kill in the kill feed | 425 | 16,439 | 9,040 (55.0%) |
| the 36 `solifotw-*` files (about 24 recorders), recorder's own | 36 | 168 | 157 (93.5%) |
| rockets, all in one POV demo (`sas-3v3-rennes-allies`) | 1 | 16 | 16 |

**Who the POV figures cover.** The 425 POV demos carry 64 recorder names, but one player often records under several (dyelife under at least three spellings), and most are one team's (dicE) league and WSOD25 halves: m00cat, element, warchyld, stealth, Gorilla and dyelife record about 270 of them. The `solifotw-*` row is the check across players: Frags of the Week demos sent in by about 24 different community players (three of the 36 files are byte copies of `ktps8w6-*` halves; the survey counts them under those names, this row under both). It gives the same rate as the whole pool.

Why the rest don't link:

- **HLTV on `dod_lennon5_b1`: almost no projectiles.** 154 of its 165 unlinked grenade kills have no grenade entity within 2 s. Lennon maps fill the snapshot (the entity limit behind #207's crash), and the proxy's snapshots leave grenades out. One map, but it means an HLTV demo can lose nearly every projectile.
- **The killer's projectile left the view early (POV, 74 of the recorder's 105 unlinked).** The recorder's own grenade flew out of what the server sent them and exploded unseen; it was gone more than 0.5 s before the kill. Another 4 left the list more than 1 s after the kill.
- **No projectile of the killer's at all (HLTV, 26 on other maps; POV, 27 of the recorder's).** For 7 HLTV kills nothing left the list within 2 s; for 19, other players' projectiles did, but none left it at the kill within 300 units of the victim, so none of them is the grenade that killed. There is no sign of a grenade picked up and thrown back under another owner: in `wsod25_grp1_h1_hltv` at 1447.79 s the nearest was last seen 997 units from the victim, at 1691.03 s 1,734. These are throws that never reached a snapshot: a primed grenade thrown with its fuse almost burnt can explode before the next update, or one explodes in the hand.
- **POV, other players' kills:** half their projectiles are never in the recorder's view. Only the recorder's kills make highlights in a POV demo (`highlights.rs`), but every player's streaks are built.

## Does it disagree with the bounds?

Where the throw's life is certain (the projectile was seen at the throw, or first seen in an earlier life than the kill's), the probe compares it with the life the bounds pick:

- **No disagreement in 7,907 such kills** (1,787 HLTV, 6,120 POV), deciding from the last stretch in view. Deciding from the merged first sighting instead gives 8,465 (POV 6,678), also with no disagreement.
- **1,495 of them landed within 6 s of the killer's death.** Every projectile was first seen before their respawn: 1,142 before their death, 145 in the update of their death (dropped as they died), and 208 while they were dead (POV only: a grenade that came into the recorder's view after the death; HLTV has none). The last two are put in the life the death ended, a sound inference but not an observed throw before the death.
- **31 linked kills landed after the killer had respawned** (the #1591 case): 28 Stick and 3 Mk2 grenade kills, 1.13-5.20 s after the death, in 25 demos. Grouped by map, killer, victim and weapon they are 17 moments, since several recordings show the same kill. The bounds give all 31 to the life before, and so does the link. No grenade thrown after a respawn killed within the bounds' 2.5 s.
- **#1591's case is among them:** in `k4-draft91325-nutty-saints-axis` m00cat's Stick grenade appears at 136.28 s, they die at 137.68 s, respawn, and it kills at 139.03 s.
- **Rockets:** all 16 rocket kills are in one demo, `sas-3v3-rennes-allies` (one recorder, one half), so the rocket figures rest on that demo alone. 7 of the kills (5 rockets, one of them a triple) landed after their shooter died, fired 0.44-0.76 s before; none landed after a respawn. The rocket bound #1620's first point asks about is still untested by data.
- No projectile kill was thrown two lives before the kill.

**Checked against the real analysis.** `Analysis::try_from_bytes` on `k4-draft91325-nutty-saints-axis` and three PRE demos with after-respawn projectile kills (`ktps8w7-dyelife_over_harr_h2`, `solifotw-leo`, `sas-3v3-rennes-allies`): each projectile kill that lands after its killer's respawn within 6 s of their death (4 kills; `solifotw-leo` has none) sits in a streak of its own, ahead of the streak holding the killer's next kill of their new life. In `k4-draft91325-nutty-saints-axis` it is the streak right before that one, the life they threw it in; in the other two a death or round reset falls between, so the streak index alone doesn't name the life, but the kill is not in the new life's streak.

## Why it wasn't built

Replacing the bounds needs nearly every kill to link, or the bounds stay as a fallback and the code carries both. The bar set for this R&D was 99% of projectile kills, POV and HLTV, and they fall short: 92.4% of a POV recorder's own, 90.3% in HLTV (98.6% without one map). And in every kill the link can decide, it gives the bounds' answer. It would cost a projectile tracker in the analysis pass (entity replay of every snapshot, the recorder's clientdata, view exits in POV) and a cache schema bump, for no highlight that changes in 475 demos.

What would make it worth building: a rocket kill shortly after its shooter's respawn (the bounds' one untested case, #1620's first point), or a grenade thrown within 2.5 s of a respawn that kills, which the bounds would give to the life before. The probe lists both (`--list`, `# disagree` lines) and is the check to rerun when new demos arrive.

## Weapon ids 15 and 16

No `DeathMsg` in the 475 demos carries weapon 15 or 16 (`dod/src/lib.rs`'s "something related to grenades"; the probe prints a `# weapon` line for each). Whatever they are, they never name a kill, so the life-before rule missing them changes nothing.
