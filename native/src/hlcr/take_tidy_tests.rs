use super::*;
use crate::test_support::Scratch;

static NOT_CANCELLED: AtomicBool = AtomicBool::new(false);

/// A capture folder and the kept-record store, each a scratch folder of the
/// test's own.
struct Setup {
    capture: Scratch,
    _store: Scratch,
}

impl Setup {
    fn new(tag: &str) -> Self {
        let store = Scratch::new(format_args!("take_tidy_store_{tag}"));
        take_record::use_store_for_test(store.path());
        Self {
            capture: Scratch::new(format_args!("take_tidy_capture_{tag}")),
            _store: store,
        }
    }

    fn root(&self) -> PathBuf {
        self.capture.path().to_path_buf()
    }

    /// `<capture>/<session>/<block>/` holding only a readable
    /// `dodstudio_take.json` with `fps` as its capture rate.
    fn json_only(&self, session: &str, block: &str, fps: i32) -> PathBuf {
        let folder = self.capture.join(session).join(block);
        std::fs::create_dir_all(&folder).unwrap();
        write_meta(&folder, fps);
        folder
    }
}

fn write_meta(folder: &Path, fps: i32) {
    std::fs::write(
        folder.join(TAKE_FILE),
        serde_json::to_vec(&SessionMeta::new("s", fps)).unwrap(),
    )
    .unwrap();
}

fn find(root: &Path) -> TidyPlan {
    find_json_only_folders(root, &[], &NOT_CANCELLED, |_| {}).unwrap()
}

fn tidy(folders: &[PathBuf], root: &Path) -> TidyRun {
    tidy_folders(folders, root, &[], |_| false, |_| {})
}

#[test]
fn an_empty_folder_finds_nothing() {
    let setup = Setup::new("empty");
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty());
    assert!(plan.left_alone.is_empty());
    assert_eq!(plan.folders_checked, 1);
}

#[test]
fn one_json_only_folder_goes_with_its_record_kept_and_its_session() {
    let setup = Setup::new("one");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let plan = find(&setup.root());
    assert_eq!(plan.folders, vec![block.clone()]);

    let run = tidy(&plan.folders, &setup.root());
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert_eq!(run.tidied.folders_removed, 1);
    assert_eq!(run.tidied.records_kept, 1);
    assert_eq!(run.tidied.sessions_removed, 1);
    assert!(!block.exists());
    assert!(
        !block.parent().unwrap().exists(),
        "the emptied session went"
    );
    assert!(setup.root().exists(), "never the picked folder");
    assert_eq!(take_record::read(&block).unwrap().capture_fps, 120);
    // Readers asking about the take inside it find the record.
    assert_eq!(take_meta::recorded_fps(&block.join("take0000")), Some(120));
}

#[test]
fn many_folders_in_several_sessions_all_go() {
    let setup = Setup::new("many");
    let mut made = Vec::new();
    for session in ["session_1", "session_2"] {
        for b in 0..5 {
            made.push(setup.json_only(session, &format!("dodstudio_chain_01_b{b}"), 60 + b));
        }
    }
    made.sort();
    let plan = find(&setup.root());
    assert_eq!(plan.folders, made);
    let run = tidy(&plan.folders, &setup.root());
    assert_eq!(run.tidied.folders_removed, 10);
    assert_eq!(run.tidied.records_kept, 10);
    assert_eq!(run.tidied.sessions_removed, 2);
    assert!(made.iter().all(|f| !f.exists()));
    assert_eq!(take_record::read(&made[3]).unwrap().capture_fps, 63);
}

#[test]
fn a_folder_holding_the_json_and_anything_else_is_left_alone() {
    let setup = Setup::new("other");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    std::fs::write(block.join("notes.txt"), b"mine").unwrap();
    let frames = setup.json_only("session_1", "dodstudio_chain_01_b1", 120);
    std::fs::create_dir_all(frames.join("take0000")).unwrap();
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert!(plan.left_alone.is_empty());

    // Even when handed one anyway (the disk changed since the confirm).
    let run = tidy(&[block.clone(), frames.clone()], &setup.root());
    assert_eq!(run.tidied.folders_removed, 0);
    assert!(matches!(run.failed[0], TidyError::NoLongerJsonOnly(_)));
    assert!(block.join(TAKE_FILE).exists() && block.join("notes.txt").exists());
    assert!(frames.join(TAKE_FILE).exists() && frames.join("take0000").exists());
    assert_eq!(take_record::read(&block), None, "no record written");
}

