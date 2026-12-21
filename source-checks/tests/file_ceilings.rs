//! A line ceiling per hot Rust file (#1179), the Rust twin of
//! `studio/src/main_js_budget.test.js` and `file_ceilings.test.js`.
//!
//! These are prompts to look, not limits to design around: a file that crosses
//! its ceiling is asking whether it still has one job (`docs/coding_standards.md`
//! section 1). Raise a number here only with the reason in the PR, or better,
//! move the code that belongs to another area into a module of its own.
//!
//! Lines count non-test code, the rule the standard gives for the 1,000-line
//! prompt: everything before the file's first top-level `#[cfg(test)]`, and
//! nothing for `tests.rs` / `*_tests.rs` files. Each ceiling is the size on the
//! day it was set plus about 3%.

mod source_tree;

use source_tree::{non_test_lines, read, relative, workspace_root};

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
    ("studio/src-tauri/src/capture_manager.rs", 2292),
    // Raised from 2100 to 2102 by #1886: the import and the call that log a Custom
    // codec's argument hash line (the logic is in render_custom_args_log).
    // Raised from 2102 to 2118 by #2024, over the 2072 lines left once #2022
    // moved the scan's disk reads out: the batches-ended counter beside
    // `clears`, which the batch's end counts under the jobs lock and the Start
    // command takes (11 lines), the cancel counter with `cancel_row` (15), and
    // `remove_rows`, which counts a Queued row the remove commands and Delete
    // Take take out (20). Raised to 2122 by #2110: `RenderJobView::partial`
    // and its fill, which pass the scan's partial OBS take to the row (the
    // reading is `native::obs::take_state::partial_take`'s).
    ("studio/src-tauri/src/render_manager.rs", 2122),
    // Raised from 1300 to 1325 by #1553: the queue scan's one line of the kept
    // protocol-47 original as a copy, and the flag that tells the page it is
    // one; the decision is `native`'s (`protocol47_files::kept`). The scan's
    // progress event lives in `scan_events.rs` (#1737).
    ("studio/src-tauri/src/scan_manager.rs", 1325),
    ("studio/src-tauri/src/audit_manager.rs", 850),
    // Raised from 820 by #1293: four saved panel sizes, fields of the
    // settings struct this file holds, so still its one job. Raised to 860
    // by #1819: the hints notice's saved flag, one more field of that struct.
    ("studio/src-tauri/src/settings_manager.rs", 860),
    // The hook DLL's biggest areas.
    ("goldsrc-hooks/src/studio_panel.rs", 3500),
    ("goldsrc-hooks/src/texture_hires.rs", 4050),
    ("goldsrc-hooks/src/deathmsg.rs", 1750),
    ("goldsrc-hooks/src/demo_list_folders.rs", 1600),
    // Lowered from 1500 by #1400, which moved the Review tab's idle state
    // and the ask to review_ask.rs; #1994 moved the `viewdemo` line and the
    // load wait to review_load.rs. Lowered to 1415 by #1601, which moved the
    // queue file's parsing to review_queue_file.rs.
    ("goldsrc-hooks/src/review.rs", 1415),
    // Raised from 1350 by #1566: a forward seek from inside a POV demo's
    // gap starts at the recording, and a seek typed while a dem_forcehltv
    // switch loads goes to the switch; both are how a seek lands, this
    // file's one job. Then to 1380 by #1569: a third DemoPlayer.dll build
    // (2017, 7561) in its table. Then to 1400 by #1720: the module docs name
    // all three builds and how each is verified (its test helpers live in
    // `demo_seek_tests.rs`). Lowered to 1100 by #2113, which moved the calls
    // into DemoPlayer.dll's interface (the x86 `player` module) to
    // `demo_seek/player.rs`.
    ("goldsrc-hooks/src/demo_seek.rs", 1100),
    // `native`.
    ("native/src/game_config/cfg_scan.rs", 1300),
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
