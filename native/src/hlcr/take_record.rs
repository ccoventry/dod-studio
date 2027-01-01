//! A take's record kept in app data once its folder is gone (#1527).
//!
//! `dodstudio_take.json` lives beside a take's frames so it travels with them
//! (`take_meta`, #14). Once Studio deletes the frames there is nothing left to
//! travel with, and a block folder holding only that file is clutter a user
//! will delete without knowing it matters. So Delete Take removes the whole
//! block folder and keeps the record here first: render history (#438), the
//! capture rate, the plan and settings.
//!
//! Keyed by the block folder's path, not by `<session>/<block>`: the record
//! answers "what was in the folder that was here", which is what its readers
//! ask (a batch's verification, a render row for a path). A take whose folder
//! still exists carries its own file, and that always wins (`take_meta`).
//!
//! One small file per take, `take_records/<session>/<block>-<hash>.json`, so a
//! person browsing app data can see which take each one was.

use std::path::{Path, PathBuf};

use super::take_meta::SessionMeta;
use crate::sys::file_in_use::retry_while_in_use;

/// One kept record: the folder it described, and what its file said.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
struct KeptRecord {
    /// The block folder as it was, so a lookup can check it found the right
    /// one (two paths could share a hash).
    block_folder: String,
    meta: SessionMeta,
    /// The take file's JSON as parsed when Tidy Take Folders removed its
    /// folder (`take_tidy`, #1527): fields a newer build wrote that this one
    /// doesn't know survive in it. Not byte for byte: key order is not kept,
    /// and a number past what a 64-bit float holds is rounded (Studio writes
    /// none). Carried forward by later `keep`s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original: Option<serde_json::Value>,
}

/// The block folder a take folder belongs to: HLAE's nested `take0000`'s
/// parent, or the folder itself. The same rule as `paths::take_key`.
pub fn block_folder_of(take_folder: &Path) -> Option<&Path> {
    if take_folder.file_name().is_some_and(is_take_number_folder) {
        take_folder.parent()
    } else {
        Some(take_folder)
    }
}

/// Whether a folder's name is one HLAE gives a take (`take0000`, ...): one
/// starting `take`, in any case.
pub fn is_take_number_folder(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().to_lowercase().starts_with("take")
}

/// The record kept for the take at `take_folder`, when its block folder no
/// longer holds a `dodstudio_take.json` and a record was kept: the folder is
/// gone, or a delete stopped partway after the file went (it goes last, but
/// an emptied folder can still fail to go). A folder holding its own file
/// always describes itself, so one put back from the Recycle Bin is never
/// overruled by the record.
pub fn read_for_take(take_folder: &Path) -> Option<SessionMeta> {
    let block = block_folder_of(take_folder)?;
    if holds_take_file(take_folder) {
        return None;
    }
    read(block)
}

/// Whether the take folder or its block folder holds a `dodstudio_take.json`
/// (`take_meta::holds_file`).
pub fn holds_take_file(take_folder: &Path) -> bool {
    let block = block_folder_of(take_folder).unwrap_or(take_folder);
    [take_folder, block]
        .iter()
        .any(|dir| super::take_meta::holds_file(dir))
}