#[test]
fn the_obs_state_file_beside_the_json_keeps_the_folder() {
    let setup = Setup::new("obs_state");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    std::fs::write(block.join(crate::obs::take_state::FILE), b"{}").unwrap();
    assert!(find(&setup.root()).folders.is_empty());
}

#[test]
fn a_partial_a_crash_left_goes_with_the_json() {
    let setup = Setup::new("partial");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    std::fs::write(block.join(TAKE_FILE_PARTIAL), b"{\"form").unwrap();
    let plan = find(&setup.root());
    assert_eq!(plan.folders, vec![block.clone()]);
    let run = tidy(&plan.folders, &setup.root());
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert!(!block.exists());
    assert_eq!(take_record::read(&block).unwrap().capture_fps, 120);
}

/// A power cut on a drive without a journal can leave only the partial: a
/// whole one is the take's file, half of one is listed as left alone.
#[test]
fn a_folder_with_only_a_whole_partial_is_not_passed_over_in_silence() {
    let setup = Setup::new("partial_only");
    let only_partial = |block: &str| {
        let folder = setup.json_only("session_1", block, 120);
        std::fs::rename(folder.join(TAKE_FILE), folder.join(TAKE_FILE_PARTIAL)).unwrap();
        folder
    };
    let whole = only_partial("dodstudio_chain_01_b0");
    let half = only_partial("dodstudio_chain_02_b0");
    std::fs::write(half.join(TAKE_FILE_PARTIAL), b"{\"form").unwrap();
    let plan = find(&setup.root());
    assert_eq!(plan.folders, vec![whole.clone()]);
    assert!(
        matches!(plan.left_alone.as_slice(), [TidyError::Unreadable(folder)] if *folder == half),
        "{:?}",
        plan.left_alone
    );
    let run = tidy(&plan.folders, &setup.root());
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert!(!whole.exists());
    assert_eq!(take_record::read(&whole).unwrap().capture_fps, 120);
}

#[test]
fn a_broken_json_is_left_alone_and_listed() {
    let setup = Setup::new("broken");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    std::fs::write(block.join(TAKE_FILE), b"{not json").unwrap();
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty());
    assert!(matches!(&plan.left_alone[..], [TidyError::Unreadable(f)] if *f == block));
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(matches!(run.failed[0], TidyError::Unreadable(_)));
    assert!(block.join(TAKE_FILE).exists());
}

#[test]
fn a_json_from_a_newer_format_is_left_alone() {
    let setup = Setup::new("newer");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    let mut meta = SessionMeta::new("s", 120);
    meta.format = take_meta::FORMAT + 1;
    std::fs::write(block.join(TAKE_FILE), serde_json::to_vec(&meta).unwrap()).unwrap();
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty());
    assert!(matches!(plan.left_alone[..], [TidyError::Unreadable(_)]));
}

#[test]
fn a_read_only_json_is_left_alone_and_listed() {
    let setup = Setup::new("read_only");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let file = block.join(TAKE_FILE);
    let mut perms = std::fs::metadata(&file).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&file, perms.clone()).unwrap();

    let plan = find(&setup.root());
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    let still_there = file.exists();
    #[allow(
        clippy::permissions_set_readonly_false,
        reason = "undoes the test's own read-only flag so the scratch folder can go"
    )]
    perms.set_readonly(false);
    std::fs::set_permissions(&file, perms).unwrap();

    assert!(plan.folders.is_empty());
    assert!(matches!(&plan.left_alone[..], [TidyError::ReadOnly(f)] if *f == block));
    assert!(matches!(run.failed[0], TidyError::ReadOnly(_)));
    assert!(still_there);
    assert_eq!(take_record::read(&block), None);
}

