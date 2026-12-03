use super::*;
use native::hlcr::capture_room::{RoomInputs, decide};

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

#[test]
fn a_take_that_never_settles_is_not_handed_over() {
    let cancel = AtomicBool::new(true);
    let dir = std::env::temp_dir().join("dod_test_rwc_settle_cancelled");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("video.avi"), b"frames").unwrap();
    assert_eq!(settle(&dir, &cancel), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A partial take (#1105) is kept, never rendered or deleted from here:
/// a hold that only its space could end gives up at once instead of
/// waiting for it, and says why.
#[test]
fn a_partial_take_is_never_counted_on_to_free_space() {
    const GB: u64 = 1024 * 1024 * 1024;
    let mut state = State {
        settling: 2,
        recording: Some(1),
        ..State::default()
    };
    state.take_settled(0, Some(100), Some(4 * GB), false);
    state.take_settled(1, Some(100), Some(5 * GB), true);
    assert_eq!(state.settling, 0);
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
        partial_note(5 * GB, 1),
        format!(
            " ({} of the drive is 1 partial take kept for you to check, which Studio never deletes)",
            format_gb(5 * GB)
        )
    );
    assert_eq!(partial_note(0, 0), "");

    // A take that never settled is in neither list.
    state.settling = 1;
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

/// #1613: the log and the toast say why a batch with unplanned clips is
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
        resume: false,
        needed_bytes,
        free_bytes,
        next_clip_bytes: 0,
        writing_bytes: 0,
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
        slip_line(&blocks, 1, 2, Some(&check(20 * GB, 16 * GB))),
        crate::messages::capture::room_clip_slipped_short(2, look(20 * GB, 16 * GB))
    );
    // Not short: the hold waited for a clip to spare, or was lifting.
    assert_eq!(
        slip_line(&blocks, 1, 2, Some(&check(20 * GB, 22 * GB))),
        crate::messages::capture::room_clip_slipped_with_room(2, look(20 * GB, 22 * GB))
    );
    // The last clip slipping past says so too.
    assert_eq!(
        slip_line(&blocks, 2, 3, Some(&check(20 * GB, 16 * GB))),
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
    assert_eq!(slip_line(&blocks, 0, 3, Some(&check(2, 1))), slipped);
    assert_eq!(slip_line(&blocks, 2, 3, None), slipped);
    assert_eq!(
        slip_line(&blocks, 7, 8, Some(&check(2, 1))),
        crate::messages::capture::room_clip_slipped(8)
    );
}

#[test]
fn a_stuck_hold_gives_the_reason_for_how_it_is_stuck() {
    const GB: u64 = 1024 * 1024 * 1024;
    assert_eq!(
        stuck_reason(
            3,
            "F:",
            Stuck::CannotFit {
                short_bytes: 4 * GB
            }
        ),
        crate::messages::capture::room_cannot_fit_reason(3, "F:", format_gb(4 * GB))
    );
    assert_eq!(
        stuck_reason(
            3,
            "F:",
            Stuck::Idle {
                short_bytes: 4 * GB
            }
        ),
        crate::messages::capture::room_idle_reason(3, "F:", format_gb(4 * GB))
    );
}

/// #1613: an unplanned take has no planned figure to learn a share against:
/// it is still a pending take a render frees, but teaches the model nothing.
#[test]
fn an_unplanned_take_teaches_the_size_model_nothing() {
    let mut state = State {
        settling: 1,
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

/// #1614: the room check after a clip starts runs off the event loop, so
/// the batch can move on before it asks for a hold. The hold starts only
/// when nothing changed: no clip started since (that clip brings its own
/// check), the batch hasn't ended, and no other hold is on.
#[test]
fn a_hold_starts_only_when_the_batch_has_not_moved_on() {
    let blocks = room_blocks(&[block(100, 200), block(300, 400), block(500, 600)]);
    let mut state = State::default();
    assert_eq!(state.clip_started(&blocks, Some(100), true), Some(0));
    assert_eq!(state.begin_hold(1), HoldStart::Begun);
    assert_eq!(state.watching, Some(1));

    // Block 1 started while the check for its boundary walked the drive:
    // the clip after it gets its own check, and this one starts nothing.
    let mut state = State::default();
    assert_eq!(state.clip_started(&blocks, Some(100), true), Some(0));
    assert_eq!(state.clip_started(&blocks, Some(300), true), Some(1));
    assert_eq!(state.begin_hold(1), HoldStart::Overtaken { next_start: 2 });
    assert_eq!(state.watching, None);
    assert_eq!(state.begin_hold(2), HoldStart::Begun);

    // Another hold is already on.
    assert_eq!(state.begin_hold(2), HoldStart::Over);

    // The batch ended while the check ran: no hold after `finish`.
    let mut state = State::default();
    assert_eq!(state.clip_started(&blocks, Some(100), true), Some(0));
    state.finished = true;
    assert_eq!(state.begin_hold(1), HoldStart::Over);
    assert_eq!(state.watching, None);
}
