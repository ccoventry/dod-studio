# Grenade and rocket kills: which life threw them

A grenade or rocket can kill after its thrower has died, and even after he has respawned. `analysis/src/kill.rs` gives such a kill to the life it was thrown in with time bounds (`fired_in_the_life_before`, #1091, #1591): a projectile kill by a dead killer, or one landing at most 2.5 s after his respawn and 5.5 s after his death, goes to the life before. #1620 asked whether a demo records the throw itself, so the kill could be given to the life it was thrown in directly. This is the measurement. Probe: `analysis/examples/projectile_throw_probe.rs`.

**Verdict: the throw is in the demo, but not for every kill, and where it is, it agrees with the bounds every time.** Nothing was built: the link would replace the bounds in no surveyed kill.

## What a demo carries

- **The projectile is an entity with an owner.** A thrown grenade is `models/w_grenade.mdl`, `w_stick.mdl` or `w_mills.mdl`; a rocket is `w_bazooka_rocket.mdl`, `w_pschreck_rocket.mdl` or `w_piat_rocket.mdl`. Their `entity_state_t` deltas carry `owner`, the thrower's entity index (the `DeathMsg` killer index), in POV and HLTV demos alike (field names read from the demos' own delta descriptions).
- **It appears at the throw, beside the thrower** (within 128 units of his origin; a POV recorder's own origin is in `svc_clientdata`, since his entity in the snapshot has none), and **it leaves the entity list when it explodes**: of 12,267 linked kills in the survey below, the projectile was gone in the same update as the `DeathMsg` for 10,803 (88%), between 0.25 s before and 0.15 s after it for 95%, and 0.25-0.5 s before it for another 4.4% (a POV recording losing sight of it just before it goes off).
- A primed grenade is two entities: the first throw, gone again when it is caught (`docs/goldsrc_hltv_animation_fix.md` §13), then the live one thrown later. The second is the one that kills, and its appearance is the throw that counts.
- `weapons/grenthrow.wav` also marks a plain throw with the thrower's entity index, but not a primed one; the entity covers both.

## How often a kill links to its projectile

Linked: a projectile owned by the killer left the entity list between 0.5 s before and 1 s after the kill. Surveyed: every demo in the PRE install's `dod\` folder plus `test-fixtures/ci_fixture.dem` and the owner's #1591 demo (`k4-draft91325-nutty-saints-axis`, POST): 488 demos read, 4 that don't parse and 3 whose frame times are all zero (`primer_test`, `wsod25_ply2_m3_h2_m00cat`, `dodstudio_1134_pre_hltv_saved`) left out. HLTV means the demo carries `svc_hltv`.

| | demos | projectile kills | linked |
| --- | --- | --- | --- |
| HLTV | 55 | 2,369 | 2,142 (90.4%) |
| HLTV, without the four `dod_lennon5_b1` halves | 51 | 2,172 | 2,123 (97.7%) |
| POV, the recorder's own kills | 433 (349 with one) | 1,538 | 1,425 (92.7%) |
| POV, every kill in the kill feed | 433 | 18,165 | 9,974 (54.9%) |
| the 36 `solifotw-*` (about 24 recorders), recorder's own | 36 | 182 | 169 (92.9%) |
| rockets (all POV, one `sas-3v3-rennes` demo holds most) | | 17 | 17 |

Why the rest don't link:

- **HLTV on `dod_lennon5_b1`: no projectile at all.** 165 of its 197 grenade kills have no grenade entity within 2 s. Lennon maps fill the snapshot (the entity limit behind #207's crash), and the proxy's snapshots leave grenades out. One map, but it means an HLTV demo can lose every projectile.
- **The killer's projectile left the view early (POV, 79 of the recorder's 113 unlinked).** The recorder's own grenade flew out of what the server sent him and exploded unseen; it was gone more than 0.5 s before the kill. In 10 of these the grenade lived under 1 s: caught, and the primed grenade thrown afterwards never appeared in a snapshot (thrown with its fuse almost burnt, it can explode before the next update).
- **No projectile within 2 s (14 HLTV kills on other maps, 19 POV):** the same short-fuse throw, or a grenade exploding in the hand.
- **POV, other players' kills:** half their projectiles are never in the recorder's view. Only the recorder's kills make highlights in a POV demo (`highlights.rs`), but every player's streaks are built.

## Does it disagree with the bounds?

Where the throw's life is certain (the projectile was seen at the throw, or first seen in an earlier life than the kill's), the probe compares it with the streak `kill.rs`'s bounds pick:

- **No disagreement** in 9,530 such kills (2,142 HLTV, 7,388 POV), about 1,670 of them landing within 6 s of the killer's death. Every one of those was thrown before the death.
- **#1591's case is among them:** in `k4-draft91325-nutty-saints-axis` m00cat's Stick grenade appears at 136.28 s, he dies at 137.68 s, respawns, and it kills at 139.03 s. Link and bounds both give it to the life he threw it in.
- **37 linked kills landed after the killer had already respawned** (31 demos, 30 Stick and 7 Mk2 grenades, 1.13-5.20 s after his death): the #1591 case. The grenade was in the world before the death in all 37, and the bounds give all 37 to the life before. No grenade thrown after a respawn killed within the bounds' 2.5 s.
- **Rockets:** 7 of the 17 rocket kills landed after their shooter died (fired 0.4-0.8 s before), none after a respawn. The rocket bound #1620 asks about is still untested by data: no demo here has a rocket kill after its shooter's respawn.
- No projectile kill was thrown two lives before the kill.

## Why it wasn't built

The brief for #1620 was to build the link only if at least 99% of projectile kills link, POV and HLTV. They don't: 92.7% of a POV recorder's own, 90.4% in HLTV (97.7% without one map). The bounds would stay as the fallback for the rest, so the code would carry both, and in every kill the link can decide it gives the bounds' answer. It would cost a projectile tracker in the analysis pass (entity replay of every snapshot, the recorder's clientdata, view exits in POV) and a cache schema bump, for no highlight that changes in 488 demos.

What would make it worth building: a rocket kill shortly after its shooter's respawn (the bounds' one untested case, #1620's first point), or a grenade thrown within 2.5 s of a respawn that kills, which the bounds would give to the life before. The probe lists both (`--list`, `# disagree` lines) and is the check to rerun when new demos arrive.

## Weapon ids 15 and 16

No `DeathMsg` in the 488 demos carries weapon 15 or 16 (`dod/src/lib.rs`'s "something related to grenades"). Whatever they are, they never name a kill, so the life-before rule missing them changes nothing.