/// A program holding the file open without delete sharing: the record is
/// kept, the file and folder stay, and a later run finishes the job.
#[cfg(windows)]
#[test]
fn a_json_open_in_another_program_stays_and_a_later_run_finishes() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    let setup = Setup::new("open");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(block.join(TAKE_FILE))
        .unwrap();
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(matches!(run.failed[0], TidyError::RemoveFile { .. }));
    assert_eq!(run.tidied.folders_removed, 0);
    assert_eq!(run.tidied.records_kept, 1);
    assert!(block.join(TAKE_FILE).exists());
    drop(held);

    let again = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert!(!block.exists());
    assert_eq!(take_record::read(&block).unwrap().capture_fps, 120);
}

#[test]
fn the_picked_folder_itself_never_goes() {
    let setup = Setup::new("root_itself");
    write_meta(&setup.root(), 120);
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty());
    assert!(plan.left_alone.is_empty(), "{:?}", plan.left_alone);
    let run = tidy(&[setup.root()], &setup.root());
    assert!(matches!(run.failed[0], TidyError::OutsideRoot { .. }));
    assert!(setup.root().join(TAKE_FILE).exists());
}

#[test]
fn a_folder_outside_the_picked_folder_is_refused() {
    let setup = Setup::new("outside");
    let elsewhere = Setup::new("outside_other");
    let block = elsewhere.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(matches!(run.failed[0], TidyError::OutsideRoot { .. }));
    assert!(block.join(TAKE_FILE).exists());
}

#[test]
fn a_destinations_folder_never_goes_nor_counts_as_a_session() {
    let setup = Setup::new("destinations");
    // A Destinations folder configured inside the picked one, holding a
    // block straight inside it.
    let destination = setup.capture.join("captures");
    let lone = setup.capture.join("lone_destination");
    std::fs::create_dir_all(&lone).unwrap();
    write_meta(&lone, 120);
    let block = destination.join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    write_meta(&block, 120);
    let protected = vec![destination.clone(), lone.clone()];
    let plan = find_json_only_folders(&setup.root(), &protected, &NOT_CANCELLED, |_| {}).unwrap();
    assert_eq!(plan.folders, vec![block.clone()]);
    let run = tidy_folders(&plan.folders, &setup.root(), &protected, |_| false, |_| {});
    assert_eq!(run.tidied.folders_removed, 1);
    assert_eq!(run.tidied.sessions_removed, 0);
    assert!(
        destination.exists(),
        "the emptied Destinations folder stays"
    );
    assert!(lone.join(TAKE_FILE).exists());
}

#[test]
fn a_session_a_batch_may_still_use_stays() {
    let setup = Setup::new("in_use");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let session = block.parent().unwrap().to_path_buf();
    let mut asked = Vec::new();
    let run = tidy_folders(
        std::slice::from_ref(&block),
        &setup.root(),
        &[],
        |s| {
            asked.push(s.to_path_buf());
            true
        },
        |_| {},
    );
    assert_eq!(run.tidied.folders_removed, 1);
    assert_eq!(run.tidied.sessions_removed, 0);
    assert!(session.exists());
    assert_eq!(asked, vec![session]);
}

#[test]
fn a_session_holding_other_blocks_stays() {
    let setup = Setup::new("session_other");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let kept = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b1");
    std::fs::create_dir_all(kept.join("take0000")).unwrap();
    let run = tidy(&find(&setup.root()).folders, &setup.root());
    assert_eq!(run.tidied.folders_removed, 1);
    assert_eq!(run.tidied.sessions_removed, 0);
    assert!(kept.exists() && !block.exists());
}

/// A take folder that kept the file itself (`take0000/dodstudio_take.json`):
/// its record is its block's, as every reader asks, and the block and session
/// it empties go too.
#[test]
fn a_take0000_holding_only_the_json_keeps_its_record_under_its_block() {
    let setup = Setup::new("take0000");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    let take = block.join("take0000");
    std::fs::create_dir_all(&take).unwrap();
    write_meta(&take, 90);
    let plan = find(&setup.root());
    assert_eq!(plan.folders, vec![take.clone()]);
    let run = tidy(&plan.folders, &setup.root());
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert_eq!(
        run.tidied.sessions_removed, 2,
        "the block, then the session"
    );
    assert!(!setup.capture.join("session_1").exists());
    assert_eq!(take_meta::recorded_fps(&take), Some(90));
}

