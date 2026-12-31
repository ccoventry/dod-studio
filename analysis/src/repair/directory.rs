//! Whether a demo has lost its directory (#1983). The game writes the
//! directory last, when the recording stops, so a file cut off before its end
//! (an interrupted copy, a game that crashed while recording) has none: its
//! header points past the end of the file, or at 0. `playdemo` then refuses
//! the whole file ("Error: Corrupt demo file.") and `viewdemo` loads no
//! packet of it, however much of the recording is there
//! (`docs/goldsrc_hw_dll_survey.md` section 14.2). A repair writes a new
//! directory after the last whole frame, which is all such a file needs when
//! the frames before the cut read; a repair can still fail on other grounds
//! (`docs/goldsrc_demo_salvage.md`).
//!
//! The directory reads when `goldsrc-hooks`' `demo_file::read_directory`
//! would read it (a directory offset inside the file, an entry count the game
//! takes, 1 to 1024, and the whole table inside the file) and, past what the
//! hook checks, every entry's frames lie inside the file: an entry the game
//! would seek past the end of is as good as none. Only the header, the
//! directory and, of a demo that lost it, the file's last 94 KB are read, so a
//! caller with a file reads little of the demo. A file without a demo's header is not a demo, and has lost
//! nothing.

use dod::le::u32_at;

use super::frame_walk::{
    DEMO_HEADER_SIZE, DIRECTORY_OFFSET_POS, FRAME_HEADER_SIZE, NEXT_SECTION, frame_time,
};

/// The magic every demo file starts with.
const MAGIC: &[u8; 6] = b"HLDEMO";
/// One directory entry's size on disk.
const ENTRY_SIZE: usize = 92;
/// Where an entry keeps the offset of its frames, and their length.
const ENTRY_OFFSET_AT: usize = 84;
const ENTRY_LENGTH_AT: usize = 88;
/// More entries than this is not a directory: the parser's limit, and the
/// hook's.
const MAX_ENTRIES: u32 = dem::demo_parser::MAX_DIRECTORY_ENTRIES;

/// Whether the demo in `bytes` has a demo's header and a directory that
/// doesn't read.
pub fn lost_directory(bytes: &[u8]) -> bool {
    // Every read is checked against the file's length before it is made, so
    // none of these fails.
    lost_directory_with(bytes.len() as u64, &mut reader(bytes)).unwrap_or(false)
}

/// Whether the demo in `bytes` is a finished recording that lacks its end
/// ([`missing_end_with`]).
pub fn missing_end(bytes: &[u8]) -> bool {
    missing_end_with(bytes.len() as u64, &mut reader(bytes)).unwrap_or(false)
}

/// Fills a buffer from `bytes`, as the `read_at` of the checks here.
fn reader(bytes: &[u8]) -> impl FnMut(u64, &mut [u8]) -> Result<(), ()> {
    |at, buf| {
        let start = usize::try_from(at).map_err(|_| ())?;
        let src = bytes.get(start..start + buf.len()).ok_or(())?;
        buf.copy_from_slice(src);
        Ok(())
    }
}

