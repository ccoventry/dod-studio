# docs/

Reference for people and coding agents working on DoD Studio. Work in progress lives in GitHub issues and PRs, not here. Where a doc and the code disagree, the code wins; fix the doc.

## Start here
- [features.md](features.md) — what DoD Studio does today, page by page.
- [app_architecture.md](app_architecture.md) — how the Tauri app, `native` and the parsers fit together, and the rules they follow.
- [coding_standards.md](coding_standards.md) — how code here is written: one area per file, one task per function, names, types, errors, duplication, tests, third-party tool versions.
- [ui_guidelines.md](ui_guidelines.md) — how Studio's pages talk and behave: plain copy, chips and legends, grey out rather than explain after the click, warn rather than restrict, what a feature may decide for the user, keyboard shortcuts.
- [goldsrc_dod_quirks.md](goldsrc_dod_quirks.md) — engine and DoD behaviour the pipeline depends on. Read before touching capture or patching.
- [vac_safety.md](vac_safety.md) — what keeps the hook DLL away from VAC-secured servers.

## Capture and render
- [hlae_protocols.md](hlae_protocols.md) — launching HLAE, how a batch ends, checking a take.
- [command_tiers.md](command_tiers.md) — which commands Initial and Scheduled Commands refuse, warn about or ignore, and why.
- [direct_to_video_capture.md](direct_to_video_capture.md) — capturing straight to video with `mirv_movie_ffmpeg`.
- [hlae_ffmpeg_ini_reading.md](hlae_ffmpeg_ini_reading.md) — how Windows reads HLAE's `ffmpeg.ini` (measured), which the HLAE FFmpeg row copies.
- [intermediate_codec_comparison.md](intermediate_codec_comparison.md) — which codec to render 300 fps clips to for VEGAS: render time, size and VMAF on the slow-motion and Frame Blend paths, measured (#1816).
- [rendering.md](rendering.md) — what sets a render's speed (CPU for ProRes, the NVENC preset on one shared encoder, a SATA drive's read speed), the colour conversion renders use, and what the 2026-12-17 step-back review of rendering checked.
- [nvenc_direct_capture.md](nvenc_direct_capture.md) — capturing straight to HEVC NVENC through HLAE's pipe with no render step, measured on both builds: quality, capture speed by preset, frames, sound sync, VEGAS import (#1863).
- [obs_alternate_capture.md](obs_alternate_capture.md) — OBS as a capture method: the settings Studio gives OBS, OBS measured against HLAE, how it is driven, failure modes, open questions.
- [vegas_nameplates.md](vegas_nameplates.md) — each player's nameplate picture on its own track above their clips in VEGAS Pro: setting it on the Players tab, the clip list the EDL export saves, and the VEGAS script (#429).
- [capture_to_vegas_path.md](capture_to_vegas_path.md) — the whole path from a captured highlight to a clip on the VEGAS timeline: each step, who does it, what it costs, and what the step-back review of that area checked.
- [vegas_scripts.md](vegas_scripts.md) — the VEGAS scripts DoD Studio ships, what each does, and Add Scripts to VEGAS…, which installs the ones you pick and flags copies older than this version's (#2067, #1928).
- [vegas_kill_markers.md](vegas_kill_markers.md) — a marker at every kill on a VEGAS timeline: using the script, which clips have kill times, what a rerun replaces and why a clip was skipped (#2067).
- [vegas_relink.md](vegas_relink.md) — relinking a VEGAS project you are already editing after its clips were renamed or moved, keeping the edit: the relink list Studio saves, the VEGAS script, and its format (#1514).

## Demo analysis
- [highlight_finding.md](highlight_finding.md) — how a demo becomes a list of highlights (lives, D18, the scan), parse speed and failures across the library, how the owner picks, and what the step-back review of this area checked.
- [demo_analyzer_load_performance.md](demo_analyzer_load_performance.md) — making the Demo Analyzer open demos fast.
- [position_data_in_demos.md](position_data_in_demos.md) — what player position data demos carry (fields, rates, POV vs HLTV coverage) and what stats it allows (#448).
- [demo_stats_feasibility.md](demo_stats_feasibility.md) — which league stats a demo can and cannot give (#192).
- [goldsrc_projectile_kills.md](goldsrc_projectile_kills.md) — which life a grenade or rocket kill was thrown in: the projectile entity and its `owner`, how often a kill links to it in POV and HLTV demos, and why the time bounds in `kill.rs` stay (#1620).
- [match_and_half.md](match_and_half.md) — telling a demo's match and half from its contents, and the rules behind it (#685).
- [goldsrc_demo_salvage.md](goldsrc_demo_salvage.md) — how a demo is put together, how Studio repairs damaged ones (`analysis::repair`) and the R&D behind it, and the engine's entity-packet flush rule (#15).
- [goldsrc_demo_editing.md](goldsrc_demo_editing.md) — rewriting what happens in a demo: moving a player, filling seconds the demo never had, moving the recorder's view, and edit-the-file versus fake-it-in-the-hook (#1469).
- [dod_versions.md](dod_versions.md) — which DoD version a demo was recorded on: the client.dll fingerprint in its server info, what is verified (#1542).
- [goldsrc_protocol_47.md](goldsrc_protocol_47.md) — protocol-47 demos (2004 and a little after): what the game does with one (`playdemo` warns and plays it, `viewdemo` refuses it in Core.dll; plain hl.exe doesn't survive these old demos, Studio's launch plays them), what differs from protocol 48 (only the protocol number), how they are read, and converting one, which Studio does for every `viewdemo` path and, in bulk with an Undo, for the files themselves from the Demo Auditor's Damaged Demos tab (#239, #1549, #1553).

## Reviewing highlights
- [phone_review.md](phone_review.md) — reviewing highlights on the phone: the demo played in the phone's browser by the web viewer, measured (load time, fps, payload, memory), where Studio keeps Keep / Maybe / Skip marks, and the proposed build steps (#2098).

## The hook DLL (`goldsrc-hooks`)
- [goldsrc-hooks/README.md](../goldsrc-hooks/README.md) — what each module does, how to build the DLL and test it in the game.
- [dodstudio_commands.md](dodstudio_commands.md) — every `ds_*` cvar and command. Also the source of the wiki's Commands page.
- [hook_setting_rules.md](hook_setting_rules.md) — how a hook console name is chosen and what its setting defaults to (stock look by default); moved out of CLAUDE.md, which keeps a summary.
- [goldsrc_offline_analysis.md](goldsrc_offline_analysis.md) — read the shipped files before proposing a live test: pefile and capstone, `client.dll`'s RTTI, the sources to cross-check, the traps, and what to check before concluding from a test.
- [goldsrc_client_dll_internals.md](goldsrc_client_dll_internals.md) — how DoD's `client.dll` is wired and how the hook reaches it.
- [goldsrc_client_dll_survey.md](goldsrc_client_dll_survey.md) — what in `client.dll` can be controlled.
- [goldsrc_hw_dll_survey.md](goldsrc_hw_dll_survey.md) — what in `hw.dll` HLAE already owns, how the engine reads a `playdemo` demo, and what is left.
- [goldsrc_viewdemo.md](goldsrc_viewdemo.md) — how `viewdemo` plays and seeks a demo.
- [goldsrc_in_game_ui.md](goldsrc_in_game_ui.md) — the game's own menus (GameUI, vgui2): layering of `.res` files, menu commands, how DoD Studio's in-game window is built, and the traps found.
- [goldsrc_linux_debug_symbols.md](goldsrc_linux_debug_symbols.md) — Valve's own names from DoD's unstripped Linux builds: the `client.dll` name map, user message layouts, and how far to trust them (#1127).
- [goldsrc_linux_symbols.md](goldsrc_linux_symbols.md) — Valve's unstripped Linux engine (`sw.so`, `engine_i486.so`, `demoplayer.so`): how to fetch them anonymously and name `hw.dll`'s functions from them (#1133).

### Per feature
- [goldsrc_death_notices.md](goldsrc_death_notices.md) — the kill feed (`ds_hud_deathmsg`).
- [goldsrc_decals.md](goldsrc_decals.md) — clearing decals at runtime.
- [goldsrc_ex_interp.md](goldsrc_ex_interp.md) — raising the interpolation ceiling.
- [goldsrc_hltv_animation_fix.md](goldsrc_hltv_animation_fix.md) — gun animations in HLTV demos.
- [goldsrc_forcehltv_pov.md](goldsrc_forcehltv_pov.md) — watching another player in a POV demo with `dem_forcehltv 1`: what the demo holds, what the in-eye view lacks and why (#1452).
- [goldsrc_hltv_missing_gunshots.md](goldsrc_hltv_missing_gunshots.md) — putting back the gunshots HLTV and POV demos lose (`ds_sound_restore_gunshots`).
- [goldsrc_hud_suppression.md](goldsrc_hud_suppression.md) — the shared pattern for hiding or silencing what DoD draws, plus voice-command muting.
- [goldsrc_crosshair.md](goldsrc_crosshair.md) — hiding the crosshair, the spectator crosshair under `spec_match_pov`, the crosshair's scale and pixel-perfect draw (§4) and its drawn border (§5).
- [goldsrc_player_info.md](goldsrc_player_info.md) — `client.dll`'s per-player record `g_PlayerExtraInfo` (layout, who writes `health`), what POV and HLTV demos fill in it, and the name plates drawn from it (#1130).
- [goldsrc_hud_elements.md](goldsrc_hud_elements.md) — the HUD elements' vftable stub (`ds_hud_hide_teammate_info`), what each element draws, and where `ds_hud_hide_element`'s names went when #342 retired it.
- [goldsrc_objective_icons.md](goldsrc_objective_icons.md) — placing the objective icons.
- [goldsrc_scoreboard.md](goldsrc_scoreboard.md) — hiding the scoreboard.
- [goldsrc_spectator_bars.md](goldsrc_spectator_bars.md) — the spectator top and bottom bars.
- [goldsrc_spectator_camera.md](goldsrc_spectator_camera.md) — keeping the camera on one player, the in-eye camera on a prone or crouching player (#329, #1144) and its pitch while they crawl (#1892), the death cam when they die, the chase cameras drawing the players around them (#918), and the first-person view a POV demo left stuck level (#1958).
- [goldsrc_sprays.md](goldsrc_sprays.md) — how `hw.dll` turns a player's spray into a texture, why HLTV demos draw a bullet hole instead, and the two detours that draw a spray there instead, the one the Players table gives that player (#428).
- [goldsrc_xray.md](goldsrc_xray.md) — X-ray (`ds_spec_xray_show`): what CS:GO's GOTV X-ray does, and how DoD Studio draws players through walls as soft, shaded, team-coloured silhouettes (#1297, #1742).

## Project
- [versioning_and_releases.md](versioning_and_releases.md) — version numbers, channels and how a release is cut.
- [relay/README.md](../relay/README.md) — the Cloudflare Worker a sent report goes through: what it takes and keeps, its limits, and putting it live. What users are told about reports is the README's [Privacy](../README.md#privacy).
- [housekeeping.md](housekeeping.md) — the routine pass that keeps PRs, issues, branches, docs, CLAUDE.md, the coding-standards trend, CI, dependencies and the agents' notes current: what each part checks, and the report-first rule.
- [dev_workflow.md](dev_workflow.md) — how a PR gets into `dev` (CI, reviews, test steps, the merge train), with CI job times, review rounds and time to merge measured, and what the dev-workflow step-back review checked.
- [pr_rules.md](pr_rules.md) — the full rules for issues, PRs, review findings comments, test steps and merging; moved out of CLAUDE.md, which keeps a summary.
- [ci_rules.md](ci_rules.md) — the rules for changing CI workflows and rulesets; moved out of CLAUDE.md, which keeps a summary.
- [studio_everyday_use.md](studio_everyday_use.md) — where the owner's everyday time in Studio goes (reviewing, tuning a look by capture and render, pruning the queue, repeated messages), measured from activity logs, what the UI facelift covers of it, what the step-back review of this area checked, and how long Watch in Game and Test Capture take as built (#2113).
- [step_back_reviews.md](step_back_reviews.md) — the review that asks whether one area of the app (capture, rendering, the VEGAS path, analysis, everyday use, dev workflow) is still built the best way: what it contains, the rotation, and the log.
- [third_party_notices.md](third_party_notices.md) — the libraries whose licences ask for more than a licence file, or aren't open source (UnRAR, for reading .rar files), and the MIT code our work derives from (HLAE's DemoTools, for converting protocol-47 demos).
- [../tools/agent-kit/](../tools/agent-kit/README.md) — dev-only helpers for testing the app: the shared game lock, playing demos to the end on PRE and POST, a throwaway Studio driven over CDP, frame checks and the comparison-video stopwatch, the activity log, the open-PR board, issue audits, open PRs by file, demos and kill moments from the analyzer cache, the hook log by game run, and HLAE's command names.

## Folders
- [wiki/](wiki/) — source for the GitHub wiki, published when `main` changes.
- [archive/](archive/) — finished design records that code still cites, and superseded research (spectator bars R&D, the OBS design, the 2026-08 capture/render UX audit, the HLCR parity notes), the #1107 codebase audit findings (`archive/codebase_audit_1107.md`). History, not current state.
