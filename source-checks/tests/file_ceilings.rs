//! A line ceiling per hot Rust file (#1179), the Rust twin of
//! `studio/src/main_js_budget.test.js` and `file_ceilings.test.js`.
//!
//! These are prompts to look, not limits to design around: a file that crosses
//! its ceiling is asking whether it still has one job (`docs/coding_standards.md`
//! section 1). Raise a number here only with the reason in the PR, or better,
//! move the code that belongs to another area into a module of its own.
//!
//! Lines count non-test code, the rule the standard gives for the 1,000-line
//! prompt: every line but those of the file's top-level test modules (under
//! `#[cfg(test)]` or `#[cfg(all(test, ..))]`, any visibility), each inline one
//! through its closing `}` and each `mod x;` its own lines, wherever it sits
//! (#2247), and nothing for `tests.rs` / `*_tests.rs` files. Each ceiling is the
//! size on the day it was set plus about 3%.
//!
//! Ceilings come down as well as up (#2172): one more than about 5% above its
//! file's size fails, so a PR that moves code out lowers the number to the new
//! size plus 3%, and the room it leaves is not spent later without a reason.
//! Every file over the 1,000-line prompt has a ceiling, the vendored
//! `dem-patch` (upstream's code, kept close to it) aside.

mod source_tree;

use source_tree::{
    non_test_code, non_test_line_numbers, non_test_lines, read, relative, rust_files,
    workspace_root,
};

/// The size prompt of `docs/coding_standards.md` section 1, in non-test lines.
const PROMPT_LINES: usize = 1000;
/// A ceiling may sit at most this many percent above its file's size.
const MAX_ROOM_PERCENT: usize = 5;
/// Folders whose files need no ceiling: vendored code kept close to upstream.
const NO_CEILING_NEEDED: &[&str] = &["dem-patch/"];

