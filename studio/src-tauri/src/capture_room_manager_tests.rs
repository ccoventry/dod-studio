use super::lines::{drive_label, hold_reason, partial_on, room_look, slip_line, stuck_reason};
use super::watch::Stuck;
use super::watch_env::{space_need, stop_allowed, stop_hint, stop_with};
use super::*;
use crate::test_support::Scratch;
use native::hlcr::capture_room::{RoomDecision, RoomInputs, decide};
use std::path::Path;

fn block(start: i32, stop: i32) -> CaptureBlock {
    CaptureBlock {
        demo_name: "d".into(),
        block_index: 0,
        drive_index: 0,
        take_folder: PathBuf::from("x"),
        take_key: String::new(),
        source_streak_indices: vec![],
        start_tick: start,
        end_tick: stop,
        record_start_tick: start,
        record_stop_tick: stop,
        ramped_gaps: 0,
        plan: None,
        planned_bytes: None,
        route_link: None,
    }
}

#[test]
fn a_record_marker_finds_its_block_by_tick_past_a_skipped_demo() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let start = |b: &RoomBlock| b.start_tick;
    let stop = |b: &RoomBlock| b.stop_tick;
    assert_eq!(resolve_block(&blocks, 0, Some(100), start), 0);
    // Block 1's demo was skipped: block 2's marker comes next.
    assert_eq!(resolve_block(&blocks, 1, Some(500), start), 2);
    assert_eq!(resolve_block(&blocks, 1, Some(600), stop), 2);
    // An earlier block's tick is never matched again.
    assert_eq!(resolve_block(&blocks, 2, Some(100), start), 2);
    // No tick, or one nothing names: the next in order.
    assert_eq!(resolve_block(&blocks, 1, None, start), 1);
    assert_eq!(resolve_block(&blocks, 1, Some(7), start), 1);
    // Past the end stays past the end, for the callers' `get`.
    assert_eq!(resolve_block(&blocks, 3, Some(100), start), 3);
}

/// #2014: a drive that goes and comes back while a clip records is seen
/// only by the watch on the next clip's drive. The clip recording is noted
/// as written while its drive went when its own drive is gone too, not when
/// only the next clip's is (its folder link re-pointed, say), and nothing is
/// noted with no clip recording.
#[test]
fn a_gone_look_notes_the_clip_recording_only_when_its_own_drive_went() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400)]);
    let state = Mutex::new(State::default());
    note_recording_drive_gone(&state, &blocks, |_| false);
    assert!(state.lock().unwrap().drive_went.is_empty());

    state.lock().unwrap().recording = Some(0);
    note_recording_drive_gone(&state, &blocks, |_| true);
    assert!(state.lock().unwrap().drive_went.is_empty());
    note_recording_drive_gone(&state, &blocks, |_| false);
    assert_eq!(
        state
            .lock()
            .unwrap()
            .drive_went
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        vec![0]
    );
}

/// #2014: "Stop after this clip" waits for the take just recorded, but not
/// for one whose drive is gone: that one settles only once the drive is back.
#[test]
fn a_stop_waits_only_for_a_take_settling_on_a_drive_that_is_there() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400)]);
    let first_there = |b: &RoomBlock| b.start_tick == 100;
    assert!(settle::holds_a_stop(&[0], &blocks, first_there));
    assert!(!settle::holds_a_stop(&[1], &blocks, first_there));
    assert!(settle::holds_a_stop(&[1, 0], &blocks, first_there));
    assert!(!settle::holds_a_stop(&[], &blocks, |_| true));
}

#[test]
fn a_take_that_never_settles_is_not_handed_over() {
    let dir = crate::test_support::Scratch::new("rwc_settle_never");
    std::fs::write(dir.path().join("video.avi"), b"frames").unwrap();
    assert_eq!(
        settle::settle(dir.path(), || true, || {}, Duration::from_millis(1)),
        None
    );
}

/// A clip recorded just before Cancel: its take settles within the usual
/// seconds and is handed over, since nothing after the batch renders it.
/// `settle` is given no cancel flag to stop at.
#[test]
fn a_whole_take_settles_with_what_it_holds() {
    let dir = crate::test_support::Scratch::new("rwc_settle_whole");
    let stream = dir.path().join("take0000").join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("00000.bmp"), b"frame").unwrap();
    std::fs::write(dir.path().join("take0000").join("sound.wav"), b"sound").unwrap();
    assert_eq!(
        settle::settle(dir.path(), || true, || {}, SETTLE_LIMIT),
        Some(10)
    );
}

/// #2014: a capture drive mounted in a folder that went
/// has no free space to offer a clip, not the room of the drive holding its
/// mount folder, so the router never sends a clip there. A volume that
/// isn't there stands in for the unplugged disk.
#[cfg(windows)]
#[test]
fn a_clip_on_a_disk_mounted_in_a_folder_that_went_has_no_free_space() {
    let dir = crate::test_support::Scratch::new("rwc_free_gone_mount");
    let mount = dir.join("mnt");
    native::sys::junction::create_volume_mount(
        &mount,
        r"\\?\Volume{00000000-2014-2014-2014-000000000034}\",
    )
    .unwrap();
    assert_eq!(
        clip_free_bytes(&mount.join("cap").join("s").join("b0")),
        None
    );
    assert!(clip_free_bytes(&dir.join("cap").join("s").join("b0")).is_some());
    native::sys::junction::remove(&mount).unwrap();
}

