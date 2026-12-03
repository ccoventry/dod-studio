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

/// The folder under app data that holds the records.
const STORE_DIR: &str = "take_records";

/// One kept record: the folder it described, and what its file said.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
struct KeptRecord {
    /// The block folder as it was, so a lookup can check it found the right
    /// one (two paths could share a hash).
    block_folder: String,
    meta: SessionMeta,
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

/// The record kept for the take at `take_folder`, when its block folder is
/// gone and a record was kept. A folder that still exists describes itself,
/// so a folder put back by hand is never overruled by an old record.
pub fn read_for_take(take_folder: &Path) -> Option<SessionMeta> {
    let block = block_folder_of(take_folder)?;
    if block.exists() {
        return None;
    }
    read(block)
}

/// The record kept for `block_folder`, whether or not the folder exists.
pub fn read(block_folder: &Path) -> Option<SessionMeta> {
    let bytes = std::fs::read(record_path(block_folder)?).ok()?;
    let kept: KeptRecord = serde_json::from_slice(&bytes).ok()?;
    (path_key(Path::new(&kept.block_folder)) == path_key(block_folder)).then_some(kept.meta)
}

/// Keeps `meta` as the record of `block_folder`, replacing any earlier one.
pub fn keep(block_folder: &Path, meta: &SessionMeta) -> std::io::Result<()> {
    let path = record_path(block_folder).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the folder has no name to keep a record under",
        )
    })?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let kept = KeptRecord {
        block_folder: block_folder.to_string_lossy().into_owned(),
        meta: meta.clone(),
    };
    let json = serde_json::to_vec_pretty(&kept)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    // Written beside and renamed over, so a crash mid-write never leaves half
    // a record where a whole one was.
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, json)?;
    std::fs::rename(&partial, &path)
}

/// `<store>/<session>/<block>-<hash>.json`, or `None` for a path without a
/// block and session name.
fn record_path(block_folder: &Path) -> Option<PathBuf> {
    let block = block_folder.file_name()?.to_string_lossy().to_lowercase();
    let session = block_folder
        .parent()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "_".to_string());
    let hash = fnv1a64(path_key(block_folder).as_bytes());
    Some(
        store_dir()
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
fn store_dir() -> PathBuf {
    crate::shared::paths::get_appdata_dir().join(STORE_DIR)
}

/// Tests never touch the real app data: each test points the store at its
/// own scratch folder (`use_store_for_test`), and one that doesn't gets a
/// folder of this run's own.
#[cfg(test)]
fn store_dir() -> PathBuf {
    TEST_STORE.with(|s| s.borrow().clone()).unwrap_or_else(|| {
        std::env::temp_dir().join(format!("dod_{STORE_DIR}_{}", std::process::id()))
    })
}

#[cfg(test)]
thread_local! {
    static TEST_STORE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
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
    fn a_folder_that_exists_describes_itself() {
        let store = Scratch::new("take_record_store_exists");
        use_store_for_test(store.path());
        let capture = Scratch::new("take_record_capture_exists");
        let block = capture.join("session_1").join("dodstudio_chain_01_b0");
        keep(&block, &meta()).unwrap();
        std::fs::create_dir_all(&block).unwrap();
        assert_eq!(read_for_take(&block), None);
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