/// Whether a file has lost its directory ([`lost_directory_with`], whose
/// arguments these are) and part of a recording that was finished: a fuller
/// file existed once, so a new copy or download of it can bring back what a
/// repair can't. The game writes the header's directory offset when the
/// recording stops and leaves 0 until then, so a crash while recording, with
/// nothing more to find anywhere, has none and is `false`. With one, the
/// frames ran up to it, and they are missing when the file ends before it or
/// has zeros there (a copy that stopped at full size, #2059): the last frame
/// is a section's end, whose header is never all zeros. A file with its
/// directory at its end is whole, and only the header's address of it is
/// damaged.
///
/// # Errors
/// The first error `read_at` returns.
pub fn missing_end_with<E>(
    file_len: u64,
    read_at: &mut dyn FnMut(u64, &mut [u8]) -> Result<(), E>,
) -> Result<bool, E> {
    if !lost_directory_with(file_len, read_at)? {
        return Ok(false);
    }
    let mut header = [0u8; DEMO_HEADER_SIZE];
    read_at(0, &mut header)?;
    let offset = u64::from(u32_at(&header, DIRECTORY_OFFSET_POS).unwrap_or_default());
    if offset < (DEMO_HEADER_SIZE + FRAME_HEADER_SIZE) as u64 {
        return Ok(false);
    }
    let tail_len = file_len.min(TAIL_BYTES as u64);
    let mut tail = vec![0u8; tail_len as usize];
    read_at(file_len - tail_len, &mut tail)?;
    if directory_in_tail(&tail, file_len - tail_len).is_some() {
        return Ok(false);
    }
    if offset > file_len {
        return Ok(true);
    }
    let mut last_frame = [0u8; FRAME_HEADER_SIZE];
    read_at(offset - FRAME_HEADER_SIZE as u64, &mut last_frame)?;
    Ok(last_frame == [0; FRAME_HEADER_SIZE])
}

/// [`lost_directory`] for a file of `file_len` bytes that `read_at(offset,
/// buf)` fills `buf` from. Only reads inside the file are asked for, so an
/// error from `read_at` is a failed read, which is passed on: it is no
/// answer either way.
///
/// # Errors
/// The first error `read_at` returns.
pub fn lost_directory_with<E>(
    file_len: u64,
    read_at: &mut dyn FnMut(u64, &mut [u8]) -> Result<(), E>,
) -> Result<bool, E> {
    if file_len < DEMO_HEADER_SIZE as u64 {
        return Ok(false);
    }
    let mut header = [0u8; DEMO_HEADER_SIZE];
    read_at(0, &mut header)?;
    if &header[..MAGIC.len()] != MAGIC {
        return Ok(false);
    }
    let offset = u64::from(u32_at(&header, DIRECTORY_OFFSET_POS).unwrap_or_default());
    if offset < DEMO_HEADER_SIZE as u64 || offset + 4 > file_len {
        return Ok(true);
    }
    let mut count = [0u8; 4];
    read_at(offset, &mut count)?;
    let count = u32::from_le_bytes(count);
    if !(1..=MAX_ENTRIES).contains(&count)
        || offset + 4 + u64::from(count) * ENTRY_SIZE as u64 > file_len
    {
        return Ok(true);
    }
    let mut table = vec![0u8; count as usize * ENTRY_SIZE];
    read_at(offset + 4, &mut table)?;
    Ok(!table
        .as_chunks::<ENTRY_SIZE>()
        .0
        .iter()
        .all(|entry| entry_inside(entry, file_len)))
}

/// The most bytes [`directory_in_tail`] looks at: the largest directory, and
/// the frame before it.
const TAIL_BYTES: usize = FRAME_HEADER_SIZE + 4 + MAX_ENTRIES as usize * ENTRY_SIZE;

/// Where the directory is in a demo whose header names another place for it:
/// at the end of the file, where the game writes it, right behind the frame
/// that closes the recording. `None` when no directory reads there.
pub(super) fn directory_at_end(bytes: &[u8]) -> Option<usize> {
    let tail_at = bytes.len().saturating_sub(TAIL_BYTES);
    directory_in_tail(&bytes[tail_at..], tail_at as u64).map(|at| at as usize)
}

/// [`directory_at_end`] of a file whose last bytes, from `tail_at` on, are
/// `tail`.
fn directory_in_tail(tail: &[u8], tail_at: u64) -> Option<u64> {
    (1..=MAX_ENTRIES as usize)
        .filter_map(|count| tail.len().checked_sub(4 + count * ENTRY_SIZE))
        .find(|&at| {
            let place = tail_at + at as u64;
            place >= (DEMO_HEADER_SIZE + FRAME_HEADER_SIZE) as u64
                && follows_a_section_end(tail, at)
                && u32_at(tail, at).is_some_and(|n| at + 4 + n as usize * ENTRY_SIZE == tail.len())
                && (tail[at + 4..].as_chunks::<ENTRY_SIZE>().0.iter())
                    .all(|entry| entry_inside(entry, place))
        })
        .map(|at| tail_at + at as u64)
}

