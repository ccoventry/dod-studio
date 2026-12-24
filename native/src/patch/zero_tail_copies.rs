//! Copies of demos whose end is zeros, without the zeros (#2059).
//!
//! A copy that stopped after Windows gave the file its full size has zeros
//! where the recording should go on. The game reads them too, about one
//! packet a frame: 22 MB of them took minutes, in which a batch gave up on
//! the demo ("did not load in three minutes") and a seek was refused, where
//! the same file cut off at the zeros loaded in 5 s and played to the cut.
//! So the game plays a copy that ends there, and the original is never
//! touched.
//!
//! The copies live among the trimmed ones (`trimmed_copies::copies_root`),
//! which prunes and pins them, and through which a request from the game
//! finds the original again (`copy_origin`). The folder's name says it is one of
//! these ([`is_one`]) and holds where the
//! zeros start: two stopped copies of one demo share its size and its header,
//! which are the rest of the key.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::patch::copy_cache::{mark_used, needs_seed, seed_analysis};
use crate::patch::entity_counts::FileId;
use crate::patch::entity_trim::TrimError;
use crate::patch::le_bytes::le_i32;
use crate::patch::settled_demo::check_settled;
use crate::patch::trimmed_copies::{COPY_SUFFIX, Folders, NO_MAP_TAG, check_room, store_copy};

/// A demo that ends in fewer zeros than this plays as it is: the game is past
/// them in a moment. More than the zeros an empty frame has, which a whole
/// recording can end in.
const MIN_ZEROS: usize = 4096;

/// The copy of `demo` without the zeros it ends in, made now if there is none
/// yet, or `None` for a demo that doesn't end in zeros: only its last few
/// kilobytes are read then. `id` is its identity before anything was read.
/// Writes the copy and its analyzer cache entry, and logs a new copy.
pub(super) fn copy_without_zeros(
    folders: &Folders,
    demo: &Path,
    id: &FileId,
) -> Result<Option<(PathBuf, bool)>, TrimError> {
    let unreadable = |e: std::io::Error| TrimError::Unreadable(format!("{}: {e}", demo.display()));
    if !ends_in_zeros(demo).map_err(unreadable)? {
        return Ok(None);
    }
    let bytes = std::fs::read(demo).map_err(unreadable)?;
    check_settled(demo, id).map_err(TrimError::NotSettled)?;
    let Some(zeros_from) = zeros_from(&bytes) else {
        return Ok(None);
    };
    let Some(path) = copy_path(&folders.copies, demo, zeros_from) else {
        return Ok(None);
    };
    let is_there = std::fs::metadata(&path).is_ok_and(|m| m.len() == zeros_from as u64);
    if !is_there {
        check_room(&path, zeros_from as u64)
            .and_then(|()| store_copy(&path, &bytes[..zeros_from], NO_MAP_TAG))
            .map_err(|e| TrimError::ZerosNotLeftOut(Box::new(e)))?;
    }
    crate::log_markdown(&crate::messages::trimmed_copies::zeros_left_out(
        demo.file_name().unwrap_or_default().to_string_lossy(),
        path.display(),
    ));
    if needs_seed(&folders.analyzer, demo, &path)
        && let Some((_, read)) = analysis::cache::load(&folders.analyzer, demo)
        // An entry from before #2059 says the demo is empty, or read nothing
        // of it: the copy doesn't take that over.
        && read.demo_info.damage.as_ref().is_some_and(|d| d.frame_index > 0)
    {
        let peak = read.demo_info.peak_packet_entities;
        seed_analysis(&folders.analyzer, demo, &path, peak);
    }
    mark_used(&path);
    Ok(Some((path, !is_there)))
}

/// What the folder of each of these copies starts with; the trimmed ones' start
/// with `v`.
const FOLDER_PREFIX: &str = "cut-";

/// Whether `copy`, which `prepare_playable` gave to play, is a demo without its
/// zeros and not a trimmed one: nothing of the recording is left out.
pub fn is_one(copy: &Path) -> bool {
    copy.parent()
        .and_then(Path::file_name)
        .is_some_and(|f| f.to_string_lossy().starts_with(FOLDER_PREFIX))
}

/// Where `demo`'s copy that ends at `zeros_from` goes under `root`.
fn copy_path(root: &Path, demo: &Path, zeros_from: usize) -> Option<PathBuf> {
    let key = crate::utils::demo_hasher::demo_key_text(demo)?;
    let stem = demo.file_stem()?.to_string_lossy();
    Some(
        root.join(format!("{FOLDER_PREFIX}{zeros_from}-{key}"))
            .join(format!("{stem}{COPY_SUFFIX}.dem")),
    )
}

/// Whether the last [`MIN_ZEROS`] bytes of `demo` are all zeros.
fn ends_in_zeros(demo: &Path) -> std::io::Result<bool> {
    let mut file = std::fs::File::open(demo)?;
    if file.metadata()?.len() < MIN_ZEROS as u64 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-(MIN_ZEROS as i64)))?;
    let mut tail = [0u8; MIN_ZEROS];
    file.read_exact(&mut tail)?;
    Ok(tail.iter().all(|&b| b == 0))
}