const CEILINGS: &[(&str, usize)] = &[
    // The Tauri managers: each wraps `native` for the UI; decisions belong in
    // `native` (docs/coding_standards.md, section 1).
    // Raised from 2250 to 2254 by #2055: take_folder_has_content looks inside a
    // take's subfolders (OBS mode's empty `take0000\all` is not a capture), on
    // top of #2045's batch hold of exec'd configs. Raised to 2260 by #2082:
    // `VerifiedBlock::no_video`, its fill and the one call into
    // no_video_takes.rs, which holds the logic; 2262 for mark_cut_short
    // giving the batch's end as the reason of a take with no video yet.
    // Raised to 2270 by #2066: `VerifiedBlock::obs_salvaged`, its fill, the
    // one call into salvaged_obs_takes.rs, which holds the logic, and
    // mark_cut_short giving the batch's end as the reason of a salvaged take;
    // 2276 for the `ObsSalvaged` event's arm, which hands the salvage to
    // Render While Capturing and the take check as `ObsStartedLate`'s does.
    // Raised to 2277 by #2113: Render While Capturing's rule stays here with
    // one more condition, that a Test Capture keeps its take. Raised to 2292
    // by #2113's round-5 review: that rule is its own small fn,
    // renders_while_capturing, so its three conditions have a test.
    // 2297 by #2115: mark_cut_short writing the cut OBS clip into its take's
    // state (the writing is `native::obs::take_state::note_cut_by_batch_end`).
    // Raised to 2303 by #2264: claim_batch claims the running flag and resets
    // what the last batch left in one lock, so a close just after Start reads
    // the new batch, and its refusal and reset have a test. Raised to 2307 by
    // #2300: the short-take check passes each block's plan, which a take with
    // no sound is held to (the logic is in take_length.rs). Raised to 2314 by
    // #2271's review: `VerifiedBlock::obs_not_recorded` and its fill, so Last
    // Batch shows a clip OBS didn't record as Missing, not "not reached"; the
    // marking is in clip_verdicts.rs. Raised to 2320 by #2067: a patched batch
    // drops the kill times it can't place from its jobs and its manifest, and
    // each captured OBS take keeps its own (the rules are in planned_kills.rs
    // and kill_list.rs). Raised to 2338 by #2388: the listener's
    // arm for the hook's freeze warning and `freeze_payload`, the event's
    // shape, with its test (the parsing is native's markers/game_freeze.rs,
    // the warning freeze_warning.js). Raised to 2341 by #621's tags: the `shots`
    // and `through` fields a highlight carries to the page. Raised to 2349
    // for a batch in hand of one Studio window at a time and marked in the
    // file its project was last saved in: the claim, the saved path's field
    // and reset, and their way to the manifest (the logic is in
    // batch_owner.rs and batch_project.rs). Raised to 2354 for the two together:
    // each grew within the 2341 it shared with the other.
    ("studio/src-tauri/src/capture_manager.rs", 2354),
    // The batch's poll loop and nothing else. Lowered from 1048 to its size
    // plus 3% once the stall check moved to stall.rs. Raised to 1004 for the
    // setting that says how an open game is left (part of #2273; the lines are
    // `batch_reuse::leave_lines`).
    ("native/src/capture_engine/watch.rs", 1004),
    // Raised from 2100 to 2102 by #1886: the import and the call that log a Custom
    // codec's argument hash line (the logic is in render_custom_args_log).
    // Raised from 2102 to 2118 by #2024, over the 2072 lines left once #2022
    // moved the scan's disk reads out: the batches-ended counter beside
    // `clears`, which the batch's end counts under the jobs lock and the Start
    // command takes (11 lines), the cancel counter with `cancel_row` (15), and
    // `remove_rows`, which counts a Queued row the remove commands and Delete
    // Take take out (20). Raised to 2122 by #2110: `RenderJobView::partial`
    // and its fill, which pass the scan's partial OBS take to the row (the
    // reading is `native::obs::take_state::partial_take`'s). Lowered to 2064
    // by #2116, its size (2004) plus 3%, once the Render tab's row view
    // (`RenderJobView` and `to_view`) moved to render_job_view.rs.
    // Raised to 2089 for #2362, #2535 and #2536 together, each within the old
    // number by itself: when the crash-recovery file is written, where a video
    // stops short of its take, and a lowered limit on renders at once. Raised
    // to 2140: a scan leaves out the takes still being captured (native's
    // take_writing.rs decides), and a row takes the frame count its render
    // makes as it starts. Raised to 2160 by #2365: each history entry says
    // whether it can be the take's own render, and only such a one stages the
    // take as Finished (the rule is `native`'s, `take_recorded::may_be_its_render`).
    // Raised to 2170 by #2128: "Colours" is handed to each render as it starts,
    // beside "Resumable renders" (its value is kept in render_live_colours.rs).
    // Raised to 2180 by part of #2273: the renderer's word that a video may stop
    // before its take does, which nobody can count, is noted beside "stops
    // short" (`note_on_render`; the rule is `native`'s, `renderer::stops_short`).
    ("studio/src-tauri/src/render_manager.rs", 2180),
    // Over the prompt with part of #2273: a chosen take that stays after all
    // gets a start one more pass, and one out of reach keeps its rows. Still one
    // job, when takes go by themselves; which may is `native`'s (`take_cleanup`).
    ("studio/src-tauri/src/take_cleanup_manager.rs", 1064),
    // Raised from 1300 to 1325 by #1553: the queue scan's one line of the kept
    // protocol-47 original as a copy, and the flag that tells the page it is
    // one; the decision is `native`'s (`protocol47_files::kept`). The scan's
    // progress event lives in `scan_events.rs` (#1737). Lowered to 1161 by
    // #2172, its size (1127) plus 3%. Raised to 1201 by #1972, its size (1166)
    // plus 3%: `SortedFiles`, what a scan made of its files, beside #2059's
    // `lost_directory`; which file is a copy is told in scan_copies.rs, and
    // whether a queued one is unchanged in scan_known.rs. #621's tags add the
    // `shots` and `through` fields' fill and their empty starts, beside
    // `flag_tags`, and the game's maps, passed to each demo's facts
    // (`ScanOptions`). Raised by #2299: what a scan adds to a highlight for its
    // tags is a function of its own (`with_facts`), which the look after a
    // damage also calls. +18: the demos that only look like copies go to the
    // page (#1584), and the step names a demo that is read whole; telling them
    // is scan_copies.rs's and native's whole_files.rs's. Raised to its size
    // with the demos a scan read going into the memory of the demos Studio
    // opened (#1584), whose own code is known_demos_cmd.rs.
    ("studio/src-tauri/src/scan_manager.rs", 1240),
    ("studio/src-tauri/src/audit_manager.rs", 760),
    // Raised from 820 by #1293: four saved panel sizes, fields of the
    // settings struct this file holds, so still its one job. Raised to 860
    // by #1819: the hints notice's saved flag, one more field of that struct.
    // Raised to 865 by the new look's switch (#2454), one more such field, and
    // to 890 by Likely Keeps' ticks (#2463), three more, and to 910 by the answer
    // to Setup's question and its flag (#2464), two more. Raised to 918 by the
    // look for a newer HLAE (#1492), one more.
    // Raised to 927 by #2128: the render colours setting, its fresh default and
    // the one an existing install keeps.
    ("studio/src-tauri/src/settings_manager.rs", 927),
    // Added by #2172 at its size (1209) plus 3%: decides whether the next
    // capture fits on the drive (Continue / Hold / CannotFit). Raised by the
    // Clips page's "Stop after this clip": it asks whether a take is still
    // settling (its logic is in stop_after_clip.rs).
    // Raised from 1250: the call that holds a settled take of another picture
    // size back, its logic in wrong_size_takes.rs.
    // Raised to 1260: a take that never settles is told to the page. And to
    // 1262: it says when a clip has settled, before its render is queued, as a
    // scan leaves out the takes still being captured (takes_recording.rs).
    // Raised to 1328, its size (1290) plus 3%: it keeps which takes the game
    // froze in, as it keeps the late and the salvaged ones
    // (`clip_verdicts::frozen_take` names them). Lowered to 1302, its size
    // (1264) plus 3%: how a take settles is capture_room_settle.rs's (#2273).
    ("studio/src-tauri/src/capture_room_manager.rs", 1302),
    // Added by #2080 at its size (1003) plus 3%: the Open from Explorer
    // handover, still its one job; the answer (closing, not responding, the
    // flushed reply) took it over the prompt. Its descriptor is in
    // pipe_security.rs and its tests in open_files_tests.rs. Set to its size
    // (1042) plus 3% with the way back for a close that leaves Studio open
    // (#2012), `take_open_files_again`, beside the flag it clears; raised
    // from 1073, its size (1084) plus 3%, with `Launch::Beside`, the copy
    // whose window says why it opened beside another.
    ("studio/src-tauri/src/open_files.rs", 1117),
    // The hook DLL's biggest areas.
    ("goldsrc-hooks/src/studio_panel.rs", 3500),
    // Raised from 4050 to 4070 by #2302: `on_purpose_part` and
    // `renamed_part`, the status line's "(on purpose)" / "(n of them on
    // purpose)" and "(renamed by the engine)" / "(n of them renamed ...)"
    // picked by the count.
    ("goldsrc-hooks/src/texture_hires.rs", 4070),
    // Lowered from 1750 to 1667 by #2172, its size (1618) plus 3%.
    ("goldsrc-hooks/src/deathmsg.rs", 1667),
    // Added by #2172, each at its size plus 3%: the kill feed's own font, its
    // even layout, Review's key handling, the batch runner and the sprays.
    ("goldsrc-hooks/src/deathmsg/font.rs", 1970),
    ("goldsrc-hooks/src/deathmsg/even.rs", 1325),
    // review_keys.rs lowered from 1096 to 928 by #1601, which moved its
    // 32-bit draw to review_keys_draw.rs, and to 902 by the keys' places on the
    // player's own keyboard (#1799), which are review_key_places.rs's. Raised
    // to 937 for the keys bound to chat, which the same hook keeps from the
    // game while the review takes keys.
    ("goldsrc-hooks/src/review_keys.rs", 937),
    // Raised to 1100 by #2265: the notes on the held pause and the lead-in
    // wait say the events pipe can also be missing because another program
    // took its name.
    // Raised from 1100 to 1105 by #1955: `refused_line`, the refused
    // command's log line with a password's value hidden, so a test pins it
    // (5 lines, on top of #2265's note, which reached 1100).
    // Raised from 1105 to 1114 by #2297: a notice helper beside its reply
    // helper, so what a batch says on its own is tagged [DoD Studio] and a
    // reply to its command is not (9 lines, on top of #1955's 1105).
    // Raised from 1114 to 1137 by #1765: a phase between a demo's load and
    // its schedule, for its recorded frames; the wait itself is in
    // batch/recorded_frames.rs.
    // Raised to 1144 by #2302: the arguments that pick a word by its count.
    ("goldsrc-hooks/src/batch.rs", 1144),
    ("goldsrc-hooks/src/spray_hltv.rs", 1054),
    ("goldsrc-hooks/src/spray.rs", 1042),
    ("goldsrc-hooks/src/demo_list_folders.rs", 1600),
    // Lowered from 1500 by #1400, which moved the Review tab's idle state
    // and the ask to review_ask.rs; #1994 moved the `viewdemo` line and the
    // load wait to review_load.rs. Lowered to 1415 by #1601, which moved the
    // queue file's parsing to review_queue_file.rs. Raised to 1418 by #2297:
    // its notice helper beside `say`, and to 1419 by #2302: the import that
    // picks a word by its count.
    ("goldsrc-hooks/src/review.rs", 1419),
    // Raised from 1350 by #1566: a forward seek from inside a POV demo's
    // gap starts at the recording, and a seek typed while a dem_forcehltv
    // switch loads goes to the switch; both are how a seek lands, this
    // file's one job. Then to 1380 by #1569: a third DemoPlayer.dll build
    // (2017, 7561) in its table. Then to 1400 by #1720: the module docs name
    // all three builds and how each is verified (its test helpers live in
    // `demo_seek_tests.rs`). Lowered to 1100 by #2113, which moved the calls
    // into DemoPlayer.dll's interface (the x86 `player` module) to
    // `demo_seek/player.rs`. Then to its size (1028) plus 3% by the room rule (#2172).
    // Raised to 1065 by #2526: its module lines, the calls that start, stop and
    // land the bodies' notes (the work is in demo_seek/bodies.rs), and the
    // player's `time_scale`, which the kill feed's restamping shares.
    ("goldsrc-hooks/src/demo_seek.rs", 1065),
    // The demo parsers (`dod`). Added by #2247 at its size (2001) plus 3%:
    // the user-message parsers, all after its `mod tests;` at the top, which
    // hid them from the count. One job, the demo's message formats.
    ("dod/src/lib.rs", 2061),
    // `native`. cfg_scan.rs raised from 1300 to 1411 (1370 plus 3%) by the
    // userconfig.cfg fix (part of #2273): `ENTRY_POINTS`' doc comment says why
    // that file is followed through an `exec`, not run at start, and why the
    // list is in run order; `read_config` stops loops per `exec` chain, so a
    // config exec'd twice is read at both places, and its `Walk` keeps one
    // copy of each line read twice and bounds files and reads apart. Raised to
    // 1456 (1414 plus 3%): the scan's doc comments say which folders it looks
    // in, and why autoexec.cfg is read only where no valve.rc is.
    ("native/src/game_config/cfg_scan.rs", 1456),
    // Added by #2172, each at its size plus 3%. messages.rs is the text
    // catalog for every `native` area, so it grows with the app. Raised from
    // 2237 to 2300 by #2121: its two lines on a batch sent to an open game.
    // Raised again by #2302: the arguments that pick a word by its count, and
    // to its size with two more catalogs in files of their own named here
    // (#1584), and one text each from #2387 (the rule for Captured) and #2474
    // (several maps). Raised from 2355 to 2400 by Combine Clips' line on a video
    // that came out short.
    ("native/src/messages.rs", 2400),
    // Raised to 1957 by #2247, its size (1900) plus 3%: the 188 lines after
    // its `mod tests;` (`CameraView` and the camera pose lookups) went
    // uncounted until the count stopped ending at an out-of-line test module.
    ("native/src/decals/decal_probe.rs", 1957),
    // Raised to 1318, its size (1280) plus 3%, for two more requests: the
    // scene collections and an input's mute, which `obs/borrowed.rs` puts back.
    // Raised to 1325 for one more `ObsError`: an OBS that came back after a
    // dropped connection and couldn't be set up again (`provision.rs`).
    // Raised to 1367, its size (1328) plus 3%: whether a start was sent to OBS.
    ("native/src/obs/client.rs", 1367),
    // Raised to 1201 by #2300: a take with no sound passes the input checks
    // and gets its activity-log line (the silent track is in ffmpeg_args.rs).
    // Raised to 1212 by #2067: the job carries its take's kill times and logs
    // them (the rules are in kill_times.rs).
    // Raised to 1229 by #1680: the job carries its picture's filter (which one
    // is decided in renderer/chroma_siting.rs), and stops there when it was
    // cancelled, or Studio closed, while FFmpeg was asked about it.
    // Raised to 1233 for the update that
    // says a video stops short of its take (the count is in stops_short.rs).
    // Raised again: what renders have claimed on a drive is read beside the
    // ledger's own key.
    // And again: a job counts its take's frames once more as it starts
    // (renderer/recount.rs) and says so.
    // And by #2128 and #2068: the modules of the picture's filter (what each
    // does is in renderer/colour_matrix.rs and bottom_up_rows.rs).
    // And by #2273: a job asks which export folders are connected
    // (renderer/unplugged.rs).
    // And again: the word that a video may stop short (renderer/stops_short.rs).
    ("native/src/hlcr/renderer.rs", 1255),
    ("native/src/maps/bsp.rs", 1139),
    ("native/src/patch/types.rs", 1082),
    // Added by #2241 at its size (1019) plus 3%: Rename Demos, still its one
    // job; the Undo log's journal lives in `demo_rename_journal.rs`. The
    // review's round 3 cases (a journal another program holds open at the
    // batch's end or at Undo, and the log read split by which journals it
    // adds) took it over the prompt.
    // Raised by #2273: the folders a batch renamed in, for the Undo tooltip.
    ("native/src/demo_rename.rs", 1060),
];

