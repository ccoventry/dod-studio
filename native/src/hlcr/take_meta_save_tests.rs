//! How a take's file is saved: whole or not at all, through a partial beside
//! it (`save`, `read_file`).

use super::*;
use crate::test_support::Scratch;

/// `<capture>/<session>/<block>/take0000`: the guard to hold, the block
/// folder (where the file goes) and the take folder.
fn block_with_take(name: &str) -> (Scratch, PathBuf, PathBuf) {
    let root = Scratch::new(format_args!("take_meta_save_{name}"));
    let block = root.join("session_x").join("dodstudio_chain_01_b0");
    let take = block.join("take0000");
    std::fs::create_dir_all(&take).expect("take dirs");
    (root, block, take)
}

fn attempt_at(started_unix_ms: u64, stream: &str) -> RenderAttempt {
    // Read, not built, so a field added to an attempt needs no change here.
    serde_json::from_value(serde_json::json!({
        "started_unix_ms": started_unix_ms,
        "stream": stream,
        "codec": "prores",
        "fps": 300,
        "outcome": "started",
    }))
    .expect("an attempt")
}

#[test]
fn the_partial_is_one_of_our_own_files() {
    // The name the partial really has, not only the constant's.
    let partial = super::super::take_record::partial_path(Path::new(TAKE_FILE));
    assert_eq!(partial, Path::new(TAKE_FILE_PARTIAL));
    assert!(is_metadata(partial.as_os_str()));
}

/// Another name for the bytes on disk: a save that writes into the file
/// changes them too, one that puts a new file in its place doesn't.
fn same_bytes(block: &Path) -> PathBuf {
    let other_name = block.join("same_bytes.txt");
    std::fs::hard_link(block.join(TAKE_FILE), &other_name).expect("hard link");
    other_name
}

#[test]
fn a_render_s_history_goes_into_a_new_file_so_a_cut_off_write_loses_nothing() {
    let (_root, block, take) = block_with_take("whole");
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");
    let before = std::fs::read(block.join(TAKE_FILE)).unwrap();
    let other_name = same_bytes(&block);
    record_render_start(&take, &attempt_at(1, "all")).expect("start");
    assert_eq!(std::fs::read(other_name).unwrap(), before);
    assert_eq!(read_history(&take).len(), 1);
}

#[test]
fn the_batchs_end_goes_into_a_new_file_so_a_cut_off_write_loses_nothing() {
    let (_root, block, take) = block_with_take("whole_end");
    record_render_start(&take, &attempt_at(1, "all")).expect("start");
    let before = std::fs::read(block.join(TAKE_FILE)).unwrap();
    let other_name = same_bytes(&block);
    write_keeping_renders(&block, SessionMeta::new("session_x", 120)).expect("write");
    assert_eq!(std::fs::read(other_name).unwrap(), before);
    assert_eq!(recorded_fps(&take), Some(120));
}

/// The partial's name is taken by a folder, so the new file can't be
/// written, as on a full disk.
#[test]
fn a_save_that_fails_leaves_the_file_as_it_was() {
    let (_root, block, take) = block_with_take("save_fails");
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");
    std::fs::create_dir(block.join(TAKE_FILE_PARTIAL)).unwrap();
    assert!(record_render_start(&take, &attempt_at(1, "all")).is_err());
    assert_eq!(recorded_fps(&take), Some(120));
}

#[test]
fn a_save_leaves_no_partial_and_replaces_one_a_crash_left() {
    let (_root, block, take) = block_with_take("partial");
    std::fs::write(block.join(TAKE_FILE_PARTIAL), b"{\"form").unwrap();
    record_render_start(&take, &attempt_at(1, "all")).expect("start");
    assert_eq!(read_history(&take).len(), 1);
    assert!(!block.join(TAKE_FILE_PARTIAL).exists());
}

/// A power cut between losing the old file and naming the new one.
#[test]
fn a_whole_partial_answers_for_a_missing_file_and_half_of_one_does_not() {
    let (_root, block, take) = block_with_take("partial_only");
    let whole = serde_json::to_vec(&SessionMeta::new("session_x", 120)).unwrap();
    std::fs::write(block.join(TAKE_FILE_PARTIAL), &whole).unwrap();
    assert_eq!(recorded_fps(&take), Some(120));
    assert_eq!(
        read_exact(&[&take, &block]).map(|m| m.map(|m| m.capture_fps)),
        Ok(Some(120))
    );
    std::fs::write(block.join(TAKE_FILE_PARTIAL), &whole[..whole.len() / 2]).unwrap();
    assert_eq!(read_for_take(&take), None);
    assert_eq!(read_exact(&[&take, &block]), Ok(None));
}