/// A partial take (#1105) is kept, never rendered or deleted from here:
/// a hold that only its space could end gives up at once instead of
/// waiting for it, and says why.
#[test]
fn a_partial_take_is_never_counted_on_to_free_space() {
    const GB: u64 = 1024 * 1024 * 1024;
    let mut state = State {
        settling: vec![0, 1],
        recording: Some(1),
        ..State::default()
    };
    state.take_settled(0, Some(100), Some(4 * GB), false);
    state.take_settled(1, Some(100), Some(5 * GB), true);
    assert!(state.settling.is_empty());
    assert_eq!(state.recording, None);
    assert_eq!(state.recorded, vec![(0, 4 * GB)]);
    assert_eq!(state.partial, vec![(1, 5 * GB)]);

    // Held with only the partial take on the drive: the pending list
    // (built from `recorded`) has nothing that will free space.
    let inputs = RoomInputs {
        free_bytes: GB,
        headroom_bytes: GB,
        writing_bytes: 0,
        next_clip_bytes: 3 * GB,
        pending: &[],
        output_ratio: None,
    };
    assert!(matches!(decide(&inputs), RoomDecision::CannotFit { .. }));
    assert_eq!(
        lines::partial_note(5 * GB, 1),
        format!(
            " ({} of the drive is 1 partial take kept for you to check, which Studio never deletes)",
            format_gb(5 * GB)
        )
    );
    assert_eq!(lines::partial_note(0, 0), "");

    // A take that never settled is in neither list.
    state.settling = vec![2];
    state.take_settled(2, Some(100), None, false);
    assert_eq!((state.recorded.len(), state.partial.len()), (1, 1));
}

