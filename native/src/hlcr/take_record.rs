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

/// One kept record: the folder it described, and what its file said.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
struct KeptRecord {
    /// The block folder as it was, so a lookup can check it found the right
    /// one (two paths could share a hash).
    block_folder: String,
    meta: SessionMeta,
    /// The take file exactly as it was when Tidy Take Folders removed its
    /// folder (`take_tidy`, #1527): fields a newer build wrote that this one
    /// doesn't know survive in it. Carried forward by later `keep`s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original: Option<serde_json::Value>,
}

/// The block folder a take folder belongs to: HLAE's nested `take0000`'s
/// parent, or the folder itself. The same rule as `paths::take_key`.
pub fn block_folder_of(take_folder: &Path) -> Option<&Path> {
    let is_take_number_folder = take_folder
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("take"));
    if is_take_number_folder {
        take_folder.parent()
    } else {
        Some(take_folder)
    }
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

/// Whether the take folder or its block folder holds a `dodstudio_take.json`.
pub fn holds_take_file(take_folder: &Path) -> bool {
    let block = block_folder_of(take_folder).unwrap_or(take_folder);
    [take_folder, block]
        .iter()
        .any(|dir| dir.join(super::take_meta::TAKE_FILE).exists())
}

/// Whether two paths name the same folder, spelled as records key them
/// (either slash, any case, no trailing slash).
pub fn same_folder(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// The record kept for `block_folder`, whether or not the folder exists.
pub fn read(block_folder: &Path) -> Option<SessionMeta> {
    read_kept(block_folder).map(|kept| kept.meta)
}

/// The take file as it was when its folder was tidied, when the record holds
/// one (`keep_file`).
pub fn read_original(block_folder: &Path) -> Option<serde_json::Value> {
    read_kept(block_folder).and_then(|kept| kept.original)
}

fn read_kept(block_folder: &Path) -> Option<KeptRecord> {
    #[cfg(test)]
    if BREAK_READ.with(std::cell::Cell::get) {
        return None;
    }
    let bytes = std::fs::read(record_path(block_folder)?).ok()?;
    let kept: KeptRecord = serde_json::from_slice(&bytes).ok()?;
    (path_key(Path::new(&kept.block_folder)) == path_key(block_folder)).then_some(kept)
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
    use std::io::Write;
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
    // Written beside and renamed over, so a crash mid-write never leaves half
    // a record where a whole one was. Flushed to the disk before the rename:
    // a caller may delete the only other copy straight after (#1527), and a
    // rename can reach the disk before the data does.
    let partial = path.with_extension("json.partial");
    let mut file = std::fs::File::create(&partial)?;
    file.write_all(&json)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&partial, &path)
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
    let hash = fnv1a64(path_key(block_folder).as_bytes());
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

fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes
        .iter()
        .fold(OFFSET, |hash, &b| (hash ^ u64::from(b)).wrapping_mul(PRIME))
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
}

/// Makes every read on this test thread find no record, so a test can show
/// what a record that doesn't read back stops.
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
            error: None,
        };
        keep(
            &block,
            &SessionMeta {
                renders: vec![attempt],
                ..meta()
            },
        )
        .unwrap();
        super::super::take_meta::record_render_end(
            &take,
            5,
            "all",
            RenderOutcome::Finished,
            "D:/out.mp4",
            Some(9),
            None,
        )
        .unwrap();
        let history = super::super::take_meta::read_history(&take);
        assert_eq!(history[0].outcome, RenderOutcome::Finished);
        assert!(!block.exists(), "no folder made for it");
    }

    #[test]
    fn no_record_reads_as_none() {
        let store = Scratch::new("take_record_store_none");
        use_store_for_test(store.path());
        assert_eq!(read(Path::new("Z:/x/session_1/chain_01_b0")), None);
    }
}
