use super::*;
use crate::test_support::Scratch;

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
    find_json_only_folders(root, &[], |_| {}).unwrap()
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
    assert!(find(&setup.root()).folders.is_empty());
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
    let plan = find_json_only_folders(&setup.root(), &protected, |_| {}).unwrap();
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
        find_json_only_folders(Path::new("relative"), &[], |_| {}),
        Err(TidyError::NotAFullPath(_))
    ));
    let setup = Setup::new("missing_root");
    assert!(matches!(
        find_json_only_folders(&setup.capture.join("gone"), &[], |_| {}),
        Err(TidyError::NotAFolder(_))
    ));
}

#[test]
fn progress_counts_every_folder_looked_in() {
    let setup = Setup::new("progress");
    setup.json_only("session_1", "dodstudio_chain_01_b0", 120);
    let mut seen = Vec::new();
    find_json_only_folders(&setup.root(), &[], |n| seen.push(n)).unwrap();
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