/// #1430: a clip on the Windows drive keeps "Keep free on the Windows
/// drive" free beside it (when that is more than the usual headroom); a
/// clip on another drive keeps the usual headroom.
#[cfg(windows)]
#[test]
fn a_clip_on_the_windows_drive_keeps_the_windows_drive_setting_free() {
    let headroom = native::sys::disk::MIN_DRIVE_HEADROOM_BYTES;
    let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"));
    let session = windows.join("no-such-session-1430").join("clip_b0");
    assert_eq!(
        block_headroom(&session),
        headroom.max(native::sys::windows_drive::keep_free_bytes())
    );
    let missing = (b'A'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .find(|d| !Path::new(d).exists());
    if let Some(drive) = missing {
        assert_eq!(block_headroom(&Path::new(&drive).join("clip_b0")), headroom);
        assert_eq!(windows_drive_note(&Path::new(&drive).join("clip_b0")), "");
    }
}

/// #1430: room by the usual headroom but not past the Windows drive's
/// setting, with no take there to free, can never fit: the batch stops
/// with the reason instead of holding for space that won't come.
#[test]
fn a_windows_drive_clip_short_only_of_the_setting_with_nothing_to_free_cannot_fit() {
    const GB: u64 = 1024 * 1024 * 1024;
    let usual = RoomInputs {
        free_bytes: 40 * GB,
        headroom_bytes: 15 * GB,
        writing_bytes: 0,
        next_clip_bytes: 10 * GB,
        pending: &[],
        output_ratio: None,
    };
    assert_eq!(decide(&usual), RoomDecision::Continue);
    let windows = RoomInputs {
        headroom_bytes: 50 * GB,
        ..usual
    };
    assert!(matches!(decide(&windows), RoomDecision::CannotFit { .. }));
}

#[cfg(windows)]
#[test]
fn a_stopped_batch_names_the_drive_letter() {
    assert_eq!(drive_label(Path::new(r"F:\DICE\session\clip_b0")), "F:");
    assert_eq!(drive_label(Path::new("relative")), "relative");
}

/// #1438: take cleanup takes a rendered take's rows out of the list
/// before its files go. In that window the take (handed over long ago,
/// no rows) is still counted as freeing its space, so a hold that is
/// about to have room doesn't stop; once nothing is deleting it, the
/// same take frees nothing.
#[test]
fn a_take_losing_its_rows_to_cleanup_still_frees_its_space() {
    const GB: u64 = 1024 * 1024 * 1024;
    let facts = |deleting| TakeFacts {
        raw_bytes: 10 * GB,
        renders: &[],
        volume: "F",
        exports_here: false,
        deletes: true,
        since_handover: Some(Duration::from_secs(600)),
        since_finished: None,
        deleting,
    };
    let decide_with = |take: PendingTake| {
        decide(&RoomInputs {
            free_bytes: 16 * GB,
            headroom_bytes: 15 * GB,
            writing_bytes: 0,
            next_clip_bytes: 5 * GB,
            pending: &[take],
            output_ratio: None,
        })
    };
    assert_eq!(
        decide_with(pending_take(&facts(true))),
        RoomDecision::Hold {
            short_bytes: 4 * GB,
            reclaimable_bytes: 10 * GB
        }
    );
    assert_eq!(
        decide_with(pending_take(&facts(false))),
        RoomDecision::CannotFit {
            short_bytes: 4 * GB
        }
    );
}

/// A take whose renders all finished counts while cleanup can still
/// delete it, and not once it has stayed past `FINISHED_GRACE`.
#[test]
fn a_rendered_take_cleanup_keeps_stops_counting() {
    let finished = [TakeRender {
        status: "Finished".into(),
        output_path: String::new(),
        output_size_bytes: Some(1),
    }];
    let facts = |since_finished| TakeFacts {
        raw_bytes: 10,
        renders: &finished,
        volume: "F",
        exports_here: false,
        deletes: true,
        since_handover: None,
        since_finished,
        deleting: false,
    };
    assert!(pending_take(&facts(Some(Duration::from_secs(1)))).render_coming);
    assert!(!pending_take(&facts(Some(native::hlcr::capture_room::FINISHED_GRACE))).render_coming);
}

/// #1497: each block is checked against the bytes the planner routed it by,
/// whatever its record span. A merged block and a block of a 30 fps demo
/// came out of a share of the batch total by span at 1.10x and 0.55x of
/// what the plan counted on, on the golden batch.
#[test]
fn each_block_keeps_the_figure_the_planner_routed_it_by() {
    let mut short_span_big_clip = block(0, 100);
    short_span_big_clip.planned_bytes = Some(5000);
    let mut long_span_small_clip = block(200, 1200);
    long_span_small_clip.planned_bytes = Some(2000);
    let blocks = room_blocks(&[short_span_big_clip, long_span_small_clip]);
    let planned: Vec<Option<u64>> = blocks.iter().map(|b| b.planned_bytes).collect();
    assert_eq!(planned, vec![Some(5000), Some(2000)]);
    // Nothing learned yet: a clip needs what the planner priced it at.
    let state = State::default();
    assert_eq!(clip_estimate(&state.sizes, &blocks[0]), 5000);
}

fn on(folder: &str, planned_bytes: Option<u64>) -> CaptureBlock {
    let mut b = block(0, 100);
    b.take_folder = PathBuf::from(folder);
    b.planned_bytes = planned_bytes;
    b
}

/// #1613: a block with no planned size is "not planned", never "needs
/// nothing": it borrows the largest planned figure on its own drive, so it
/// can't start unchecked, nor be held for a larger clip routed to a drive
/// this one never had room for.
#[cfg(windows)]
#[test]
fn an_unplanned_clip_is_checked_as_the_largest_planned_clip_on_its_drive() {
    let blocks = room_blocks(&[
        on(r"Q:\s\b0", Some(80)),
        on(r"R:\s\b1", Some(2)),
        on(r"R:\s\b2", Some(3)),
        on(r"R:\s\b3", None),
    ]);
    assert_eq!(blocks[3].figure, ClipFigure::Borrowed(3));
    // A planned block keeps its own figure.
    assert_eq!(blocks[1].figure, ClipFigure::Planned(2));
    assert_eq!(clip_estimate(&ClipSizeModel::default(), &blocks[3]), 3);
}

/// #1613: on a drive with no planned clip, the batch's largest is the only
/// figure the plan placed anywhere.
#[cfg(windows)]
#[test]
fn an_unplanned_clip_on_a_drive_with_no_plan_borrows_the_batch_largest() {
    let blocks = room_blocks(&[
        on(r"Q:\s\b0", Some(80)),
        on(r"R:\s\b1", Some(2)),
        on(r"S:\s\b2", None),
    ]);
    assert_eq!(blocks[2].figure, ClipFigure::Borrowed(80));
}

/// #1613: with no planned size anywhere there is nothing to borrow, so each
/// clip is checked for the headroom alone: the batch still holds before a
/// drive fills past what a capture keeps free.
#[test]
fn a_batch_with_no_planned_sizes_still_checks_the_headroom() {
    let blocks = room_blocks(&[block(0, 100), block(200, 300)]);
    assert_eq!(blocks[0].figure, ClipFigure::Unknown);
    assert_eq!(clip_estimate(&ClipSizeModel::default(), &blocks[0]), 0);
    const GB: u64 = 1024 * 1024 * 1024;
    let inputs = RoomInputs {
        free_bytes: 10 * GB,
        headroom_bytes: 15 * GB,
        writing_bytes: 0,
        next_clip_bytes: clip_estimate(&ClipSizeModel::default(), &blocks[1]),
        pending: &[],
        output_ratio: None,
    };
    assert!(matches!(decide(&inputs), RoomDecision::CannotFit { .. }));
}

/// #1613: the log says why a batch with unplanned clips is
/// checked less closely, in words that fit it.
#[test]
fn the_unplanned_line_fits_the_batch() {
    let none_planned = room_blocks(&[block(0, 100), block(200, 300)]);
    assert_eq!(
        unplanned_reason(&none_planned, true),
        Some(crate::messages::capture::room_unplanned_headroom_reason(2))
    );
    // A patched batch checks no room, so says nothing about it.
    assert_eq!(unplanned_reason(&none_planned, false), None);
    let mut planned = block(0, 100);
    planned.planned_bytes = Some(5);
    let some_planned = room_blocks(&[planned.clone(), block(200, 300), planned.clone()]);
    assert_eq!(
        unplanned_reason(&some_planned, true),
        Some(crate::messages::capture::room_unplanned_borrowed_reason(
            1, 3
        ))
    );
    assert_eq!(unplanned_reason(&room_blocks(&[planned]), true), None);
}

fn check(needed_bytes: u64, free_bytes: u64) -> Check {
    Check {
        decision: RoomDecision::Continue,
        resume_bytes: needed_bytes,
        needed_bytes,
        free_bytes,
        next_clip_bytes: 0,
        writing_bytes: 0,
        reclaimable_bytes: 0,
        finished_takes: 0,
        render_awaited: false,
        waiting_on: None,
        kept_uncounted: false,
    }
}

fn three_drives() -> Vec<RoomBlock> {
    room_blocks(&[
        on(r"Q:\s\b0", Some(1)),
        on(r"R:\s\b1", Some(1)),
        on(r"S:\s\b2", Some(1)),
    ])
}

/// #1613: a clip that slips past the hold logs what it started with, on the
/// drive of the boundary the hold looked at.
#[test]
fn a_slipped_clip_names_the_figures_and_drive_of_its_own_boundary() {
    const GB: u64 = 1024 * 1024 * 1024;
    let blocks = three_drives();
    let look = |needed, free| crate::messages::capture::RoomLook {
        needed: format_gb(needed),
        free: format_gb(free),
        drive: drive_label(&blocks[1].folder),
    };
    assert_eq!(
        slip_line(&blocks, 1, 1, Some(&check(20 * GB, 16 * GB))),
        crate::messages::capture::room_clip_slipped_short(2, look(20 * GB, 16 * GB))
    );
    // Not short: the hold waited for a clip to spare, or was lifting.
    assert_eq!(
        slip_line(&blocks, 1, 1, Some(&check(20 * GB, 22 * GB))),
        crate::messages::capture::room_clip_slipped_with_room(2, look(20 * GB, 22 * GB))
    );
    // The last clip slipping past says so too.
    assert_eq!(
        slip_line(&blocks, 2, 2, Some(&check(20 * GB, 16 * GB))),
        crate::messages::capture::room_clip_slipped_short(
            3,
            crate::messages::capture::RoomLook {
                drive: drive_label(&blocks[2].folder),
                ..look(20 * GB, 16 * GB)
            }
        )
    );
}

/// #1613: figures from another clip's boundary (past a demo the hook
/// skipped), or none at all, are left out rather than pinned on this clip.
#[test]
fn a_slipped_clip_without_its_own_look_names_no_figures() {
    let blocks = three_drives();
    let slipped = crate::messages::capture::room_clip_slipped(3);
    assert_eq!(slip_line(&blocks, 0, 2, Some(&check(2, 1))), slipped);
    assert_eq!(slip_line(&blocks, 2, 2, None), slipped);
    assert_eq!(
        slip_line(&blocks, 7, 7, Some(&check(2, 1))),
        crate::messages::capture::room_clip_slipped(8)
    );
}

/// #1613: the batch's last clip slipping past still gets its line, before
/// anything about where the hold lands (here nothing: no clip is left).
#[test]
fn a_move_past_the_last_clip_still_names_the_clip_that_started() {
    let blocks = three_drives();
    let short = check(2, 1);
    assert_eq!(
        moved_lines(&blocks, 2, &[2], 3, Some(&short)),
        vec![slip_line(&blocks, 2, 2, Some(&short))]
    );
    assert_eq!(
        moved_lines(&blocks, 0, &[0], 1, Some(&short)),
        vec![
            slip_line(&blocks, 0, 0, Some(&short)),
            crate::messages::capture::room_hold_moved_on(2),
            crate::messages::capture::room_renders_first(&drive_label(&blocks[1].folder)),
        ]
    );
}

/// #1613: two clips that start between two looks each get a line, and only
/// the one the look was for gets its figures.
#[test]
fn every_clip_that_slipped_gets_its_own_line() {
    let blocks = three_drives();
    let short = check(2, 1);
    let lines = moved_lines(&blocks, 0, &[0, 1], 2, Some(&short));
    assert_eq!(lines[0], slip_line(&blocks, 0, 0, Some(&short)));
    assert_eq!(lines[1], crate::messages::capture::room_clip_slipped(2));
    assert_eq!(lines[2], crate::messages::capture::room_hold_moved_on(3));
}

/// #2014: after a hold for block `from`'s gone drive, only that clip is
/// named with its drive, the one its files land on (#2056); a clip after it
/// that started too gets the plain line, and the hold lands on the next clip
/// until its drive is read. Past the last clip, nothing is said about where
/// it lands.
#[test]
fn a_move_from_a_gone_drive_names_only_that_clip_with_its_drive() {
    use crate::messages::capture::{
        room_clip_slipped, room_clip_slipped_drive_gone, room_hold_moved_on_unmeasured,
    };
    let mut blocks = three_drives();
    // Its capture folder on Q: is a junction to H:.
    blocks[0].drive_name = "H:".into();
    assert_eq!(
        drive_gone_moved_lines(&blocks, 0, &[0, 1], 2),
        vec![
            room_clip_slipped_drive_gone(1, "H:"),
            room_clip_slipped(2),
            room_hold_moved_on_unmeasured(3),
        ]
    );
    assert_eq!(
        drive_gone_moved_lines(&blocks, 2, &[2], 3),
        vec![room_clip_slipped_drive_gone(3, &blocks[2].drive_name)]
    );
}

/// #2014: a take that didn't settle is named as lost to a late move first,
/// else by whether its drive is still there; a gone one by the drive its
/// files land on, not the one its folder names (#2056).
#[test]
fn an_unsettled_take_is_named_by_why_it_did_not_settle() {
    use crate::messages::capture::{
        room_clip_did_not_settle, room_clip_drive_gone, room_clip_moved_late_lost,
    };
    // Its capture folder on Q: is a junction to H:.
    let mut block = three_drives().remove(0);
    block.drive_name = "H:".into();
    let folder = block.folder.display();
    assert_eq!(
        unsettled_line(2, &block, true, false),
        room_clip_moved_late_lost(2, &folder)
    );
    assert_eq!(
        unsettled_line(2, &block, false, true),
        room_clip_did_not_settle(2, &folder)
    );
    assert_eq!(
        unsettled_line(2, &block, false, false),
        room_clip_drive_gone(2, &folder, "H:")
    );
}

/// #2014: a hold let go hands its clip's drive watch on, to a worker still
/// running or else to the watcher's own thread; a release refused (a clip
/// started meanwhile) hands nothing on.
#[test]
fn a_released_hold_hands_its_clips_drive_watch_on() {
    let mut state = State::default();
    state.start_watch(2);
    assert!(!state.release_watch(1));
    assert_eq!(state.claim_drive_watch(), None);
    assert!(state.release_watch(2));
    assert_eq!(state.claim_drive_watch(), Some(2));
    assert!(state.checking, "the claiming thread is the worker now");
    assert_eq!(state.claim_drive_watch(), None, "once");
}

/// #1613: each clip that starts during a watch is kept for the watcher to
/// log once; a new hold starts with none.
#[test]
fn clips_starting_during_a_watch_are_handed_to_the_watcher_once() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = State::default();
    state.start_watch(1);
    state.next_start = 1;
    state.clip_started(&blocks, Some(300), true);
    state.clip_started(&blocks, Some(500), true);
    assert_eq!(state.take_slipped(), vec![1, 2]);
    assert_eq!(state.take_slipped(), Vec::<usize>::new());
    state.clip_started(&blocks, Some(500), true);
    state.start_watch(0);
    assert_eq!(state.take_slipped(), Vec::<usize>::new());
}