#[test]
fn a_picked_path_that_is_not_a_full_folder_path_fails() {
    assert!(matches!(
        find_json_only_folders(Path::new("relative"), &[], &NOT_CANCELLED, |_| {}),
        Err(TidyError::NotAFullPath(_))
    ));
    let setup = Setup::new("missing_root");
    assert!(matches!(
        find_json_only_folders(&setup.capture.join("gone"), &[], &NOT_CANCELLED, |_| {}),
        Err(TidyError::NotAFolder(_))
    ));
}

#[test]
fn progress_counts_every_folder_looked_in() {
    let setup = Setup::new("progress");
    setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let mut seen = Vec::new();
    find_json_only_folders(&setup.root(), &[], &NOT_CANCELLED, |n| seen.push(n)).unwrap();
    assert_eq!(seen, vec![1, 2, 3]);
    let mut done = Vec::new();
    let plan = find(&setup.root());
    tidy_folders(
        &plan.folders,
        &setup.root(),
        &[],
        |_| false,
        |n| done.push(n),
    );
    assert_eq!(done, vec![1]);
}

/// Makes `link` a directory junction to `target` (no admin rights needed),
/// through the Win32 call rather than `cmd`'s `mklink`, which misreads `&`,
/// `^` and `%` in a path (#1915, #2267).
#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    crate::sys::junction::create(link, target).unwrap();
}

/// Two `take*` folders in one block, each holding only the file: either
/// record would be kept under the block and answer for the other take.
#[test]
fn two_take_folders_in_one_block_are_both_left_alone() {
    let setup = Setup::new("two_takes_one_block");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    for (take, fps) in [("take0000", 60), ("take0001", 120)] {
        std::fs::create_dir_all(block.join(take)).unwrap();
        write_meta(&block.join(take), fps);
    }
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert_eq!(plan.left_alone.len(), 2);
    assert!(
        plan.left_alone
            .iter()
            .all(|e| matches!(e, TidyError::SharesItsBlock(_)))
    );
    // Handed both anyway: both refused, both files stay, no record kept.
    let both = [block.join("take0000"), block.join("take0001")];
    let run = tidy(&both, &setup.root());
    assert_eq!(run.tidied.folders_removed, 0);
    assert!(matches!(
        run.failed[..],
        [TidyError::SharesItsBlock(_), TidyError::SharesItsBlock(_)]
    ));
    assert!(both.iter().all(|t| t.join(TAKE_FILE).exists()));
    assert_eq!(take_record::read(&block), None);
}

/// A `take0000` holding only its file beside a `take0001` holding frames:
/// its record would be kept under the block and answer for `take0001`,
/// changing that live take's render rate.
#[test]
fn a_take_folder_beside_a_take_with_frames_is_left_alone() {
    let setup = Setup::new("take_beside_frames");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    let lone = block.join("take0000");
    std::fs::create_dir_all(&lone).unwrap();
    write_meta(&lone, 60);
    let live = block.join("take0001");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::write(live.join("00000.tga"), b"frame").unwrap();

    let plan = find(&setup.root());
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert!(matches!(
        plan.left_alone[..],
        [TidyError::SharesItsBlock(_)]
    ));
    let run = tidy(std::slice::from_ref(&lone), &setup.root());
    assert!(matches!(run.failed[..], [TidyError::SharesItsBlock(_)]));
    assert!(lone.join(TAKE_FILE).exists());
    assert_eq!(take_meta::recorded_fps(&live), None);
}

/// A block holding its own file and a `take0000` holding only its file:
/// the `take0000`'s record would sit behind the block's file, and readers
/// of the `take0000` would get the block's.
#[test]
fn a_take_folder_in_a_block_with_its_own_file_is_left_alone() {
    let setup = Setup::new("take_in_block_with_file");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let take = block.join("take0000");
    std::fs::create_dir_all(&take).unwrap();
    write_meta(&take, 120);
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert!(matches!(
        plan.left_alone[..],
        [TidyError::SharesItsBlock(_)]
    ));
    let run = tidy(&[take.clone(), block.clone()], &setup.root());
    assert_eq!(run.tidied.folders_removed, 0);
    assert!(take.join(TAKE_FILE).exists() && block.join(TAKE_FILE).exists());
    assert_eq!(take_meta::recorded_fps(&take), Some(120));
}