#[test]
fn hot_files_stay_under_their_ceiling() {
    let root = workspace_root();
    let mut over = Vec::new();
    for (rel, ceiling) in CEILINGS {
        let path = root.join(rel);
        assert!(
            path.is_file(),
            "{rel} is listed in file_ceilings.rs but does not exist: update the list (renamed or split?)"
        );
        let lines = non_test_lines(&path, &read(&path));
        if lines > *ceiling {
            over.push(format!(
                "{}: {lines} non-test lines, ceiling {ceiling}",
                relative(&path)
            ));
        }
    }
    assert!(
        over.is_empty(),
        "over the ceiling (a prompt to check the file still has one job; move code that belongs to \
         another area out, or raise the number with a reason in the PR):\n{}",
        over.join("\n")
    );
}

#[test]
fn no_ceiling_leaves_more_than_five_percent_unused_room() {
    let root = workspace_root();
    let loose: Vec<String> = CEILINGS
        .iter()
        .filter_map(|(rel, ceiling)| {
            let path = root.join(rel);
            let lines = non_test_lines(&path, &read(&path));
            has_too_much_room(*ceiling, lines).then(|| {
                format!(
                    "{rel}: {lines} non-test lines, ceiling {ceiling}: lower it to {}",
                    size_plus_three_percent(lines)
                )
            })
        })
        .collect();
    assert!(
        loose.is_empty(),
        "a ceiling more than {MAX_ROOM_PERCENT}% above its file's size: code moved out, so the \
         ceiling comes down to the new size plus 3% (#2172):\n{}",
        loose.join("\n")
    );
}