/// #1613: a finished watch clears the hold line only when no newer hold has
/// started since.
#[test]
fn a_hold_line_is_stale_only_with_no_watch_running() {
    let mut state = State::default();
    assert!(state.hold_line_is_stale());
    state.start_watch(2);
    assert!(!state.hold_line_is_stale());
    assert!(state.end_watch(2));
    assert!(state.hold_line_is_stale());
}

/// A check on S:, which a clip planned on R: waits for (#1489).
fn waiting_on_s(needed_bytes: u64, free_bytes: u64) -> Check {
    Check {
        waiting_on: Some(OtherDrive {
            folder: PathBuf::from(r"S:\s\b1"),
            volume: "s".into(),
        }),
        ..check(needed_bytes, free_bytes)
    }
}

/// #1489: a hold for another drive's room names that drive beside its
/// figures in every line and stop text, never the clip's own.
#[test]
fn a_hold_for_another_drive_names_that_drive_everywhere() {
    const GB: u64 = 1024 * 1024 * 1024;
    let blocks = three_drives();
    let own = &blocks[1].folder;
    let there = waiting_on_s(20 * GB, 16 * GB);
    let [_, first] = holding_lines(2, own, &there);
    assert_eq!(first, crate::messages::capture::room_renders_first("S:"));
    assert_eq!(room_look(&there, own).drive, "S:");
    let why = Stuck::Idle {
        short_bytes: 4 * GB,
    };
    assert_eq!(
        stuck_reason(2, own, &there, why),
        crate::messages::capture::room_idle_reason(2, "S:", format_gb(4 * GB))
    );
    assert_eq!(there.volume("r"), "s");
    // Its own drive's check names its own.
    let here = check(20 * GB, 16 * GB);
    let [_, first] = holding_lines(2, own, &here);
    assert_eq!(first, crate::messages::capture::room_renders_first("R:"));
    assert_eq!(room_look(&here, own).drive, "R:");
    assert_eq!(here.volume("r"), "r");
}