/// A different record already kept for a block (its own older one, say)
/// is never replaced by the folder's file.
#[test]
fn a_different_record_already_kept_is_never_replaced() {
    let setup = Setup::new("record_differs");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    take_record::keep(&block, &SessionMeta::new("s", 60)).unwrap();
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert!(matches!(
        plan.left_alone[..],
        [TidyError::RecordConflict(_)]
    ));
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(matches!(run.failed[..], [TidyError::RecordConflict(_)]));
    assert!(block.join(TAKE_FILE).exists());
    assert_eq!(take_record::read(&block).unwrap().capture_fps, 60);
}

/// Two found folders whose records would land in one place (two spellings
/// of one block, as a case-sensitive folder can hold): neither goes.
#[test]
fn two_spellings_of_one_block_are_both_left_alone() {
    let _setup = Setup::new("two_spellings");
    let meta = SessionMeta::new("s", 60);
    let found = vec![
        (PathBuf::from("Z:/cap/session_1/Block_0"), meta.clone()),
        (PathBuf::from("Z:/cap/session_1/block_0"), meta),
    ];
    let (folders, conflicts) = split_off_record_conflicts(found);
    assert!(folders.is_empty());
    assert!(matches!(
        conflicts[..],
        [TidyError::RecordShared(_), TidyError::RecordShared(_)]
    ));
}

/// A rerun after a delete that failed finds its own record, the same as
/// the file: that is no conflict.
#[test]
fn a_rerun_keeps_tidying_a_folder_whose_record_is_its_own() {
    let setup = Setup::new("rerun_own_record");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let meta = take_meta::read_exact(&[block.as_path()]).unwrap().unwrap();
    take_record::keep(&block, &meta).unwrap();
    let plan = find(&setup.root());
    assert_eq!(plan.folders, vec![block.clone()]);
    assert!(tidy(&plan.folders, &setup.root()).failed.is_empty());
}

#[cfg(windows)]
#[test]
fn a_junction_inside_the_picked_folder_is_never_walked_or_tidied() {
    let setup = Setup::new("junction_inside");
    let elsewhere = Setup::new("junction_inside_target");
    let session = elsewhere.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let session = session.parent().unwrap().to_path_buf();
    let to_session = setup.capture.join("linked_session");
    let to_block = setup.capture.join("linked_block");
    junction(&to_session, &session);
    junction(&to_block, &session.join("dodstudio_chain_01_b0"));

    let plan = find(&setup.root());
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert_eq!(plan.folders_checked, 1, "neither junction was walked");
    let run = tidy(
        &[to_block.clone(), to_session.join("dodstudio_chain_01_b0")],
        &setup.root(),
    );
    assert_eq!(run.tidied.folders_removed, 0);
    assert!(run.failed.iter().all(|e| matches!(
        e,
        TidyError::OutsideRoot { .. } | TidyError::LinkLeftAlone(_)
    )));
    assert!(
        session
            .join("dodstudio_chain_01_b0")
            .join(TAKE_FILE)
            .exists()
    );
    std::fs::remove_dir(&to_block).unwrap();
    std::fs::remove_dir(&to_session).unwrap();
}

#[cfg(windows)]
#[test]
fn a_junction_as_the_picked_folder_is_refused() {
    let setup = Setup::new("junction_root");
    setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let link_parent = Scratch::new("take_tidy_junction_root_link");
    let link = link_parent.join("picked");
    junction(&link, &setup.root());
    let result = find_json_only_folders(&link, &[], &NOT_CANCELLED, |_| {});
    assert!(matches!(result, Err(TidyError::IsALink(_))));
    std::fs::remove_dir(&link).unwrap();
}