#[test]
fn every_file_over_the_size_prompt_has_a_ceiling() {
    let listed: Vec<&str> = CEILINGS.iter().map(|(rel, _)| *rel).collect();
    let missing: Vec<String> = rust_files()
        .into_iter()
        .filter_map(|path| {
            let rel = relative(&path);
            let exempt = NO_CEILING_NEEDED.iter().any(|dir| rel.starts_with(dir));
            let lines = non_test_lines(&path, &read(&path));
            (lines > PROMPT_LINES && !exempt && !listed.contains(&rel.as_str())).then(|| {
                format!(
                    "{rel}: {lines} non-test lines; add it at {}",
                    size_plus_three_percent(lines)
                )
            })
        })
        .collect();
    assert!(
        missing.is_empty(),
        "over {PROMPT_LINES} non-test lines with no ceiling in file_ceilings.rs (check it still has \
         one job, docs/coding_standards.md section 1, then list it, #2172):\n{}",
        missing.join("\n")
    );
}

/// True when `ceiling` sits more than `MAX_ROOM_PERCENT` above `lines`.
fn has_too_much_room(ceiling: usize, lines: usize) -> bool {
    ceiling * 100 > lines * (100 + MAX_ROOM_PERCENT)
}

/// The ceiling the header's rule gives a file of `lines` lines, rounded.
fn size_plus_three_percent(lines: usize) -> usize {
    (lines * 103 + 50) / 100
}