/// #1489: take clean-up is asked for room on the drive the hold waits for.
#[test]
fn take_clean_up_is_asked_on_the_drive_the_hold_waits_for() {
    let dir = crate::test_support::Scratch::new("room_space_need");
    let (own, other) = (dir.path().join("own"), dir.path().join("other"));
    std::fs::create_dir_all(&own).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let mut asked = check(2, 1);
    assert_eq!(
        space_need(&asked, &own.join("b1")).targets,
        vec![own.clone()]
    );
    asked.waiting_on = Some(OtherDrive {
        folder: other.join("b1"),
        volume: "o".into(),
    });
    assert_eq!(space_need(&asked, &own.join("b1")).targets, vec![other]);
}

/// The partial takes a stop text counts are those on the drive it names.
#[test]
fn partial_takes_are_counted_on_the_drive_named() {
    let blocks = three_drives();
    let partial = [(0, 5), (1, 7), (2, 11), (2, 13)];
    let on = |i: usize| partial_on(&blocks, &partial, &blocks[i].volume);
    assert_eq!(on(1), lines::partial_note(7, 1));
    assert_eq!(on(2), lines::partial_note(24, 2));
    assert_eq!(partial_on(&blocks, &partial, "none"), "");
}

#[test]
fn a_stuck_hold_gives_the_reason_for_how_it_is_stuck() {
    const GB: u64 = 1024 * 1024 * 1024;
    assert_eq!(
        stuck_reason(
            3,
            Path::new(r"F:\s\b2"),
            &check(2, 1),
            Stuck::CannotFit {
                short_bytes: 4 * GB
            }
        ),
        crate::messages::capture::room_cannot_fit_reason(3, "F:", format_gb(4 * GB))
    );
    assert_eq!(
        stuck_reason(
            3,
            Path::new(r"F:\s\b2"),
            &check(2, 1),
            Stuck::Idle {
                short_bytes: 4 * GB
            }
        ),
        crate::messages::capture::room_idle_reason(3, "F:", format_gb(4 * GB))
    );
}

