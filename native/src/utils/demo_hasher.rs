//! The demo file key and its hash, from `hl-demo-auditor`, the one place they
//! are defined. Kept as a path for the callers that already use it.

use std::path::Path;

pub use hl_demo_auditor::{FileKey, fnv1a_hash};

/// `(size, hash)` of a demo's key; see [`hl_demo_auditor::FileKey`].
pub fn calculate_demo_key(path: &Path) -> Option<(u64, u64)> {
    hl_demo_auditor::get_file_key(path)
        .ok()
        .map(|key| (key.size, key.header_hash))
}

/// The key's text form, `<size>-<hash>`, as saved in project files.
pub fn demo_key_text(path: &Path) -> Option<String> {
    hl_demo_auditor::get_file_key(path)
        .ok()
        .map(|key| key.to_text())
}

/// `calculate_demo_key` for a demo whose start is already in memory: `head`
/// holds at least the file's first `KEY_BYTES` (or all of it), `size` is the
/// whole file's length.
pub fn demo_key_of_head(head: &[u8], size: u64) -> (u64, u64) {
    let prefix = &head[..head.len().min(hl_demo_auditor::KEY_BYTES as usize)];
    (size, fnv1a_hash(prefix))
}

/// A `(size, hash)` key as text, `<size>-<hash>`: the same text
/// `demo_key_text` gives for the file. Text rather than two numbers because it
/// round-trips through the frontend, and a JavaScript number loses a `u64`
/// hash's low bits.
pub fn key_text((size, header_hash): (u64, u64)) -> String {
    FileKey { size, header_hash }.to_text()
}

/// Whether the demo at `path` is still the recording a project saved the key
/// text `expected` of: its own key, or the key it has in the other protocol
/// (`patch::protocol47::with_protocol_swapped`), so a demo converted in place
/// from protocol 47 (#1553), or put back by Undo, is not taken for another
/// file. `None` when it can't be read. Reads the first 64 KB.
pub fn is_same_recording(path: &Path, expected: &str) -> Option<bool> {
    let (size, head) = read_head(path)?;
    Some(head_is_recording(&head, size, expected))
}

/// The key texts one recording can be saved under: its file's own, and the one
/// it has in the other protocol when it has one (see [`is_same_recording`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingKeys {
    own: String,
    other: Option<String>,
}

impl RecordingKeys {
    /// Whether `key` is this recording's, in either protocol.
    pub fn are_of(&self, key: &str) -> bool {
        self.texts().any(|text| text == key)
    }

    /// Both texts, or the one there is.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.own.as_str()).chain(self.other.as_deref())
    }

    /// One of the texts, the same whichever protocol the file is in.
    pub fn shared_name(&self) -> &str {
        match &self.other {
            Some(other) if *other < self.own => other,
            _ => &self.own,
        }
    }
}

/// The [`RecordingKeys`] of the demo at `path`, or `None` when it can't be
/// read. Reads the first 64 KB.
pub fn recording_keys(path: &Path) -> Option<RecordingKeys> {
    let (size, head) = read_head(path)?;
    Some(RecordingKeys {
        own: key_text(demo_key_of_head(&head, size)),
        other: crate::patch::protocol47::with_protocol_swapped(&head)
            .map(|other| key_text(demo_key_of_head(&other, size))),
    })
}

/// The key text the demo at `path` has in the other protocol, and its own:
/// `(other, own)`. After an in-place conversion (or its Undo) `other` is the
/// key the file had before, so what is saved under it can follow (#1553).
/// `None` when it can't be read or has no protocol to swap.
pub fn key_texts_both_protocols(path: &Path) -> Option<(String, String)> {
    let (size, head) = read_head(path)?;
    let other = crate::patch::protocol47::with_protocol_swapped(&head)?;
    Some((
        key_text(demo_key_of_head(&other, size)),
        key_text(demo_key_of_head(&head, size)),
    ))
}

/// `path`'s size and the first `KEY_BYTES` of it (all of it when shorter),
/// or `None` when it can't be read.
pub fn read_head(path: &Path) -> Option<(u64, Vec<u8>)> {
    use std::io::Read;
    let size = std::fs::metadata(path).ok()?.len();
    let mut head = vec![0; size.min(hl_demo_auditor::KEY_BYTES) as usize];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    Some((size, head))
}

/// [`is_same_recording`] for a demo's first bytes already in memory.
fn head_is_recording(head: &[u8], size: u64, expected: &str) -> bool {
    key_text(demo_key_of_head(head, size)) == expected
        || crate::patch::protocol47::with_protocol_swapped(head)
            .is_some_and(|other| key_text(demo_key_of_head(&other, size)) == expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixture's key matches the fixture, and its protocol-47 twin's key
    /// matches it too (and the other way round); an unrelated key does not.
    #[test]
    fn a_demo_in_the_other_protocol_is_the_same_recording() {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        let p48 = std::fs::read(fixture).unwrap();
        let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
        let size = p48.len() as u64;
        let key48 = key_text(demo_key_of_head(&p48, size));
        let key47 = key_text(demo_key_of_head(&p47, size));
        assert_ne!(key47, key48);
        let head = hl_demo_auditor::KEY_BYTES as usize;
        assert!(head_is_recording(&p48[..head], size, &key48));
        assert!(head_is_recording(&p48[..head], size, &key47));
        assert!(head_is_recording(&p47[..head], size, &key48));
        assert!(!head_is_recording(&p48[..head], size + 1, &key47));
        assert!(!head_is_recording(&p48[..head], size, "1-00"));

        let dir = std::env::temp_dir().join(format!("demo_key_swap_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("converted.dem");
        std::fs::write(&path, &p48).unwrap();
        assert_eq!(is_same_recording(&path, &key47), Some(true));
        assert_eq!(
            key_texts_both_protocols(&path),
            Some((key47.clone(), key48.clone()))
        );
        assert_eq!(is_same_recording(&dir.join("gone.dem"), &key47), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_in_memory_key_matches_the_on_disk_one() {
        let dir = std::env::temp_dir().join(format!("demo_key_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for len in [10usize, 70_000] {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
            let path = dir.join(format!("{}.dem", len));
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(
                calculate_demo_key(&path),
                Some(demo_key_of_head(&bytes, bytes.len() as u64))
            );
            assert_eq!(
                demo_key_text(&path),
                Some(key_text(demo_key_of_head(&bytes, bytes.len() as u64)))
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_survives_as_text() {
        assert_eq!(key_text((123, 0xff)), "123-00000000000000ff");
    }
}