#[test]
fn room_is_measured_against_the_files_size() {
    assert!(!has_too_much_room(1050, 1000));
    assert!(has_too_much_room(1051, 1000));
    assert!(!has_too_much_room(1000, 1000));
    assert_eq!(size_plus_three_percent(1618), 1667);
    assert_eq!(size_plus_three_percent(1000), 1030);
}

#[test]
fn a_cfg_test_item_in_the_middle_of_a_file_does_not_end_the_count() {
    let path = workspace_root().join("goldsrc-hooks/src/example.rs");
    let src = [
        "fn a() {}",
        "#[cfg(test)]",
        "static LOCK: u8 = 0;",
        "fn b() {}",
        "#[cfg(test)]",
        "#[path = \"x_tests.rs\"]",
        "mod tests {",
        "    fn t() {}",
        "}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &src), 4);
}

#[test]
fn an_out_of_line_test_module_does_not_end_the_count() {
    let path = workspace_root().join("dod/src/example.rs");
    let mut src = vec!["#[cfg(test)]", "mod tests;"];
    src.extend(["fn code() {}"; 10]);
    let src = src.join("\n");
    assert_eq!(non_test_lines(&path, &src), 10);
    assert_eq!(
        non_test_line_numbers(&path, &src),
        (2..12).collect::<Vec<_>>()
    );

    let with_path = [
        "fn a() {}",
        "#[cfg(test)]",
        "#[path = \"x_tests.rs\"]",
        "mod tests;",
        "fn b() {}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &with_path), 2);
    assert_eq!(non_test_line_numbers(&path, &with_path), vec![0, 4]);
}

#[test]
fn an_inline_test_module_at_the_end_drops_through_its_closing_brace() {
    let path = workspace_root().join("dod/src/example.rs");
    let at_end = [
        "fn a() {}",
        "fn b() {}",
        "#[cfg(test)]",
        "mod tests {",
        "    fn t() {}",
        "}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &at_end), 2);
    let brace_below = [
        "fn a() {}",
        "#[cfg(test)]",
        "mod tests",
        "{",
        "    fn t() {}",
        "}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &brace_below), 1);
    let both = [
        "#[cfg(test)]",
        "mod helpers;",
        "fn a() {}",
        "#[cfg(test)]",
        "mod tests {",
        "}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &both), 1);
}

#[test]
fn a_test_module_in_the_middle_of_a_file_does_not_hide_the_code_after_it() {
    let path = workspace_root().join("analysis/src/example.rs");
    let one_line = [
        "fn a() {}",
        "#[cfg(test)]",
        "mod t { fn x() {} }",
        "fn b() {}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &one_line), 2);
    assert_eq!(non_test_line_numbers(&path, &one_line), vec![0, 3]);
    let spread = [
        "fn a() {}",
        "#[cfg(test)]",
        "mod cached_paths_tests {",
        "    fn x() {",
        "    }",
        "}",
        "pub fn b() {",
        "}",
    ]
    .join("\n");
    assert_eq!(non_test_line_numbers(&path, &spread), vec![0, 6, 7]);
    // `non_test_code`, which the other source checks judge, keeps the same lines.
    assert_eq!(
        non_test_code("analysis/src/example.rs", &spread),
        "fn a() {}\npub fn b() {\n}"
    );
}

#[test]
fn a_test_module_nested_in_another_module_counts_as_code() {
    let path = workspace_root().join("analysis/src/example.rs");
    let nested = [
        "mod outer {",
        "    #[cfg(test)]",
        "    mod t {",
        "        fn g() {}",
        "    }",
        "}",
    ]
    .join("\n");
    assert_eq!(
        non_test_line_numbers(&path, &nested),
        vec![0, 1, 2, 3, 4, 5]
    );
}

#[test]
fn a_brace_in_a_string_or_comment_does_not_end_a_test_module() {
    let path = workspace_root().join("goldsrc-hooks/src/example.rs");
    let src = [
        "fn a() {}",
        "#[cfg(test)]",
        "mod tests {",
        "    // a } in a comment",
        "    const S: &str = \"}\";",
        "    const RAW: &str = r#\"",
        "}",
        "\"#;",
        "}",
        "fn b() {}",
    ]
    .join("\n");
    assert_eq!(non_test_line_numbers(&path, &src), vec![0, 9]);
}

#[test]
fn a_test_module_with_a_visibility_is_recognised() {
    let path = workspace_root().join("native/src/example.rs");
    for vis in ["pub ", "pub(crate) ", "pub(super) ", "pub(in crate::hd) "] {
        let at_end = format!(
            "fn a() {{}}\nfn b() {{}}\n#[cfg(test)]\n{vis}mod tests {{\n    fn t() {{}}\n}}"
        );
        assert_eq!(non_test_lines(&path, &at_end), 2, "{vis}");
        let out_of_line = format!("#[cfg(test)]\n{vis}mod tests;\nfn a() {{}}");
        assert_eq!(non_test_line_numbers(&path, &out_of_line), vec![2], "{vis}");
    }
}

#[test]
fn a_cfg_all_test_module_is_test_code_but_a_cfg_any_test_module_is_not() {
    let path = workspace_root().join("native/src/example.rs");
    let windows_only = [
        "fn a() {}",
        "#[cfg(all(test, windows))]",
        "mod tests {",
        "    fn t() {}",
        "}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &windows_only), 1);
    // `review_keys.rs`' 32-bit draw module builds outside tests too.
    let shipped = [
        "#[cfg(any(target_arch = \"x86\", test))]",
        "mod draw;",
        "#[cfg(all(not(test), windows))]",
        "mod prod {",
        "}",
        "fn a() {}",
    ]
    .join("\n");
    assert_eq!(non_test_lines(&path, &shipped), 6);
}