/// #1684: a stop is short by something, so a few MB never print as
/// "needs 0.0 GB more".
#[test]
fn a_stuck_hold_never_says_it_needs_nothing() {
    for short_bytes in [0, 1, 30 * 1024 * 1024] {
        for why in [
            Stuck::CannotFit { short_bytes },
            Stuck::Idle { short_bytes },
        ] {
            let line = stuck_reason(7, Path::new(r"G:\s\b6"), &check(2, 1), why);
            assert!(!line.contains("0.0 GB"), "{line}");
            assert!(line.contains("0.1 GB"), "{line}");
        }
    }
}

/// #1684: the holding line words its decision instead of printing its name
/// ("CannotFit { short_bytes: .. }").
#[test]
fn the_holding_line_words_why_it_holds() {
    const GB: u64 = 1024 * 1024 * 1024;
    let reason = |decision| {
        hold_reason(&Check {
            decision,
            ..check(2, 1)
        })
    };
    let hold = reason(RoomDecision::Hold {
        short_bytes: GB,
        reclaimable_bytes: 3 * GB,
    });
    assert_eq!(
        hold,
        crate::messages::capture::room_hold_short_reclaimable("1.0 GB", "3.0 GB")
    );
    // No render has finished to price the takes by: no "should free 0.0 GB".
    let unpriced = reason(RoomDecision::Hold {
        short_bytes: GB,
        reclaimable_bytes: 0,
    });
    assert_eq!(
        unpriced,
        crate::messages::capture::room_hold_short_unpriced("1.0 GB")
    );
    let past = reason(RoomDecision::CannotFit {
        short_bytes: 2 * GB,
    });
    assert_eq!(
        past,
        crate::messages::capture::room_hold_short_past_takes("2.0 GB")
    );
    // "Only when space is needed": the takes it leaves out count next.
    let before_kept = hold_reason(&Check {
        decision: RoomDecision::CannotFit {
            short_bytes: 2 * GB,
        },
        kept_uncounted: true,
        ..check(2, 1)
    });
    assert_eq!(
        before_kept,
        crate::messages::capture::room_hold_short_before_kept("2.0 GB")
    );
    assert!(before_kept.contains("finished takes kept there"));
    for line in [
        hold,
        unpriced,
        past,
        before_kept,
        reason(RoomDecision::Continue),
    ] {
        let full =
            crate::messages::capture::room_holding_after_clip(2, "17.1 GB", "16.3 GB", &line);
        assert!(
            !full.contains("CannotFit") && !full.contains("Hold {"),
            "{full}"
        );
        assert!(!full.contains("Continue"), "{full}");
    }
}