/// Whether two paths name the same folder, spelled as records key them
/// (either slash, any case, no trailing slash).
pub fn same_folder(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// The record kept for `block_folder`, whether or not the folder exists.
pub fn read(block_folder: &Path) -> Option<SessionMeta> {
    #[cfg(test)]
    if BREAK_READ.with(std::cell::Cell::get) {
        return None;
    }
    read_kept(block_folder).map(|kept| kept.meta)
}

/// The take file as it was when its folder was tidied, when the record holds
/// one (`keep_file`).
pub(crate) fn read_original(block_folder: &Path) -> Option<serde_json::Value> {
    read_kept(block_folder).and_then(|kept| kept.original)
}

/// The record kept for `block_folder`. When there is none but a whole
/// `.json.partial` is (a power cut between the flush and the rename reaching
/// the disk), that one: it was complete and flushed, and the take file it
/// stands for may already be gone (#1527). The next `keep` replaces it.
fn read_kept(block_folder: &Path) -> Option<KeptRecord> {
    let bytes = read_record_file(block_folder).ok()??;
    parse_kept(&bytes, block_folder).ok()?
}

/// [`read`], with an error for a record that is there and can't be read or
/// understood: a write must not take that one for none.
pub(super) fn read_if_there(block_folder: &Path) -> std::io::Result<Option<SessionMeta>> {
    let Some(bytes) = read_record_file(block_folder)? else {
        return Ok(None);
    };
    match parse_kept(&bytes, block_folder) {
        Ok(Some(kept)) if kept.meta.has_known_format() => Ok(Some(kept.meta)),
        Ok(None) => Ok(None),
        Ok(Some(_)) | Err(_) => Err(super::take_meta::not_understood()),
    }
}

/// The bytes of `block_folder`'s record, or its whole partial's when it is
/// missing; `None` when neither is there. Waited for, about 2 s, while another
/// program lets nobody read it, as a take's own file is.
fn read_record_file(block_folder: &Path) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::ErrorKind::NotFound;
    let Some(path) = record_path(block_folder) else {
        return Ok(None);
    };
    let read = retry_while_in_use(|| std::fs::read(&path)).or_else(|e| match e.kind() {
        NotFound => super::take_meta::whole_partial(&path).ok_or(e),
        _ => Err(e),
    });
    match read {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The record in `bytes`, when it is `block_folder`'s.
fn parse_kept(bytes: &[u8], block_folder: &Path) -> serde_json::Result<Option<KeptRecord>> {
    let kept: KeptRecord = serde_json::from_slice(bytes)?;
    #[cfg(test)]
    let kept = KeptRecord {
        original: kept
            .original
            .filter(|_| !DROP_ORIGINAL.with(std::cell::Cell::get)),
        ..kept
    };
    let is_its = path_key(Path::new(&kept.block_folder)) == path_key(block_folder);
    Ok(is_its.then_some(kept))
}

/// Where a record, or a take's own file, is written before it is renamed
/// into place.
pub(super) fn partial_path(json_file: &Path) -> PathBuf {
    json_file.with_extension("json.partial")
}

/// Keeps `meta` as the record of `block_folder`, replacing any earlier one
/// (and carrying forward the original file an earlier one held).
pub fn keep(block_folder: &Path, meta: &SessionMeta) -> std::io::Result<()> {
    let original = read_original(block_folder);
    write_kept(block_folder, meta, original)
}

/// Keeps `meta` as the record of `block_folder` together with the take
/// file's own JSON, `original`, so nothing a newer build wrote into the file
/// is lost when the file goes (#1527).
pub fn keep_file(
    block_folder: &Path,
    meta: &SessionMeta,
    original: serde_json::Value,
) -> std::io::Result<()> {
    write_kept(block_folder, meta, Some(original))
}

fn write_kept(
    block_folder: &Path,
    meta: &SessionMeta,
    original: Option<serde_json::Value>,
) -> std::io::Result<()> {
    let path = record_path(block_folder).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the folder has no name to keep a record under, or there is no store",
        )
    })?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let kept = KeptRecord {
        block_folder: block_folder.to_string_lossy().into_owned(),
        meta: meta.clone(),
        original,
    };
    let json = serde_json::to_vec_pretty(&kept)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    replace_whole(&path, &json, rename_to_disk)
}

/// Writes `json` beside `path` and puts it in place with `rename`, so a full
/// disk or a crash mid-write never leaves half a file where a whole one was.
/// Flushed to the disk before the rename: a caller may delete the only other
/// copy straight after (#1527), and a rename can reach the disk before the
/// data does. On a failure what was at `path` stands, and the partial goes.
pub(super) fn replace_whole(
    path: &Path,
    json: &[u8],
    rename: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::io::Write;
    let partial = partial_path(path);
    let written = std::fs::File::create(&partial).and_then(|mut file| {
        file.write_all(json)?;
        file.sync_all()
    });
    written
        .and_then(|()| rename(&partial, path))
        .inspect_err(|_| {
            // A partial left here would only read as the file if the old one
            // went.
            let _ = std::fs::remove_file(&partial);
        })
}