/// Where the zeros a stopped copy ends in start in the demo `bytes`. A file
/// that also ends before its directory (one that grew in steps while it was
/// copied) has no directory to go by, as a recording that never finished.
fn zeros_from(bytes: &[u8]) -> Option<usize> {
    let offset = le_i32(bytes, crate::patch::DIRECTORY_OFFSET_POS).ok()?;
    let offset = usize::try_from(offset).ok()?;
    let in_file = if offset < bytes.len() { offset } else { 0 };
    dem::demo_parser::zeros_from_a_stopped_copy(bytes, in_file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// The CI fixture, its bytes from `stopped` on zeros.
    fn stopped_at(dir: &Scratch, stopped: usize) -> (PathBuf, Vec<u8>) {
        let mut bytes = crate::test_support::ci_fixture().to_vec();
        bytes[stopped..].fill(0);
        let demo = dir.join("a.dem");
        std::fs::write(&demo, &bytes).unwrap();
        (demo, bytes)
    }

    fn folders(dir: &Scratch) -> Folders {
        Folders {
            copies: dir.join("copies"),
            counts: crate::patch::entity_counts::EntityCounts::at(&dir.join("counts")),
            analyzer: dir.join("cache"),
        }
    }

    fn copy_of(folders: &Folders, demo: &Path) -> Option<(PathBuf, bool)> {
        let id = FileId::of(demo).unwrap();
        copy_without_zeros(folders, demo, &id).unwrap()
    }

    #[test]
    fn a_stopped_copy_plays_from_a_copy_that_ends_at_its_zeros() {
        let dir = Scratch::new("zero_tail_made");
        let folders = folders(&dir);
        let (demo, bytes) = stopped_at(&dir, 5_000_000);
        let zeros_from = zeros_from(&bytes).unwrap();
        assert!((4_999_900..=5_000_000).contains(&zeros_from));
        let (copy, made) = copy_of(&folders, &demo).unwrap();
        assert!(made && is_one(&copy));
        assert_eq!(std::fs::read(&copy).unwrap(), bytes[..zeros_from]);
        assert_eq!(std::fs::read(&demo).unwrap(), bytes, "never touched");
        assert_eq!(copy_of(&folders, &demo), Some((copy, false)));
    }

    #[test]
    fn two_copies_of_one_demo_that_stopped_apart_get_a_copy_each() {
        let dir = Scratch::new("zero_tail_two");
        let folders = folders(&dir);
        let (demo, _) = stopped_at(&dir, 5_000_000);
        let (first, _) = copy_of(&folders, &demo).unwrap();
        let (demo, _) = stopped_at(&dir, 6_000_000);
        let (second, made) = copy_of(&folders, &demo).unwrap();
        assert!(made);
        assert_ne!(first, second);
    }

    #[test]
    fn a_whole_demo_and_one_simply_cut_off_need_no_copy() {
        let dir = Scratch::new("zero_tail_none");
        let folders = folders(&dir);
        let whole = crate::test_support::ci_fixture();
        let demo = dir.join("a.dem");
        for bytes in [&whole[..], &whole[..5_000_000], &whole[..600]] {
            std::fs::write(&demo, bytes).unwrap();
            assert_eq!(copy_of(&folders, &demo), None);
        }
        assert!(!folders.copies.exists());
    }

    #[test]
    fn a_stopped_copy_that_is_shorter_than_its_directory_offset_gets_one_too() {
        let dir = Scratch::new("zero_tail_short");
        let folders = folders(&dir);
        let (demo, bytes) = stopped_at(&dir, 5_000_000);
        std::fs::write(&demo, &bytes[..bytes.len() * 3 / 4]).unwrap();
        let (copy, _) = copy_of(&folders, &demo).unwrap();
        assert!(std::fs::metadata(copy).unwrap().len() <= 5_000_000);
    }

    /// The analyzer cache entry names the demo the copy was made from, which
    /// is how a request from the game finds it (`copy_origin`).
    #[test]
    fn the_copy_leads_back_to_its_demo() {
        let dir = Scratch::new("zero_tail_origin");
        let folders = folders(&dir);
        let (demo, _) = stopped_at(&dir, 5_000_000);
        let info = analysis::cache::FileInfo::of(&demo).unwrap();
        let read = analysis::cache::DemoRead::now(&demo, &info).unwrap();
        let mut analysis = analysis::Analysis::default();
        let store = |a: &_| analysis::cache::store(&folders.analyzer, &demo, &read, a).unwrap();
        store(&analysis);
        let (copy, _) = copy_of(&folders, &demo).unwrap();
        assert!(
            analysis::cache::load(&folders.analyzer, &copy).is_none(),
            "an entry that read nothing isn't taken over"
        );
        analysis.demo_info.damage = Some(analysis::DemoDamage {
            frame_index: 100,
            ..Default::default()
        });
        store(&analysis);
        copy_of(&folders, &demo).unwrap();
        let roots = crate::patch::copy_origin::CopyRoots {
            converted: dir.join("converted"),
            trimmed: folders.copies.clone(),
        };
        assert_eq!(
            crate::patch::copy_origin::origin(&roots, &folders.analyzer, &copy),
            Some(crate::shared::paths::without_dots(&demo))
        );
    }
}