/// #1489: the clip waits for a drive that has the free space (exports claimed
/// it, or the clip can't be sent yet): no figure is made up for what it is
/// short or what takes there will free.
#[test]
fn a_hold_for_a_drive_with_the_free_space_names_no_shortfall() {
    let there = Check {
        decision: RoomDecision::Hold {
            short_bytes: 0,
            reclaimable_bytes: 0,
        },
        waiting_on: Some(OtherDrive {
            folder: PathBuf::from("e/s/b1"),
            volume: "e".into(),
        }),
        ..check(1, 2)
    };
    assert_eq!(
        hold_reason(&there),
        crate::messages::capture::ROOM_HOLD_NOT_SENT_YET
    );
}

/// #1613: an unplanned take has no planned figure to learn a share against:
/// it is still a pending take a render frees, but teaches the model nothing.
#[test]
fn an_unplanned_take_teaches_the_size_model_nothing() {
    let mut state = State {
        settling: vec![0],
        ..State::default()
    };
    state.take_settled(0, None, Some(4000), false);
    assert_eq!(state.recorded, vec![(0, 4000)]);
    assert_eq!(state.sizes, ClipSizeModel::default());
}

/// #1497: the game passed the boundary before the hold reached it, so the
/// block the watcher waited for starts recording. The watch moves to the
/// block after it, where the hold now lands, instead of waiting on a clip
/// already recording while the next one starts unchecked.
#[test]
fn a_clip_starting_during_a_watch_moves_the_watch_to_the_next_boundary() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = State {
        watching: Some(1),
        next_start: 1,
        ..State::default()
    };
    assert_eq!(state.clip_started(&blocks, Some(300), true), None);
    assert_eq!(state.recording, Some(1));
    assert_eq!(state.watching, Some(2));
    // The watcher that waited for block 1 doesn't end: it goes on with 2.
    assert!(!state.end_watch(1));
    assert_eq!(state.watching, Some(2));
    assert!(state.end_watch(2));
    assert_eq!(state.watching, None);
    // With no watcher the caller checks the boundary after the clip itself.
    assert_eq!(state.clip_started(&blocks, Some(500), true), Some(2));
    // A batch the hook doesn't run can't hold: nothing to check.
    let mut patched = State::default();
    assert_eq!(patched.clip_started(&blocks, Some(100), false), None);
}

/// A clip from before the watched block (a marker naming an earlier tick
/// resolves to the cursor) never moves the watch back.
#[test]
fn a_watch_never_moves_back() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = State {
        watching: Some(2),
        next_start: 1,
        ..State::default()
    };
    assert_eq!(state.clip_started(&blocks, Some(300), true), None);
    assert_eq!(state.watching, Some(2));
}

/// A batch whose first clip started, its room check running.
fn checking(blocks: &[RoomBlock]) -> State {
    let mut state = State::default();
    assert_eq!(state.clip_started(blocks, Some(100), true), Some(0));
    assert_eq!(
        state.next_check(&AtomicBool::new(false)),
        Some(NextCheck::Check(1)),
        "the worker checks the boundary after the clip"
    );
    state
}

/// #1614: nothing moved while the check measured: the hold starts where it
/// was measured.
#[test]
fn a_hold_begins_where_it_was_measured() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = checking(&blocks);
    assert_eq!(
        state.begin_hold(1, 3, &AtomicBool::new(false)),
        HoldStart::Begun {
            at: 1,
            slipped: vec![]
        }
    );
    assert_eq!(state.watching, Some(1));
}

/// #1614 (B1 of #1637's review): block 1 started while the check for its
/// boundary measured. The hold goes to the boundary after it, not nowhere.
#[test]
fn a_hold_overtaken_by_a_clip_begins_at_the_boundary_after_it() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = checking(&blocks);
    assert_eq!(state.clip_started(&blocks, Some(300), true), None);
    assert_eq!(
        state.begin_hold(1, 3, &AtomicBool::new(false)),
        HoldStart::Begun {
            at: 2,
            slipped: vec![1]
        }
    );
    assert_eq!(state.watching, Some(2));
    assert!(state.slipped.is_empty());
}

#[test]
fn no_second_hold_begins_while_one_is_on() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = checking(&blocks);
    state.start_watch(1);
    assert_eq!(
        state.begin_hold(1, 3, &AtomicBool::new(false)),
        HoldStart::Over
    );
}

/// The batch ended while the check measured: no hold after `finish`.
#[test]
fn no_hold_begins_after_the_batch_ended() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = checking(&blocks);
    state.finished = true;
    assert_eq!(
        state.begin_hold(1, 3, &AtomicBool::new(false)),
        HoldStart::Over
    );
    assert_eq!(state.watching, None);
}

/// B4 of #1637's review: the batch was cancelled (before `finish` runs)
/// while the check measured: no hold.
#[test]
fn no_hold_begins_once_the_batch_is_cancelled() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = checking(&blocks);
    assert_eq!(
        state.begin_hold(1, 3, &AtomicBool::new(true)),
        HoldStart::Over
    );
    assert_eq!(state.watching, None);
}