#[test]
fn a_read_only_file_is_refused_and_keeps_what_it_says() {
    let (_root, block, take) = block_with_take("read_only");
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");
    let set_read_only = |yes| {
        let mut permissions = std::fs::metadata(block.join(TAKE_FILE))
            .unwrap()
            .permissions();
        permissions.set_readonly(yes);
        std::fs::set_permissions(block.join(TAKE_FILE), permissions).unwrap();
    };
    set_read_only(true);
    let refused = record_render_start(&take, &attempt_at(1, "all"));
    set_read_only(false);
    assert_eq!(
        refused.map_err(|e| e.kind()),
        Err(std::io::ErrorKind::PermissionDenied)
    );
    assert_eq!(read_history(&take), []);
    assert_eq!(recorded_fps(&take), Some(120));
}

/// A program that opened the file without delete sharing (a virus scan)
/// for a moment: the save waits for it rather than losing the render.
#[cfg(windows)]
#[test]
fn a_save_waits_for_a_reader_that_lets_go() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    let (_root, block, take) = block_with_take("held");
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(block.join(TAKE_FILE))
        .unwrap();
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(held);
    });
    let saved = record_render_start(&take, &attempt_at(1, "all"));
    letting_go.join().unwrap();
    assert!(saved.is_ok(), "{saved:?}");
    assert_eq!(read_history(&take).len(), 1);
    assert!(!block.join(TAKE_FILE_PARTIAL).exists());
}

/// A delete that stopped kept a record, then a power cut left only the
/// partial: what is written next must be what the next read finds.
#[test]
fn a_write_beside_a_whole_partial_is_what_the_next_read_finds() {
    let records = Scratch::new("take_meta_save_records_partial_write");
    super::super::take_record::use_store_for_test(records.path());
    let (_root, block, take) = block_with_take("partial_write");
    let old = SessionMeta::new("session_x", 60);
    super::super::take_record::keep(&block, &old).expect("keep");
    let whole = serde_json::to_vec(&old).unwrap();
    std::fs::write(block.join(TAKE_FILE_PARTIAL), &whole).unwrap();
    assert!(super::super::take_record::holds_take_file(&take));
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");
    assert_eq!(recorded_fps(&take), Some(120));
}

/// A take captured by hand straight into the Destination, `<root>/take0000`,
/// has its file in the Destination itself, two folders above every block.
fn hand_made_take_rendered(root: &Scratch) -> PathBuf {
    let hand_made = root.join("take0000");
    std::fs::create_dir_all(&hand_made).expect("take dir");
    record_render_start(&hand_made, &attempt_at(1, "all")).expect("start");
    assert!(root.join(TAKE_FILE).is_file());
    hand_made
}

#[test]
fn the_batchs_end_takes_no_renders_from_a_take_captured_by_hand() {
    let (root, block, take) = block_with_take("no_foreign_renders");
    let hand_made = hand_made_take_rendered(&root);
    write_keeping_renders(&block, SessionMeta::new("session_x", 120)).expect("write");
    assert_eq!(read_history(&take), []);
    assert_eq!(recorded_fps(&take), Some(120));
    assert_eq!(read_history(&hand_made).len(), 1);
}

#[test]
fn a_noted_plan_goes_into_the_clips_own_file_not_the_destinations() {
    let (root, block, take) = block_with_take("plan_own_file");
    let hand_made = hand_made_take_rendered(&root);
    let plan = super::super::take_plan::TakePlan {
        length_secs: 10.0,
        kill_offsets_secs: vec![2.0],
        sped_up: Vec::new(),
        lead_secs: None,
        kills: Vec::new(),
    };
    note_plan(&block, Some(plan.clone()), None);
    assert!(block.join(TAKE_FILE).is_file());
    assert_eq!(read_for_take(&take).and_then(|m| m.plan), Some(plan));
    assert_eq!(read_history(&take), []);
    assert_eq!(read_for_take(&hand_made).and_then(|m| m.plan), None);
}

