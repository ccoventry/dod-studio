//! Made-up crash dumps for the mask's tests: a real one holds its owner's
//! private details, so none is ever a fixture.

/// How a dump lists its memory.
#[derive(Clone, Copy)]
pub enum MemoryList {
    /// `MemoryListStream`, as a small dump does.
    Listed,
    /// `Memory64ListStream`, as a dump of all memory does.
    InARun,
}

/// A minidump holding only `memory`, each an address and its bytes, right
/// after one another in the file.
pub fn dump_of(memory: &[(u64, &[u8])], list: MemoryList) -> Vec<u8> {
    const HEADER_BYTES: u32 = 32;
    const DIRECTORY_BYTES: u32 = 12;
    let count = memory.len() as u32;
    let list_at = HEADER_BYTES + DIRECTORY_BYTES;
    let (stream, list_bytes) = match list {
        MemoryList::Listed => (5u32, 4 + 16 * count),
        MemoryList::InARun => (9u32, 16 + 16 * count),
    };
    let memory_at = list_at + list_bytes;
    let mut out = b"MDMP\x93\xA7\0\0".to_vec();
    for field in [1, HEADER_BYTES, 0, 0, 0, 0, stream, list_bytes, list_at] {
        out.extend(field.to_le_bytes());
    }
    match list {
        MemoryList::Listed => out.extend(count.to_le_bytes()),
        MemoryList::InARun => {
            out.extend(u64::from(count).to_le_bytes());
            out.extend(u64::from(memory_at).to_le_bytes());
        }
    }
    let mut offset = memory_at;
    for (address, bytes) in memory {
        let size = bytes.len() as u32;
        out.extend(address.to_le_bytes());
        match list {
            MemoryList::Listed => {
                out.extend(size.to_le_bytes());
                out.extend(offset.to_le_bytes());
            }
            MemoryList::InARun => out.extend(u64::from(size).to_le_bytes()),
        }
        offset += size;
    }
    for (_, bytes) in memory {
        out.extend_from_slice(bytes);
    }
    out
}