#[test]
fn a_record_that_cannot_be_kept_removes_nothing() {
    let setup = Setup::new("record_fails");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    // A store that is a file: no record can be written under it.
    let not_a_folder = setup.capture.join("store_is_a_file");
    std::fs::write(&not_a_folder, b"x").unwrap();
    take_record::use_store_for_test(&not_a_folder);
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(matches!(run.failed[..], [TidyError::KeepRecord { .. }]));
    assert_eq!(run.tidied.records_kept, 0);
    assert!(block.join(TAKE_FILE).exists());
}

#[test]
fn a_record_that_does_not_read_back_stops_the_delete() {
    let setup = Setup::new("record_not_back");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    take_record::break_reads_for_test(true);
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    take_record::break_reads_for_test(false);
    assert!(matches!(run.failed[..], [TidyError::RecordNotReadBack(_)]));
    assert!(block.join(TAKE_FILE).exists());

    // The file's own JSON is checked too: a record whose original didn't
    // come back stops the delete the same way.
    take_record::drop_originals_for_test(true);
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    take_record::drop_originals_for_test(false);
    assert!(matches!(run.failed[..], [TidyError::RecordNotReadBack(_)]));
    assert!(block.join(TAKE_FILE).exists());
}

#[test]
fn a_destinations_folder_handed_to_tidy_is_refused() {
    let setup = Setup::new("destination_handed");
    let destination = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let run = tidy_folders(
        std::slice::from_ref(&destination),
        &setup.root(),
        std::slice::from_ref(&destination),
        |_| false,
        |_| {},
    );
    assert!(matches!(run.failed[..], [TidyError::Destinations(_)]));
    assert!(destination.join(TAKE_FILE).exists());
}

#[cfg(windows)]
#[test]
fn a_destinations_folder_under_another_spelling_never_goes() {
    let setup = Setup::new("destination_spelling");
    let destination = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let link_parent = Scratch::new("take_tidy_destination_spelling_link");
    let spelled = link_parent.join("dest");
    junction(&spelled, &destination);
    let protected = vec![spelled.clone()];
    let plan = find_json_only_folders(&setup.root(), &protected, &NOT_CANCELLED, |_| {}).unwrap();
    let run = tidy_folders(
        std::slice::from_ref(&destination),
        &setup.root(),
        &protected,
        |_| false,
        |_| {},
    );
    std::fs::remove_dir(&spelled).unwrap();
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert!(matches!(run.failed[..], [TidyError::Destinations(_)]));
    assert!(destination.join(TAKE_FILE).exists());
}

#[test]
fn the_picked_folder_stays_when_its_only_block_goes() {
    let setup = Setup::new("root_stays");
    let block = setup.capture.join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    write_meta(&block, 60);
    let run = tidy(&find(&setup.root()).folders, &setup.root());
    assert_eq!(run.tidied.folders_removed, 1);
    assert_eq!(run.tidied.sessions_removed, 0);
    assert!(setup.root().exists());
}

#[cfg(windows)]
#[test]
fn a_hidden_system_file_beside_the_json_keeps_the_folder() {
    let setup = Setup::new("hidden_system");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let hidden = block.join("desktop.ini");
    std::fs::write(&hidden, b"[x]").unwrap();
    std::process::Command::new("attrib")
        .args(["+h", "+s"])
        .arg(&hidden)
        .status()
        .unwrap();
    assert!(find(&setup.root()).folders.is_empty());
    std::process::Command::new("attrib")
        .args(["-h", "-s"])
        .arg(&hidden)
        .status()
        .unwrap();
}

#[test]
fn a_file_with_fields_this_build_does_not_know_keeps_them() {
    let setup = Setup::new("unknown_fields");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    let mut json = serde_json::to_value(SessionMeta::new("s", 60)).unwrap();
    json["from_a_newer_build"] = serde_json::json!({ "kept": true });
    std::fs::write(block.join(TAKE_FILE), serde_json::to_vec(&json).unwrap()).unwrap();
    let run = tidy(&find(&setup.root()).folders, &setup.root());
    assert_eq!(run.tidied.folders_removed, 1);
    let original = take_record::read_original(&block).unwrap();
    assert_eq!(original["from_a_newer_build"]["kept"], true);
    // A later update of the record carries the original forward.
    take_record::keep(&block, &SessionMeta::new("s", 90)).unwrap();
    assert_eq!(take_record::read_original(&block), Some(original));
}