/// Whether the frame that ends a directory entry is right before `at`, as it
/// is before the directory.
pub(super) fn follows_a_section_end(bytes: &[u8], at: usize) -> bool {
    at.checked_sub(FRAME_HEADER_SIZE)
        .filter(|&frame| bytes.get(frame) == Some(&NEXT_SECTION))
        .is_some_and(|frame| frame_time(bytes, frame).is_some())
}

/// `bytes` with the right address of its directory in its header, when that
/// address alone was damaged: the directory itself reads at the end of the
/// file.
pub(super) fn with_its_address(bytes: &[u8]) -> Option<Vec<u8>> {
    let at = directory_at_end(bytes).filter(|_| lost_directory(bytes))?;
    let mut fixed = bytes.to_vec();
    let address = u32::try_from(at).ok()?.to_le_bytes();
    fixed[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].copy_from_slice(&address);
    Some(fixed)
}

/// An entry of a demo's directory: its type (1 for a recording's playback),
/// where its frames start and how many bytes they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub type_: u32,
    pub start: usize,
    pub length: usize,
}

impl Entry {
    /// Whether it plays a recording: `appenddemo` can leave one that holds
    /// its closing frame alone.
    pub fn is_playback(&self) -> bool {
        self.type_ == 1 && self.length > FRAME_HEADER_SIZE
    }
}

/// The entries of the directory the header names, or of the one at the end of
/// the file when that doesn't read ([`lost_directory`]). None without either.
pub(super) fn entries(bytes: &[u8]) -> Vec<Entry> {
    let table = u32_at(bytes, DIRECTORY_OFFSET_POS)
        .filter(|_| bytes.starts_with(MAGIC) && !lost_directory(bytes))
        .map(|offset| offset as usize)
        .or_else(|| directory_at_end(bytes));
    let Some((table, count)) = table.and_then(|at| Some((at + 4, u32_at(bytes, at)? as usize)))
    else {
        return Vec::new();
    };
    (bytes[table..].as_chunks::<ENTRY_SIZE>().0.iter())
        .take(count)
        .filter_map(|entry| {
            Some(Entry {
                type_: u32_at(entry, 0)?,
                start: u32_at(entry, ENTRY_OFFSET_AT)? as usize,
                length: u32_at(entry, ENTRY_LENGTH_AT)? as usize,
            })
        })
        .collect()
}

