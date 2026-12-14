//! Whether a demo has lost its directory (#1983). The game writes the
//! directory last, when the recording stops, so a file cut off before its end
//! (an interrupted copy, a game that crashed while recording) has none: its
//! header points past the end of the file, or at 0. `playdemo` then refuses
//! the whole file ("Error: Corrupt demo file.") and `viewdemo` loads no
//! packet of it, however much of the recording is there
//! (`docs/goldsrc_hw_dll_survey.md` section 14.2). A repair writes a new
//! directory after the last whole frame, which is all such a file needs.
//!
//! The directory reads when `goldsrc-hooks`' `demo_file::read_directory`
//! would read it: a directory offset inside the file, an entry count the game
//! takes (1 to 1024), and every entry inside the file. Only the header and the
//! directory are read, so a caller with a file reads a few hundred bytes, not
//! the demo. A file without a demo's header is not a demo, and has lost
//! nothing.

use super::frame_walk::{DEMO_HEADER_SIZE, DIRECTORY_OFFSET_POS};

/// The magic every demo file starts with.
const MAGIC: &[u8; 6] = b"HLDEMO";
/// One directory entry's size on disk.
const ENTRY_SIZE: u64 = 92;
/// More entries than this is not a directory (`goldsrc-hooks`' limit).
const MAX_ENTRIES: u32 = 1024;

/// Whether the demo in `bytes` has a demo's header and a directory that
/// doesn't read.
pub fn lost_directory(bytes: &[u8]) -> bool {
    lost_directory_with(bytes.len() as u64, &mut |at, buf| {
        let Ok(start) = usize::try_from(at) else {
            return false;
        };
        match bytes.get(start..start + buf.len()) {
            Some(src) => {
                buf.copy_from_slice(src);
                true
            }
            None => false,
        }
    })
}

/// [`lost_directory`] for a file of `file_len` bytes that `read_at(offset,
/// buf)` fills `buf` from, answering false when it can't.
pub fn lost_directory_with(file_len: u64, read_at: &mut dyn FnMut(u64, &mut [u8]) -> bool) -> bool {
    let mut header = [0u8; DEMO_HEADER_SIZE];
    if file_len < DEMO_HEADER_SIZE as u64
        || !read_at(0, &mut header)
        || &header[..MAGIC.len()] != MAGIC
    {
        return false;
    }
    let offset = u32::from_le_bytes(
        header[DIRECTORY_OFFSET_POS..DIRECTORY_OFFSET_POS + 4]
            .try_into()
            .unwrap_or_default(),
    ) as u64;
    if offset < DEMO_HEADER_SIZE as u64 || offset + 4 > file_len {
        return true;
    }
    let mut count = [0u8; 4];
    if !read_at(offset, &mut count) {
        return true;
    }
    let count = u32::from_le_bytes(count);
    !(1..=MAX_ENTRIES).contains(&count) || offset + 4 + count as u64 * ENTRY_SIZE > file_len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_demo_keeps_its_directory() {
        assert!(!lost_directory(&crate::tests_fixture::fixture()));
    }

    #[test]
    fn a_demo_cut_off_before_its_end_has_lost_its_directory() {
        let whole = crate::tests_fixture::fixture();
        assert!(lost_directory(&whole[..whole.len() / 2]));
        // Cut inside the directory itself: its offset is in the file, its
        // entries are not.
        assert!(lost_directory(&whole[..whole.len() - 10]));
    }

    #[test]
    fn an_unfinalised_demos_zero_offset_is_a_lost_directory() {
        let mut bytes = crate::tests_fixture::fixture();
        bytes[DIRECTORY_OFFSET_POS..DIRECTORY_OFFSET_POS + 4].fill(0);
        assert!(lost_directory(&bytes));
    }

    #[test]
    fn a_count_the_game_refuses_is_a_lost_directory() {
        let mut bytes = crate::tests_fixture::fixture();
        let offset =
            u32::from_le_bytes(bytes[DIRECTORY_OFFSET_POS..][..4].try_into().unwrap()) as usize;
        bytes[offset..offset + 4].copy_from_slice(&0u32.to_le_bytes());
        assert!(lost_directory(&bytes));
        bytes[offset..offset + 4].copy_from_slice(&(MAX_ENTRIES + 1).to_le_bytes());
        assert!(lost_directory(&bytes));
    }

    #[test]
    fn a_file_that_is_not_a_demo_has_lost_nothing() {
        assert!(!lost_directory(&[0xEE; 4096]));
        assert!(!lost_directory(b"HLDEMO"));
    }
}