#[test]
fn the_recycle_bin_and_system_folders_are_never_walked() {
    let setup = Setup::new("system_folders");
    for system in ["$RECYCLE.BIN", "System Volume Information"] {
        let inside = setup.capture.join(system).join("$R123456");
        std::fs::create_dir_all(&inside).unwrap();
        write_meta(&inside, 60);
    }
    let plan = find(&setup.root());
    assert!(plan.folders.is_empty(), "{:?}", plan.folders);
    assert_eq!(plan.folders_checked, 1);
}

#[test]
fn a_read_only_folder_is_left_alone_with_its_file() {
    let setup = Setup::new("read_only_folder");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let mut perms = std::fs::metadata(&block).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&block, perms.clone()).unwrap();
    let plan = find(&setup.root());
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    let file_stays = block.join(TAKE_FILE).exists();
    #[allow(
        clippy::permissions_set_readonly_false,
        reason = "undoes the test's own read-only flag so the scratch folder can go"
    )]
    perms.set_readonly(false);
    std::fs::set_permissions(&block, perms).unwrap();
    assert!(matches!(
        plan.left_alone[..],
        [TidyError::ReadOnlyFolder(_)]
    ));
    assert!(matches!(run.failed[..], [TidyError::ReadOnlyFolder(_)]));
    assert!(file_stays);
}

#[test]
fn a_cancelled_look_stops_and_reports_cancelled() {
    let setup = Setup::new("cancelled");
    setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let cancel = AtomicBool::new(false);
    let mut seen = 0;
    let result = find_json_only_folders(&setup.root(), &[], &cancel, |n| {
        seen = n;
        cancel.store(true, Ordering::Relaxed);
    });
    assert!(matches!(result, Err(TidyError::Cancelled)));
    assert_eq!(seen, 1, "stopped before the next folder");
}