/// A clip that was deleted answers from the record Studio kept of it, and one
/// with no record from nothing: not from the Destination's file, whose
/// renders an older build saved without a take's name.
#[test]
fn a_gone_clips_history_is_its_kept_record_alone() {
    let store = Scratch::new("take_meta_save_gone_store");
    super::super::take_record::use_store_for_test(store.path());
    let (root, block, _take) = block_with_take("gone_history");
    let mut hand_made = SessionMeta::new("", 0);
    hand_made.renders.push(attempt_at(1, "all"));
    write(&root, &hand_made).expect("the Destination's file");
    std::fs::remove_dir_all(&block).expect("the clip goes");
    assert_eq!(read_clip_history(&block), []);
    let mut clip = SessionMeta::new("session_x", 120);
    clip.renders.push(attempt_at(2, "all"));
    super::super::take_record::keep(&block, &clip).expect("keep");
    assert_eq!(read_clip_history(&block), clip.renders);
    assert_eq!(read_clip_history(&block.join("take0000")), clip.renders);
}

/// The file is there and can't be read: no fresh one takes its place.
#[test]
fn a_file_that_cannot_be_read_is_never_started_afresh() {
    let (_root, block, take) = block_with_take("unreadable");
    std::fs::create_dir(block.join(TAKE_FILE)).unwrap();
    assert!(history_file(&take, &search_path(&take)).is_none());
    let batch_end = write_keeping_renders(&block, SessionMeta::new("session_x", 120));
    assert!(batch_end.is_err());
    assert!(!block.join(TAKE_FILE_PARTIAL).exists());
}

/// A backup that holds the file for a moment, letting nothing else read it:
/// `save` waits and keeps what the file says.
#[cfg(windows)]
fn waits_for_a_program_that_lets_nobody_read(
    name: &str,
    save: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) {
    use std::os::windows::fs::OpenOptionsExt;
    let (_root, block, take) = block_with_take(name);
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");
    record_render_start(&take, &attempt_at(1, "all")).expect("start");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(block.join(TAKE_FILE))
        .unwrap();
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(held);
    });
    let saved = save(&block, &take);
    letting_go.join().unwrap();
    assert!(saved.is_ok(), "{saved:?}");
    assert_eq!(read_history(&take)[0].started_unix_ms, 1);
    assert_eq!(recorded_fps(&take), Some(120));
}

#[cfg(windows)]
#[test]
fn a_save_waits_for_a_program_that_lets_nobody_read() {
    waits_for_a_program_that_lets_nobody_read("held_unread", |_, take| {
        record_render_start(take, &attempt_at(2, "all"))
    });
}

#[cfg(windows)]
#[test]
fn the_batchs_end_waits_for_a_program_that_lets_nobody_read() {
    waits_for_a_program_that_lets_nobody_read("held_unread_end", |block, _| {
        write_keeping_renders(block, SessionMeta::new("session_x", 120))
    });
}

/// A render whose start couldn't be saved, say because another program held
/// the file: its end is then all there is to keep.
#[test]
fn a_render_whose_start_could_not_be_saved_is_recorded_as_it_ends() {
    let (_root, block, take) = block_with_take("end_alone");
    let wav = take.join("sound.wav");
    std::fs::write(&wav, b"x").unwrap();
    filetime::set_file_mtime(&wav, filetime::FileTime::from_unix_time(3, 0)).unwrap();
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");
    let ended = RenderAttempt {
        outcome: RenderOutcome::Finished,
        ..attempt_at(5_000, "all")
    };
    record_render_end(&take, &ended).expect("end");
    let expected = RenderAttempt {
        take: Some("take0000".to_string()),
        take_recorded_unix_ms: Some(3_000),
        ..ended
    };
    assert_eq!(read_history(&take), [expected]);
}

/// Puts a link to itself where `file` is, so nothing can read it, and the
/// file beside it under the name returned.
#[cfg(unix)]
fn make_unreadable(file: &Path) -> PathBuf {
    let aside = file.with_extension("aside");
    std::fs::rename(file, &aside).expect("aside");
    std::os::unix::fs::symlink(file, file).expect("link");
    aside
}