/// Whether the frames a directory entry points at lie inside the file, after
/// the demo header.
fn entry_inside(entry: &[u8], file_len: u64) -> bool {
    match (
        u32_at(entry, ENTRY_OFFSET_AT),
        u32_at(entry, ENTRY_LENGTH_AT),
    ) {
        (Some(offset), Some(length)) => {
            u64::from(offset) >= DEMO_HEADER_SIZE as u64
                && u64::from(offset) + u64::from(length) <= file_len
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The directory's offset in `bytes`, from its header.
    fn directory_offset(bytes: &[u8]) -> usize {
        u32_at(bytes, DIRECTORY_OFFSET_POS).unwrap() as usize
    }

    #[test]
    fn a_whole_demo_keeps_its_directory() {
        assert!(!lost_directory(&crate::tests_fixture::fixture()));
    }

    #[test]
    fn a_demo_cut_off_before_its_end_has_lost_its_directory() {
        let whole = crate::tests_fixture::fixture();
        assert!(lost_directory(&whole[..whole.len() / 2]));
    }

    /// Cut inside the directory itself: its offset is in the file, its
    /// entries are not.
    #[test]
    fn a_demo_cut_inside_its_directory_has_lost_it() {
        let whole = crate::tests_fixture::fixture();
        assert!(lost_directory(&whole[..whole.len() - 10]));
    }

    #[test]
    fn an_unfinalised_demos_zero_offset_is_a_lost_directory() {
        let mut bytes = crate::tests_fixture::fixture();
        bytes[DIRECTORY_OFFSET_POS..DIRECTORY_OFFSET_POS + 4].fill(0);
        assert!(lost_directory(&bytes));
    }

    /// Offset 8 reads the demo protocol (5) as an entry count the game would
    /// take, so only the header's own bounds catch it.
    #[test]
    fn a_header_offset_inside_the_header_is_a_lost_directory() {
        let mut bytes = crate::tests_fixture::fixture();
        bytes[DIRECTORY_OFFSET_POS..DIRECTORY_OFFSET_POS + 4].copy_from_slice(&8u32.to_le_bytes());
        assert!(lost_directory(&bytes));
    }

    #[test]
    fn a_count_the_game_refuses_is_a_lost_directory() {
        let mut bytes = crate::tests_fixture::fixture();
        let offset = directory_offset(&bytes);
        bytes[offset..offset + 4].copy_from_slice(&0u32.to_le_bytes());
        assert!(lost_directory(&bytes));
        bytes[offset..offset + 4].copy_from_slice(&(MAX_ENTRIES + 1).to_le_bytes());
        assert!(lost_directory(&bytes));
    }

    #[test]
    fn a_directory_whose_entries_point_outside_the_file_is_lost() {
        let mut bytes = crate::tests_fixture::fixture();
        let entry = directory_offset(&bytes) + 4 + ENTRY_SIZE;
        bytes[entry + ENTRY_OFFSET_AT..][..4].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
        assert!(lost_directory(&bytes));
    }

    /// An interrupted copy, short or at full size: the whole demo was there.
    #[test]
    fn a_copy_of_a_finished_recording_that_stopped_is_missing_its_end() {
        let whole = crate::tests_fixture::fixture();
        for keep in [
            whole.len() / 3,
            whole.len() / 2,
            directory_offset(&whole) - 1,
        ] {
            assert!(missing_end(&whole[..keep]), "{keep}");
        }
        for keep in [whole.len() / 3, whole.len() / 2] {
            let mut padded = whole[..keep].to_vec();
            padded.resize(whole.len(), 0);
            assert!(missing_end(&padded), "{keep}");
        }
    }

    /// Every frame is there, only the directory isn't: nothing to bring back.
    #[test]
    fn a_demo_that_lost_only_its_directory_is_missing_no_end() {
        let whole = crate::tests_fixture::fixture();
        assert!(!missing_end(&whole));
        let offset = directory_offset(&whole);
        for keep in [offset, whole.len() - 10] {
            assert!(!missing_end(&whole[..keep]), "{keep}");
        }
        let mut zeros = whole.clone();
        zeros[offset..].fill(0);
        assert!(lost_directory(&zeros) && !missing_end(&zeros));
    }

    /// The game crashed while recording: no fuller file was ever written.
    #[test]
    fn a_recording_that_never_finished_is_missing_no_end() {
        let mut bytes = crate::tests_fixture::fixture();
        bytes[DIRECTORY_OFFSET_POS..DIRECTORY_OFFSET_POS + 4].fill(0);
        let half = bytes.len() / 2;
        assert!(!missing_end(&bytes[..half]));
        bytes[half..].fill(0);
        assert!(lost_directory(&bytes) && !missing_end(&bytes));
    }

    #[test]
    fn a_failed_read_is_no_answer() {
        let bytes = crate::tests_fixture::fixture();
        let mut reads = 0;
        let answer = lost_directory_with(bytes.len() as u64, &mut |at, buf| {
            reads += 1;
            if reads == 2 {
                return Err("the drive failed");
            }
            let at = at as usize;
            buf.copy_from_slice(&bytes[at..at + buf.len()]);
            Ok(())
        });
        assert_eq!(answer, Err("the drive failed"));
    }

    #[test]
    fn a_file_that_is_not_a_demo_has_lost_nothing() {
        assert!(!lost_directory(&[0xEE; 4096]));
        assert!(!lost_directory(b"HLDEMO"));
    }
}