/// Renames `from` over `to` and returns once the rename is on the disk, not
/// only in the volume's cache: the caller may delete the take file, on
/// another drive that flushes on its own schedule, straight after (#1527).
/// `MOVEFILE_WRITE_THROUGH` has no test that can fail (only a power cut shows
/// it); `read_kept`'s fallback to a whole partial covers a cut that beats it.
#[cfg(windows)]
fn rename_to_disk(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated paths that outlive the call.
    let ok = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn rename_to_disk(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

/// The key a folder's record is kept under: its block folder's, spelled as
/// records key it. Two folders with one key share one record.
pub(crate) fn block_key(folder: &Path) -> String {
    path_key(block_folder_of(folder).unwrap_or(folder))
}

/// The folder the records are kept in, for telling the user where they went.
pub fn store_folder() -> Option<PathBuf> {
    store_dir()
}

/// `<store>/<session>/<block>-<hash>.json`, or `None` for a path without a
/// block name (or, in a test, no store).
fn record_path(block_folder: &Path) -> Option<PathBuf> {
    let block = block_folder.file_name()?.to_string_lossy().to_lowercase();
    let session = block_folder
        .parent()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "_".to_string());
    let hash = analysis::fnv1a::fnv1a_hash(path_key(block_folder).as_bytes());
    Some(
        store_dir()?
            .join(session)
            .join(format!("{block}-{hash:016x}.json")),
    )
}

/// One spelling per folder: either slash, any case, no trailing slash. Windows
/// paths are case-insensitive, and the frontend hands paths back with either
/// slash.
fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

#[cfg(not(test))]
fn store_dir() -> Option<PathBuf> {
    // The folder under app data that holds the records.
    const STORE_DIR: &str = "take_records";
    Some(crate::shared::paths::get_appdata_dir().join(STORE_DIR))
}

/// Tests never touch the real app data: a test that keeps records points the
/// store at a scratch folder of its own (`use_store_for_test`). In one that
/// doesn't, there are no records and keeping one fails.
#[cfg(test)]
fn store_dir() -> Option<PathBuf> {
    TEST_STORE.with(|s| s.borrow().clone())
}

#[cfg(test)]
thread_local! {
    static TEST_STORE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    static BREAK_READ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DROP_ORIGINAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes every read on this test thread drop the record's original file, so
/// a test can show the read-back checks it too.
#[cfg(test)]
pub(crate) fn drop_originals_for_test(dropped: bool) {
    DROP_ORIGINAL.with(|b| b.set(dropped));
}

/// Makes every `read` on this test thread find no record (the original still
/// reads), so a test can show what a record that doesn't read back stops.
#[cfg(test)]
pub(crate) fn break_reads_for_test(broken: bool) {
    BREAK_READ.with(|b| b.set(broken));
}

/// Points this test thread's store at `dir`.
#[cfg(test)]
pub(crate) fn use_store_for_test(dir: &Path) {
    TEST_STORE.with(|s| *s.borrow_mut() = Some(dir.to_path_buf()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn meta() -> SessionMeta {
        SessionMeta::new("s", 120)
    }

    #[test]
    fn a_kept_record_reads_back_once_its_folder_is_gone() {
        let store = Scratch::new("take_record_store_back");
        use_store_for_test(store.path());
        let capture = Scratch::new("take_record_capture_back");
        let block = capture.join("session_1").join("dodstudio_chain_01_b0");
        keep(&block, &meta()).unwrap();
        assert_eq!(read(&block), Some(meta()));
        assert_eq!(read_for_take(&block.join("take0000")), Some(meta()));
        assert_eq!(read_for_take(&block), Some(meta()));
    }

    #[test]
    fn a_folder_holding_its_own_file_describes_itself() {
        let store = Scratch::new("take_record_store_exists");
        use_store_for_test(store.path());
        let capture = Scratch::new("take_record_capture_exists");
        let block = capture.join("session_1").join("dodstudio_chain_01_b0");
        keep(&block, &meta()).unwrap();
        std::fs::create_dir_all(&block).unwrap();
        std::fs::write(
            block.join(super::super::take_meta::TAKE_FILE),
            serde_json::to_vec(&SessionMeta::new("own", 60)).unwrap(),
        )
        .unwrap();
        assert_eq!(read_for_take(&block), None);
        assert_eq!(read_for_take(&block.join("take0000")), None);
    }

    /// A delete that stopped partway, after the file went: the folder is
    /// there, the file isn't, and the record answers.
    #[test]
    fn a_folder_left_without_its_file_reads_the_record() {
        let store = Scratch::new("take_record_store_left");
        use_store_for_test(store.path());
        let capture = Scratch::new("take_record_capture_left");
        let block = capture.join("session_1").join("dodstudio_chain_01_b0");
        keep(&block, &meta()).unwrap();
        std::fs::create_dir_all(block.join("take0000")).unwrap();
        assert_eq!(read_for_take(&block.join("take0000")), Some(meta()));
    }

    #[test]
    fn either_slash_and_any_case_find_the_same_record() {
        let store = Scratch::new("take_record_store_spelling");
        use_store_for_test(store.path());
        let block = PathBuf::from("Z:/Captures/Session_1/Chain_01_b0");
        keep(&block, &meta()).unwrap();
        let other = PathBuf::from(
            "z:/captures/session_1/chain_01_b0/".replace('/', std::path::MAIN_SEPARATOR_STR),
        );
        assert_eq!(read(&other), Some(meta()));
    }

    #[test]
    fn two_blocks_with_the_same_names_keep_their_own_records() {
        let store = Scratch::new("take_record_store_two");
        use_store_for_test(store.path());
        let a = PathBuf::from("Z:/a/session_1/chain_01_b0");
        let b = PathBuf::from("Z:/b/session_1/chain_01_b0");
        keep(&a, &SessionMeta::new("a", 60)).unwrap();
        keep(&b, &SessionMeta::new("b", 120)).unwrap();
        assert_eq!(read(&a).unwrap().capture_fps, 60);
        assert_eq!(read(&b).unwrap().capture_fps, 120);
    }

    /// A take rendered and deleted while its batch ran (#861) gets its
    /// settings written after the batch: they go into the kept record.
    #[test]
    fn writing_a_removed_block_s_settings_updates_its_kept_record() {
        let store = Scratch::new("take_record_store_write");
        use_store_for_test(store.path());
        let capture = Scratch::new("take_record_capture_write");
        let block = capture.join("session_1").join("dodstudio_chain_01_b0");
        keep(&block, &SessionMeta::new("", 0)).unwrap();
        super::super::take_meta::write(&block, &meta()).unwrap();
        assert_eq!(read(&block), Some(meta()));
        assert!(!block.exists(), "no folder made for it");
    }

    #[test]
    fn a_render_ending_after_its_folder_went_lands_in_the_kept_record() {
        use super::super::take_meta::{RenderAttempt, RenderOutcome};
        let store = Scratch::new("take_record_store_render");
        use_store_for_test(store.path());
        let capture = Scratch::new("take_record_capture_render");
        let block = capture.join("session_1").join("dodstudio_chain_01_b0");
        let take = block.join("take0000");
        let attempt = RenderAttempt {
            started_unix_ms: 5,
            stream: "all".to_string(),
            codec: "x264".to_string(),
            custom_codec_args: String::new(),
            fps: 120,
            outcome: RenderOutcome::Started,
            output_path: String::new(),
            output_size_bytes: None,
            stops_short: None,
            error: None,
            take: None,
            take_recorded_unix_ms: None,
        };
        keep(
            &block,
            &SessionMeta {
                renders: vec![attempt.clone()],
                ..meta()
            },
        )
        .unwrap();
        let ended = RenderAttempt {
            outcome: RenderOutcome::Finished,
            output_path: "D:/out.mp4".to_string(),
            output_size_bytes: Some(9),
            ..attempt
        };
        super::super::take_meta::record_render_end(&take, &ended).unwrap();
        let history = super::super::take_meta::read_history(&take);
        assert_eq!(history[0].outcome, RenderOutcome::Finished);
        assert!(!block.exists(), "no folder made for it");
    }

    /// A power cut after the flush but before the rename reached the disk
    /// leaves the whole record as a partial: it still reads, and the next
    /// keep replaces it.
    #[test]
    fn a_complete_partial_left_by_a_cut_rename_reads_as_the_record() {
        let store = Scratch::new("take_record_store_partial");
        use_store_for_test(store.path());
        let block = PathBuf::from("Z:/x/session_1/chain_01_b0");
        keep(&block, &meta()).unwrap();
        let record = record_path(&block).unwrap();
        std::fs::rename(&record, partial_path(&record)).unwrap();
        assert_eq!(read(&block), Some(meta()));
        keep(&block, &SessionMeta::new("s", 60)).unwrap();
        assert_eq!(read(&block).unwrap().capture_fps, 60);
        assert!(!partial_path(&record).exists());
    }

    #[test]
    fn half_a_partial_is_no_record() {
        let store = Scratch::new("take_record_store_half");
        use_store_for_test(store.path());
        let block = PathBuf::from("Z:/x/session_1/chain_01_b0");
        keep(&block, &meta()).unwrap();
        let record = record_path(&block).unwrap();
        let bytes = std::fs::read(&record).unwrap();
        std::fs::write(partial_path(&record), &bytes[..bytes.len() / 2]).unwrap();
        std::fs::remove_file(&record).unwrap();
        assert_eq!(read(&block), None);
    }

    /// The record open in another program without delete sharing: the
    /// rename fails, the old record stands and no partial is left behind.
    #[cfg(windows)]
    #[test]
    fn a_rename_that_fails_leaves_no_partial() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        let store = Scratch::new("take_record_store_rename_fails");
        use_store_for_test(store.path());
        let block = PathBuf::from("Z:/x/session_1/chain_01_b0");
        keep(&block, &meta()).unwrap();
        let record = record_path(&block).unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&record)
            .unwrap();
        assert!(keep(&block, &SessionMeta::new("s", 60)).is_err());
        drop(held);
        assert!(!partial_path(&record).exists());
        assert_eq!(read(&block), Some(meta()));
    }

    #[test]
    fn no_record_reads_as_none() {
        let store = Scratch::new("take_record_store_none");
        use_store_for_test(store.path());
        assert_eq!(read(Path::new("Z:/x/session_1/chain_01_b0")), None);
    }
}