#[cfg(unix)]
#[test]
fn the_batchs_end_leaves_a_take_file_it_cannot_read() {
    let (_root, block, take) = block_with_take("end_unreadable");
    record_render_start(&take, &attempt_at(1, "all")).expect("start");
    let file = block.join(TAKE_FILE);
    let aside = make_unreadable(&file);
    assert!(write_keeping_renders(&block, SessionMeta::new("session_x", 120)).is_err());
    std::fs::rename(&aside, &file).expect("back");
    assert_eq!(read_history(&take).len(), 1);
}

/// What a take's file, or the record kept of it, can hold that this build
/// can't understand: half a write, and a newer Studio's format.
fn not_understood(whole: &Path, newer: impl Fn(&mut serde_json::Value)) -> [Vec<u8>; 2] {
    let bytes = std::fs::read(whole).expect("bytes");
    let mut json = serde_json::from_slice(&bytes).expect("json");
    newer(&mut json);
    let newer = serde_json::to_vec(&json).expect("bytes");
    [bytes[..bytes.len() / 2].to_vec(), newer]
}

#[test]
fn the_batchs_end_leaves_a_take_file_it_cannot_understand() {
    let (_root, block, take) = block_with_take("end_not_understood");
    record_render_start(&take, &attempt_at(1, "all")).expect("start");
    let file = block.join(TAKE_FILE);
    for bytes in not_understood(&file, |json| json["format"] = (FORMAT + 1).into()) {
        std::fs::write(&file, &bytes).expect("write");
        assert!(write_keeping_renders(&block, SessionMeta::new("session_x", 120)).is_err());
        assert_eq!(std::fs::read(&file).expect("read"), bytes);
    }
}

/// The folder is there without its file, as a delete that stopped partway
/// leaves it: a new file would overrule the record.
#[test]
fn no_file_is_started_over_a_kept_record_that_cannot_be_understood() {
    let store = Scratch::new("take_meta_save_not_understood_store");
    super::super::take_record::use_store_for_test(store.path());
    let (_root, block, take) = block_with_take("kept_not_understood");
    let mut clip = SessionMeta::new("session_x", 120);
    clip.renders.push(attempt_at(2, "all"));
    super::super::take_record::keep(&block, &clip).expect("keep");
    let records = std::fs::read_dir(store.join("session_x")).unwrap();
    let record = records.flatten().next().expect("the record").path();
    for bytes in not_understood(&record, |json| json["meta"]["format"] = (FORMAT + 1).into()) {
        std::fs::write(&record, &bytes).expect("write");
        assert!(record_render_start(&take, &attempt_at(3, "all")).is_err());
        assert!(write_keeping_renders(&block, SessionMeta::new("session_x", 120)).is_err());
        assert!(!block.join(TAKE_FILE).exists());
        assert_eq!(std::fs::read(&record).expect("read"), bytes);
    }
    // Half a partial is what a crash mid-write left: there is no record.
    let partial = super::super::take_record::partial_path(&record);
    std::fs::write(partial, b"{ \"block_fol").expect("write");
    std::fs::remove_file(&record).expect("remove");
    write_keeping_renders(&block, SessionMeta::new("session_x", 120)).expect("write");
    assert!(block.join(TAKE_FILE).exists());
}

/// A delete that stopped partway left the folder without its file, and the
/// record kept of it can't be read: a new file would overrule the record.
#[cfg(unix)]
#[test]
fn no_file_is_started_over_a_kept_record_that_cannot_be_read() {
    let store = Scratch::new("take_meta_save_unreadable_store");
    super::super::take_record::use_store_for_test(store.path());
    let (_root, block, take) = block_with_take("kept_unreadable");
    let mut clip = SessionMeta::new("session_x", 120);
    clip.renders.push(attempt_at(2, "all"));
    super::super::take_record::keep(&block, &clip).expect("keep");
    let records = std::fs::read_dir(store.join("session_x")).unwrap();
    let record = records.flatten().next().expect("the record").path();
    make_unreadable(&record);
    assert!(record_render_start(&take, &attempt_at(3, "all")).is_err());
    assert!(write_keeping_renders(&block, SessionMeta::new("session_x", 120)).is_err());
    assert!(!block.join(TAKE_FILE).exists());
}
