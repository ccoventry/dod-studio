//! Where the pieces of memory in a crash dump lie in the file.
//!
//! A dump holds many separate pieces of the program's memory, one right
//! after the other. A string cut off where a piece ends must not be read on
//! into the next one, or a mask would reach into memory that has nothing to
//! do with it, or into the dump's own tables.

use std::collections::BTreeSet;
use std::ops::Range;

/// What a dump starts with.
const SIGNATURE: &[u8] = b"MDMP";
/// `MINIDUMP_HEADER`: where the number of streams and the offset of their
/// directory are.
const STREAM_COUNT_AT: usize = 8;
const DIRECTORY_OFFSET_AT: usize = 12;
/// `MINIDUMP_DIRECTORY`: a stream's type, size and offset.
const DIRECTORY_ENTRY_BYTES: usize = 12;
/// `MemoryListStream`: pieces with an offset each.
const MEMORY_LIST: u32 = 5;
/// `Memory64ListStream` (a dump of all memory): pieces in one run.
const MEMORY64_LIST: u32 = 9;
/// `MINIDUMP_MEMORY_DESCRIPTOR` and `MINIDUMP_MEMORY_DESCRIPTOR64`.
const DESCRIPTOR_BYTES: usize = 16;

/// What a piece of the file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PieceKind {
    /// A piece of the program's memory, which can start in the middle of
    /// anything.
    Memory,
    /// The dump's own tables and strings (threads, modules), whose numbers a
    /// debugger needs.
    Tables,
    /// The whole of a file that lists no memory: it can be either.
    Unknown,
}

/// A piece of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FilePiece {
    pub(super) range: Range<usize>,
    pub(super) kind: PieceKind,
}