/// One room-check worker at a time (B3 of #1637's review): a clip starting
/// while it runs starts none, and once it ends the next start does.
#[test]
fn one_room_check_runs_at_a_time() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = checking(&blocks);
    assert_eq!(state.clip_started(&blocks, Some(300), true), None);
    let cancel = AtomicBool::new(false);
    assert_eq!(
        state.next_check(&cancel),
        Some(NextCheck::Check(2)),
        "the newest boundary"
    );
    assert_eq!(state.next_check(&cancel), None, "nothing new started");
    assert!(!state.checking);
    assert_eq!(state.clip_started(&blocks, Some(500), true), Some(2));
}

/// The worker stops once the batch is cancelled, even with a clip waiting.
#[test]
fn the_room_check_stops_once_the_batch_is_cancelled() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = checking(&blocks);
    assert_eq!(state.clip_started(&blocks, Some(300), true), None);
    assert_eq!(state.next_check(&AtomicBool::new(true)), None);
    assert!(!state.checking);
}

/// A watcher waking after its batch ended leaves the Render tab's room
/// volume alone: a newer batch may own it.
#[test]
fn an_ended_batch_no_longer_owns_the_room_volume() {
    let mut state = State::default();
    assert!(state.room_volume_is_ours());
    state.finished = true;
    assert!(!state.room_volume_is_ours());
}

/// Each block's drive key is read once, when the batch starts and before
/// HLAE creates the block's folder. It is the key a live read gives once the
/// folder exists, so the Render tab's room volume and the export drives,
/// read live, agree with it (#1637's review asked).
#[test]
fn a_block_keeps_the_drive_key_its_folder_has_once_written() {
    let root = crate::test_support::Scratch::new("rwc_drive_key");
    let folder = root.path().join("session").join("clip_b0");
    let blocks = room_blocks(&[CaptureBlock {
        take_folder: folder.clone(),
        ..block(100, 200)
    }]);
    std::fs::create_dir_all(&folder).unwrap();
    let live = volume_of(&folder);
    assert!(!live.is_empty());
    assert_eq!(blocks[0].volume, live);
}

/// #1685: the reason is in the slot by the time the cancel flag is up, so the
/// engine that sees the flag never reads it as the user's Cancel.
#[test]
fn a_stop_for_room_leaves_its_reason_where_the_engine_reads_it() {
    let cause = native::capture_engine::StopCause::default();
    let cancel = AtomicBool::new(false);
    stop_with(
        &cause,
        &cancel,
        native::capture_engine::StopReason::Room {
            clip: 13,
            why: "clip 13 needs 1.0 GB more on G:".into(),
        },
    );
    assert!(cancel.load(Ordering::Relaxed));
    assert_eq!(
        cause.get(),
        Some(native::capture_engine::StopReason::Room {
            clip: 13,
            why: "clip 13 needs 1.0 GB more on G:".into()
        })
    );
}

/// A Cancel that came first stays a Cancel: no room reason is set after it.
#[test]
fn a_stop_for_room_after_the_users_cancel_sets_no_reason() {
    let cause = native::capture_engine::StopCause::default();
    let cancel = AtomicBool::new(true);
    stop_with(
        &cause,
        &cancel,
        native::capture_engine::StopReason::DriveGone {
            clip: 13,
            why: "gone".into(),
        },
    );
    assert_eq!(cause.get(), None);
}

/// A watcher that outlives its batch, or meets a Cancel, may not stop.
#[test]
fn the_room_watch_stops_only_a_running_batch_nobody_cancelled() {
    assert!(stop_allowed(false, &AtomicBool::new(false)));
    assert!(!stop_allowed(true, &AtomicBool::new(false)));
    assert!(!stop_allowed(false, &AtomicBool::new(true)));
}

/// A batch stopped for room: a clip with a link of its own already looked at
/// every capture drive (#1489), so the stop text doesn't say a new plan
/// will find one; a clip on its drive's link still does.
#[test]
fn the_stop_text_says_a_new_plan_helps_only_for_a_clip_without_a_link() {
    let mut block = room_blocks(&[block(0, 100)]).remove(0);
    block.link = None;
    assert_eq!(
        stop_hint(&block),
        crate::messages::capture::ROOM_REPLAN_HINT
    );
    block.link = Some(PathBuf::from("game/_take_x"));
    assert_eq!(
        stop_hint(&block),
        crate::messages::capture::ROOM_NO_DRIVE_HINT
    );
}

/// Review of #2109: a salvage the batch reported (`clip_salvaged`) and a
/// late start (`clip_started_late`) are found by the take's folder when it
/// settles, each on its own folder only.
#[test]
fn a_salvage_the_room_heard_of_is_found_by_its_folder() {
    let mut state = State::default();
    let (salvaged, late, other) = (
        PathBuf::from("s/b0"),
        PathBuf::from("s/b1"),
        PathBuf::from("s/b2"),
    );
    assert_eq!(state.heard(&salvaged), (false, false));
    state.note_salvaged(&salvaged);
    state.note_started_late(&late);
    assert_eq!(state.heard(&salvaged), (false, true));
    assert_eq!(state.heard(&late), (true, false));
    assert_eq!(state.heard(&other), (false, false));
}