/// What the look lists, the tidy takes; what it leaves alone, the tidy
/// refuses.
#[test]
fn the_look_and_the_tidy_agree() {
    let setup = Setup::new("agree");
    let goes = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let broken = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b1");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join(TAKE_FILE), b"{").unwrap();
    let block = setup
        .capture
        .join("session_2")
        .join("dodstudio_chain_01_b0");
    for (take, fps) in [("take0000", 60), ("take0001", 120)] {
        std::fs::create_dir_all(block.join(take)).unwrap();
        write_meta(&block.join(take), fps);
    }
    let plan = find(&setup.root());
    assert_eq!(plan.folders, vec![goes]);
    let left: Vec<PathBuf> = plan
        .left_alone
        .iter()
        .filter_map(|e| match e {
            TidyError::Unreadable(f) | TidyError::SharesItsBlock(f) => Some(f.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(left.len(), 3);
    let refused = tidy(&left, &setup.root());
    assert_eq!(refused.tidied.folders_removed, 0);
    assert_eq!(refused.failed.len(), 3);
    let taken = tidy(&plan.folders, &setup.root());
    assert!(taken.failed.is_empty(), "{:?}", taken.failed);
}

/// A junction inside the picked folder to a block that is also inside it:
/// it resolves inside, so only the link check stops the tidy from deleting
/// the real file through it under the junction's name.
#[cfg(windows)]
#[test]
fn a_junction_to_a_folder_inside_the_picked_folder_is_refused() {
    let setup = Setup::new("junction_inside_to_inside");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let link = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b9");
    junction(&link, &block);
    let run = tidy(std::slice::from_ref(&link), &setup.root());
    let file_stays = block.join(TAKE_FILE).exists();
    let _ = std::fs::remove_dir(&link);
    assert!(matches!(run.failed[..], [TidyError::LinkLeftAlone(_)]));
    assert!(file_stays);
    assert_eq!(take_record::read(&link), None);
}

/// Studio closed (or crashed) after a folder's file went and before the
/// folder did: the next look lists the empty folder, and the tidy removes it
/// with its session, writing no record.
#[test]
fn an_empty_folder_with_a_kept_record_is_finished_on_the_next_run() {
    let setup = Setup::new("leftover");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    take_record::keep(&block, &SessionMeta::new("s", 60)).unwrap();
    let plan = find(&setup.root());
    assert_eq!(plan.folders, vec![block.clone()]);
    let run = tidy(&plan.folders, &setup.root());
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert_eq!(run.tidied.folders_removed, 1);
    assert_eq!(run.tidied.records_kept, 0, "none written now");
    assert_eq!(run.tidied.sessions_removed, 1);
    assert!(!block.exists());
    assert_eq!(take_record::read(&block).unwrap().capture_fps, 60);
}

#[test]
fn an_empty_folder_without_a_record_is_never_listed() {
    let setup = Setup::new("empty_no_record");
    let block = setup
        .capture
        .join("session_1")
        .join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&block).unwrap();
    assert!(find(&setup.root()).folders.is_empty());
    let run = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(matches!(run.failed[..], [TidyError::NoLongerJsonOnly(_)]));
    assert!(block.exists());
}

/// A folder deleted by hand while the confirm was open, or named twice:
/// nothing left to do, and no failure for it.
#[test]
fn a_folder_already_gone_is_not_a_failure() {
    let setup = Setup::new("already_gone");
    let block = setup.json_only("session_1", "dodstudio_chain_01_b0", 60);
    let run = tidy(&[block.clone(), block.clone()], &setup.root());
    assert!(run.failed.is_empty(), "{:?}", run.failed);
    assert_eq!(run.tidied.folders_removed, 1);
    std::fs::create_dir_all(setup.capture.join("session_1")).unwrap();
    let gone = tidy(std::slice::from_ref(&block), &setup.root());
    assert!(gone.failed.is_empty(), "{:?}", gone.failed);
    assert_eq!(gone.tidied.folders_removed, 0);
}

#[test]
fn a_pick_inside_the_recycle_bin_is_refused() {
    let setup = Setup::new("pick_recycle_bin");
    let sid = setup.capture.join("$RECYCLE.BIN").join("S-1-5-21-1");
    let inside = sid.join("$R123456");
    std::fs::create_dir_all(&inside).unwrap();
    write_meta(&inside, 60);
    for pick in [setup.capture.join("$Recycle.Bin"), sid] {
        let result = find_json_only_folders(&pick, &[], &NOT_CANCELLED, |_| {});
        assert!(
            matches!(result, Err(TidyError::InASystemFolder(_))),
            "{}",
            pick.display()
        );
    }
}

/// The folder's 8.3 short name (`DODSTU~1`), or `None` when its volume makes
/// none.
#[cfg(windows)]
fn short_name(path: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    unsafe extern "system" {
        fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut buf = vec![0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `buf` holds `buf.len()` u16s.
    let len = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), 1024) };
    let len = usize::try_from(len)
        .ok()
        .filter(|&n| n > 0 && n < buf.len())?;
    let short = PathBuf::from(std::ffi::OsString::from_wide(&buf[..len]));
    (short != path).then_some(short)
}

/// A Destinations folder given by its 8.3 short name, or under a parent
/// given by one, is still never listed or tidied. Scratch folders are on the
/// system drive, which makes short names; on a volume that doesn't, the test
/// says so and checks nothing.
#[cfg(windows)]
#[test]
fn a_destinations_folder_given_by_its_short_name_never_goes() {
    let setup = Setup::new("destination_short_name");
    let destination = setup.json_only("long session folder", "dodstudio long destination", 60);
    let Some(short) = short_name(&destination) else {
        eprintln!("no 8.3 names on this volume: nothing to check");
        return;
    };
    let parent_short = short_name(destination.parent().unwrap())
        .map(|p| p.join("dodstudio long destination"))
        .unwrap();
    for spelled in [short, parent_short] {
        let protected = vec![spelled.clone()];
        let plan =
            find_json_only_folders(&setup.root(), &protected, &NOT_CANCELLED, |_| {}).unwrap();
        let run = tidy_folders(
            std::slice::from_ref(&destination),
            &setup.root(),
            &protected,
            |_| false,
            |_| {},
        );
        assert!(
            plan.folders.is_empty(),
            "{}: {:?}",
            spelled.display(),
            plan.folders
        );
        assert!(matches!(run.failed[..], [TidyError::Destinations(_)]));
        assert!(destination.join(TAKE_FILE).exists());
    }
}
