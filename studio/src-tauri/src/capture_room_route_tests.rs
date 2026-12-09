use super::super::ClipFigure;
use super::*;
use crate::render_manager::TakeRender;
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy};

const GB: u64 = 1024 * 1024 * 1024;

fn block(folder: &str, volume: &str) -> RoomBlock {
    RoomBlock {
        folder: PathBuf::from(folder),
        volume: volume.into(),
        planned_bytes: Some(5 * GB),
        figure: ClipFigure::Planned(5 * GB),
        start_tick: 0,
        stop_tick: 0,
        take_key: String::new(),
        source_streak_indices: vec![],
        link: Some(PathBuf::from("game/_take_x")),
    }
}

fn drive(root: &str, volume: &str, drive_index: usize) -> CaptureDrive {
    CaptureDrive {
        root: PathBuf::from(root),
        volume: volume.into(),
        drive_index,
    }
}

/// Free space by folder; every drive keeps 5 GB.
struct Drives(Vec<(&'static str, Option<u64>)>);

impl RoomDrive for Drives {
    fn free_bytes(&self, folder: &Path) -> Option<u64> {
        self.0
            .iter()
            .find(|(root, _)| folder == Path::new(root))
            .and_then(|&(_, free)| free)
    }
    fn headroom_bytes(&self, _: &Path) -> u64 {
        5 * GB
    }
    fn policy(&self) -> CleanupPolicy {
        CleanupPolicy {
            after_finish: AfterFinish::Delete,
            only_when_space_needed: false,
        }
    }
    fn exports_on(&self, _: &str) -> bool {
        false
    }
    fn take_bytes(&self, _: &Path) -> u64 {
        0
    }
    fn renders_under(&self, _: &Path) -> Vec<TakeRender> {
        vec![]
    }
    fn deleting_under(&self, _: &Path) -> bool {
        false
    }
}

#[test]
fn each_drive_needs_the_clip_its_headroom_and_what_the_recording_clip_writes_there() {
    let drives = [
        drive("h/s", "h", 0),
        drive("e/s", "e", 1),
        drive("g/s", "g", 2),
    ];
    let read = Drives(vec![
        ("h/s", Some(100 * GB)),
        ("e/s", Some(400 * GB)),
        ("g/s", None),
    ]);
    // The clip recording now still writes 30 GB to E:.
    let rooms = rooms(
        &drives,
        50 * GB,
        |v| if v == "e" { 30 * GB } else { 0 },
        &read,
    );
    assert_eq!(
        rooms,
        vec![
            Some(DriveRoom {
                free_bytes: 100 * GB,
                needed_bytes: 55 * GB
            }),
            Some(DriveRoom {
                free_bytes: 400 * GB,
                needed_bytes: 85 * GB
            }),
            None,
        ]
    );
}

/// #1489's shape: H: full of takes waiting to render, E: nearly empty. The
/// clip moves to E:, not one that is merely short of H:.
#[test]
fn a_clip_short_on_its_drive_picks_the_drive_with_the_most_room() {
    let drives = [
        drive("h/s", "h", 0),
        drive("d/s", "d", 1),
        drive("e/s", "e", 2),
    ];
    let read = Drives(vec![
        ("h/s", Some(40 * GB)),
        ("d/s", Some(120 * GB)),
        ("e/s", Some(1000 * GB)),
    ]);
    let rooms = rooms(&drives, 100 * GB, |_| 0, &read);
    assert_eq!(pick_drive(0, &rooms), Some(2));
}

#[test]
fn capture_folders_on_one_volume_are_one_drive_at_the_session_folder() {
    let dirs = [
        PathBuf::from(r"G:\caps one"),
        PathBuf::from(r"E:\caps"),
        PathBuf::from(r"G:\caps two"),
    ];
    let drives = capture_drives(&dirs, "session_7");
    let roots: Vec<(PathBuf, usize)> = drives
        .iter()
        .map(|d| (d.root.clone(), d.drive_index))
        .collect();
    assert_eq!(
        roots,
        vec![
            (PathBuf::from(r"G:\caps one\session_7"), 0),
            (PathBuf::from(r"E:\caps\session_7"), 1),
        ]
    );
    // No session: the folders themselves.
    assert_eq!(
        capture_drives(&dirs[1..2], "")[0].root,
        PathBuf::from(r"E:\caps")
    );
}

fn state_at(next_start: usize, next_stop: usize) -> State {
    State {
        next_start,
        next_stop,
        ..State::default()
    }
}

#[test]
fn a_clip_may_move_while_the_clip_before_it_records() {
    let cancel = AtomicBool::new(false);
    // Block 3 started (next_start 4), block 2 stopped (next_stop 3).
    assert!(state_at(4, 3).may_move(4, &cancel), "block 3 still records");
    assert!(
        !state_at(4, 4).may_move(4, &cancel),
        "block 3 stopped: 4 may be starting"
    );
    assert!(!state_at(5, 4).may_move(4, &cancel), "block 4 started");
}

#[test]
fn a_clip_may_move_while_the_game_holds_before_it() {
    let cancel = AtomicBool::new(false);
    let mut state = state_at(4, 4);
    state.watching = Some(4);
    assert!(
        !state.may_move(4, &cancel),
        "asked to hold, not holding yet"
    );
    state.held = true;
    assert!(state.may_move(4, &cancel));
    // Held, but before another boundary than this one's.
    state.watching = Some(5);
    assert!(!state.may_move(4, &cancel));
}

#[test]
fn no_clip_moves_once_the_batch_ends_is_cancelled_or_its_end_is_handled() {
    let cancel = AtomicBool::new(false);
    let mut state = state_at(4, 3);
    state.routes_closed = true;
    assert!(!state.may_move(4, &cancel));
    let mut state = state_at(4, 3);
    state.finished = true;
    assert!(!state.may_move(4, &cancel));
    assert!(!state_at(4, 3).may_move(4, &AtomicBool::new(true)));
}

fn manifest(session_id: &str) -> CaptureManifest {
    let block = |name: &str| native::patch::types::CaptureBlock {
        demo_name: "dodstudio_chain_01".into(),
        block_index: 0,
        drive_index: 0,
        take_folder: PathBuf::from(format!(r"H:\caps\{session_id}\{name}")),
        take_key: format!("{session_id}/{name}"),
        source_streak_indices: vec![],
        start_tick: 0,
        end_tick: 0,
        record_start_tick: 0,
        record_stop_tick: 0,
        ramped_gaps: 0,
        plan: None,
        planned_bytes: None,
        route_link: None,
    };
    CaptureManifest {
        session_id: session_id.into(),
        blocks: vec![
            block("dodstudio_chain_01_b0"),
            block("dodstudio_chain_01_b1"),
        ],
        capture_fps: 60,
        capture_mode: String::new(),
        agr_fps: 0,
        streak_uids: vec![],
        streak_sources: vec![],
        project_path: None,
        settings: None,
    }
}

#[test]
fn a_moved_clip_is_looked_for_in_its_new_folder() {
    let slot = Mutex::new(Some(manifest("s1")));
    let folder = PathBuf::from(r"E:\caps\s1\dodstudio_chain_01_b1");
    let written = follow_move(&slot, "s1", 1, &folder, 2).expect("the batch's manifest");
    assert_eq!(written.blocks[1].take_folder, folder);
    assert_eq!(written.blocks[1].drive_index, 2);
    // The take key names the session and block, not the drive.
    assert_eq!(written.blocks[1].take_key, "s1/dodstudio_chain_01_b1");
    let kept = lock_or_recover(&slot);
    assert_eq!(kept.as_ref().unwrap().blocks[1].take_folder, folder);
    assert_eq!(
        kept.as_ref().unwrap().blocks[0].take_folder,
        PathBuf::from(r"H:\caps\s1\dodstudio_chain_01_b0")
    );
}

#[test]
fn another_batchs_manifest_is_left_alone() {
    let slot = Mutex::new(Some(manifest("newer")));
    let folder = PathBuf::from(r"E:\caps\s1\dodstudio_chain_01_b1");
    assert!(follow_move(&slot, "s1", 1, &folder, 2).is_none());
    assert_ne!(
        lock_or_recover(&slot).as_ref().unwrap().blocks[1].take_folder,
        folder
    );
    assert!(follow_move(&Mutex::new(None), "s1", 1, &folder, 2).is_none());
}

#[test]
fn a_moved_block_keeps_its_folder_name_on_the_new_drive() {
    let blocks = vec![block(r"H:\caps\s\b0", "h"), block(r"H:\caps\s\b1", "h")];
    let moved = moved_blocks(&blocks, 1, &drive(r"E:\caps\s", "e", 1)).unwrap();
    assert_eq!(moved[1].folder, PathBuf::from(r"E:\caps\s\b1"));
    assert_eq!(moved[1].volume, "e");
    assert_eq!(moved[0].folder, blocks[0].folder, "only that block moves");
    assert!(moved_blocks(&blocks, 2, &drive("e", "e", 1)).is_none());
}

fn look_check(decision: RoomDecision, free_bytes: u64) -> Check {
    Check {
        decision,
        resume_bytes: 20 * GB,
        needed_bytes: 20 * GB,
        free_bytes,
        next_clip_bytes: GB,
        writing_bytes: 0,
        finished_takes: 0,
    }
}

#[test]
fn the_check_moves_a_clip_only_when_it_can_never_fit_its_drive() {
    assert!(moves_at_check(&RoomDecision::CannotFit { short_bytes: GB }));
    // Renders may free the room before the clip before ends: it stays.
    assert!(!moves_at_check(&RoomDecision::Hold {
        short_bytes: GB,
        reclaimable_bytes: 10 * GB,
    }));
    assert!(!moves_at_check(&RoomDecision::Continue));
}

#[test]
fn the_watcher_moves_a_clip_only_once_the_game_holds_for_it() {
    let short = look_check(
        RoomDecision::Hold {
            short_bytes: GB,
            reclaimable_bytes: 10 * GB,
        },
        19 * GB,
    );
    assert!(moves_while_watching(true, &short));
    // The clip before still records: renders may free the room yet.
    assert!(!moves_while_watching(false, &short));
    // Room enough to go on: the hold releases where it is.
    let roomy = look_check(RoomDecision::Continue, 30 * GB);
    assert!(!moves_while_watching(true, &roomy));
}
