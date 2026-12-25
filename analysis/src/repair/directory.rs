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
//! would seek past the end of is as good as none. Only the header and the
//! directory are read, so a caller with a file reads a few hundred bytes, not
//! the demo. A file without a demo's header is not a demo, and has lost
//! nothing.

use dod::le::u32_at;

use super::frame_walk::{DEMO_HEADER_SIZE, DIRECTORY_OFFSET_POS};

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
    lost_directory_with::<()>(bytes.len() as u64, &mut |at, buf| {
        let start = usize::try_from(at).map_err(|_| ())?;
        let src = bytes.get(start..start + buf.len()).ok_or(())?;
        buf.copy_from_slice(src);
        Ok(())
    })
    .unwrap_or(false)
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