/// A piece of memory: its address in the program and its place in the file.
struct Piece {
    address: u64,
    file: Range<usize>,
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let field = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(field.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let field = bytes.get(at..at.checked_add(8)?)?;
    Some(u64::from_le_bytes(field.try_into().ok()?))
}

/// A piece's place in the file, cut at the end of a file that was cut short.
fn file_range(bytes: &[u8], offset: u64, size: u64) -> Option<Range<usize>> {
    let start = usize::try_from(offset).ok().filter(|&s| s < bytes.len())?;
    let end = offset
        .checked_add(size)
        .and_then(|e| usize::try_from(e).ok())
        .map_or(bytes.len(), |e| e.min(bytes.len()));
    (end > start).then_some(start..end)
}

/// The pieces a `MemoryListStream` at `at` lists.
fn listed_pieces(bytes: &[u8], at: usize) -> Vec<Piece> {
    let count = u32_at(bytes, at).unwrap_or(0) as usize;
    (0..count)
        .map_while(|i| {
            let entry = at + 4 + i * DESCRIPTOR_BYTES;
            Some((
                u64_at(bytes, entry)?,
                u32_at(bytes, entry + 8)?,
                u32_at(bytes, entry + 12)?,
            ))
        })
        .filter_map(|(address, size, offset)| {
            let file = file_range(bytes, u64::from(offset), u64::from(size))?;
            Some(Piece { address, file })
        })
        .collect()
}

/// The pieces a `Memory64ListStream` at `at` lists: they follow one another
/// from one offset on.
fn pieces_in_a_run(bytes: &[u8], at: usize) -> Vec<Piece> {
    let count = u64_at(bytes, at)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let Some(mut offset) = u64_at(bytes, at + 8) else {
        return Vec::new();
    };
    (0..count)
        .map_while(|i| {
            let entry = at + 16 + i * DESCRIPTOR_BYTES;
            let (address, size) = (u64_at(bytes, entry)?, u64_at(bytes, entry + 8)?);
            // An empty one lies nowhere, and the others still follow it.
            let piece = match size {
                0 => None,
                _ => Some(Piece {
                    address,
                    file: file_range(bytes, offset, size)?,
                }),
            };
            offset = offset.checked_add(size)?;
            Some(piece)
        })
        .flatten()
        .collect()
}

fn listed_memory(bytes: &[u8]) -> Vec<Piece> {
    if !bytes.starts_with(SIGNATURE) {
        return Vec::new();
    }
    let field = |at| u32_at(bytes, at).unwrap_or(0) as usize;
    let directory = field(DIRECTORY_OFFSET_AT);
    // Each once, however often a broken dump lists it.
    let streams: BTreeSet<(u32, usize)> = (0..field(STREAM_COUNT_AT))
        .map_while(|i| {
            let entry = directory + i * DIRECTORY_ENTRY_BYTES;
            Some((u32_at(bytes, entry)?, u32_at(bytes, entry + 8)? as usize))
        })
        .collect();
    streams
        .into_iter()
        .flat_map(|(stream, at)| match stream {
            MEMORY_LIST => listed_pieces(bytes, at),
            MEMORY64_LIST => pieces_in_a_run(bytes, at),
            _ => Vec::new(),
        })
        .collect()
}

/// The pieces of memory in the file's order. Two that also follow one another
/// in the program are one; one that starts inside another (a broken dump)
/// splits it there.
fn joined_memory(bytes: &[u8]) -> Vec<Range<usize>> {
    let mut listed = listed_memory(bytes);
    listed.sort_by_key(|p| p.file.start);
    let mut joined: Vec<Range<usize>> = Vec::new();
    let mut next_address = None;
    for piece in listed {
        let mut file = piece.file;
        next_address = match (joined.last_mut(), next_address) {
            (Some(last), Some(next)) if last.end == file.start && next == piece.address => {
                last.end = file.end;
                piece.address.checked_add(file.len() as u64)
            }
            (last, _) => {
                let mut after = piece.address.checked_add(file.len() as u64);
                if let Some(last) = last.filter(|last| last.end > file.start) {
                    if last.end > file.end {
                        file.end = last.end;
                        after = None;
                    }
                    last.end = file.start;
                }
                joined.push(file);
                after
            }
        };
    }
    joined
}

/// The whole file in order, split where a piece of memory starts or ends. A
/// file that isn't a dump is one piece.
pub(super) fn pieces(bytes: &[u8]) -> Vec<FilePiece> {
    let memory = joined_memory(bytes);
    if memory.is_empty() {
        return vec![whole(bytes)];
    }
    let mut out = Vec::new();
    let mut at = 0;
    let end = bytes.len()..bytes.len();
    for range in memory.into_iter().chain([end]) {
        out.push(FilePiece {
            range: at..range.start,
            kind: PieceKind::Tables,
        });
        at = range.end;
        out.push(FilePiece {
            range,
            kind: PieceKind::Memory,
        });
    }
    out.retain(|p| !p.range.is_empty());
    out
}

/// `bytes` as one piece of which nothing is known.
pub(super) fn whole(bytes: &[u8]) -> FilePiece {
    FilePiece {
        range: 0..bytes.len(),
        kind: PieceKind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem_report::mask::test_dump::{MemoryList, dump_of};

    #[test]
    fn a_dump_is_split_where_its_memory_is() {
        for list in [MemoryList::Listed, MemoryList::InARun] {
            let bytes = dump_of(&[(0x1000, b"first"), (0x9000, b"second")], list);
            let held: Vec<(&[u8], PieceKind)> = pieces(&bytes)
                .into_iter()
                .map(|p| (&bytes[p.range], p.kind))
                .collect();
            assert_eq!(held.len(), 3);
            assert_eq!(held[0].1, PieceKind::Tables);
            assert_eq!(
                held[1..],
                [
                    (b"first".as_slice(), PieceKind::Memory),
                    (b"second", PieceKind::Memory)
                ]
            );
        }
    }

    #[test]
    fn pieces_that_follow_one_another_in_the_program_are_one() {
        let bytes = dump_of(
            &[(0x1000, b"first"), (0x1005, b"second")],
            MemoryList::Listed,
        );
        assert_eq!(&bytes[pieces(&bytes)[1].range.clone()], b"firstsecond");
    }

    #[test]
    fn an_empty_piece_hides_none_after_it() {
        let bytes = dump_of(
            &[(0x1000, b"first"), (0x5000, b""), (0x9000, b"second")],
            MemoryList::InARun,
        );
        let held: Vec<(&[u8], PieceKind)> = pieces(&bytes)[1..]
            .iter()
            .map(|p| (&bytes[p.range.clone()], p.kind))
            .collect();
        assert_eq!(
            held,
            [
                (b"first".as_slice(), PieceKind::Memory),
                (b"second", PieceKind::Memory)
            ]
        );
    }

    #[test]
    fn a_piece_that_starts_inside_another_is_one_of_its_own() {
        let mut bytes = dump_of(
            &[(0x1000, b"first"), (0x9000, b"second")],
            MemoryList::Listed,
        );
        let first = pieces(&bytes)[1].range.start;
        // The second one's offset, the last field of its entry.
        let offset = u32::try_from(first + 2).unwrap();
        bytes[first - 4..first].copy_from_slice(&offset.to_le_bytes());
        let found: Vec<Range<usize>> = pieces(&bytes)[1..]
            .iter()
            .map(|p| p.range.clone())
            .collect();
        let end = bytes.len();
        assert_eq!(
            found,
            [first..first + 2, first + 2..first + 8, first + 8..end]
        );
    }

    #[test]
    fn a_piece_that_follows_the_inner_one_only_by_its_address_is_not_joined() {
        let mut bytes = dump_of(
            &[(0x1000, b"outer one"), (0x5000, b"in"), (0x5002, b"third")],
            MemoryList::Listed,
        );
        let outer = pieces(&bytes)[1].range.clone();
        // The offsets, the last field of an entry: the second piece lies
        // inside the first one, and the third right after it.
        for (at, offset) in [
            (outer.start - 20, outer.start + 2),
            (outer.start - 4, outer.end),
        ] {
            let offset = u32::try_from(offset).unwrap();
            bytes[at..at + 4].copy_from_slice(&offset.to_le_bytes());
        }
        assert!(pieces(&bytes).iter().any(|p| p.range.start == outer.end));
    }

    #[test]
    fn a_file_that_is_no_dump_is_one_piece() {
        for bytes in [b"no dump at all".as_slice(), b"MDMP"] {
            assert_eq!(pieces(bytes), [whole(bytes)]);
        }
    }

    #[test]
    fn tables_that_point_nowhere_split_nothing_and_never_panic() {
        let whole = dump_of(
            &[(0x1000, b"first"), (0x9000, b"second")],
            MemoryList::InARun,
        );
        for at in 4..whole.len() {
            let mut bytes = whole.clone();
            bytes[at] = 0xFF;
            let found = pieces(&bytes);
            assert_eq!(
                found.iter().map(|p| p.range.len()).sum::<usize>(),
                bytes.len()
            );
            pieces(&whole[..at]);
        }
    }
}
