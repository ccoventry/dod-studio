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

/// How a demo's file ends: a hash of its last `KEY_BYTES`, less any of them
/// the file key already covers. The key alone takes a copy damaged after its
/// first 64 KB, its size unchanged, for the demo itself (#1972).
///
/// Bytes that are all zeros are what a copy that stopped part way leaves, and
/// two that stopped at different points both end in them. So such a file's end
/// is instead the last `KEY_BYTES` it has before the zeros, and where they
/// begin.
///
/// Damage between the two is not seen; that takes a read of the whole file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoEnd {
    own: String,
    /// The end the recording has in the other protocol, when an in-place
    /// conversion (#1553) changes bytes there.
    other: Option<String>,
    /// For a file that ends in zeros.
    zeros: Option<EndZeros>,
}

/// The zeros a file ends in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EndZeros {
    /// Where they begin.
    from: u64,
    /// The hash of the zeros themselves: the text older projects saved for a
    /// file that ends in them.
    text: String,
}

impl DemoEnd {
    /// The end of the demo at `path`, or `None` when it can't be read. Reads
    /// at most 64 KB, or, of a file that ends in zeros, back through them.
    pub fn of(path: &Path) -> Option<Self> {
        let mut file = std::fs::File::open(path).ok()?;
        let size = file.metadata().ok()?.len();
        let end = read_end(&mut file, size)?;
        let swapped = crate::patch::protocol47::with_server_infos_swapped;
        if end.is_empty() || end.iter().any(|byte| *byte != 0) {
            return Some(Self {
                own: end_text(&end),
                other: swapped(&end).map(|other| end_text(&other)),
                zeros: None,
            });
        }
        let zeros_from = data_end(&mut file, size)?;
        let data = read_end(&mut file, zeros_from)?;
        let text = |mut data: Vec<u8>| {
            data.extend_from_slice(&zeros_from.to_le_bytes());
            end_text(&data)
        };
        Some(Self {
            other: swapped(&data).map(text),
            own: text(data),
            zeros: Some(EndZeros {
                from: zeros_from,
                text: end_text(&end),
            }),
        })
    }

    /// Where the zeros the file ends in begin, or `None` when it doesn't end
    /// in them: how much of the recording a copy that stopped part way has.
    pub fn zeros_from(&self) -> Option<u64> {
        self.zeros.as_ref().map(|zeros| zeros.from)
    }

    /// Its text, 16 hex digits, as saved in project files (`file_tail`).
    pub fn text(&self) -> &str {
        &self.own
    }

    /// Whether this may be the end saved as `text`, in either protocol. Older
    /// projects saved one text for every file that ends in zeros, so that one
    /// fits them all; [`DemoEnd::is_surely`] doesn't take it.
    pub fn is(&self, text: &str) -> bool {
        self.is_surely(text) || self.zeros.as_ref().is_some_and(|zeros| zeros.text == text)
    }

    /// Whether this is the end saved as `text`, in either protocol, and not
    /// just as full of zeros.
    pub fn is_surely(&self, text: &str) -> bool {
        self.own == text || self.other.as_deref() == Some(text)
    }
}

/// The key and the end of the demo at `path` as one text, for a name that
/// also tells a damaged copy from the demo. `None` when it can't be read.
pub fn key_and_end_text(path: &Path) -> Option<String> {
    let end = DemoEnd::of(path)?;
    Some(format!("{}-{}", demo_key_text(path)?, end.text()))
}

/// Whether the demo at `path` ends as `saved` says. Nothing saved (a project
/// from before #1972) is a yes, without a read. `None` when it can't be read.
pub fn ends_as(path: &Path, saved: Option<&str>) -> Option<bool> {
    match saved {
        None => Some(true),
        Some(text) => DemoEnd::of(path).map(|end| end.is(text)),
    }
}

fn end_text(end: &[u8]) -> String {
    format!("{:016x}", fnv1a_hash(end))
}

/// The last `KEY_BYTES` of `file`'s first `size` bytes, less what
/// [`read_head`] reads (nothing, then, of a file no longer than that), or
/// `None` when it can't be read.
/// Not `hl_demo_auditor`'s `tail_hash`, whose window overlaps the key's in a
/// file under 128 KB: a conversion changes bytes there, and an end holds only
/// what the key doesn't. The two hashes are never compared.
fn read_end(file: &mut std::fs::File, size: u64) -> Option<Vec<u8>> {
    let key_bytes = hl_demo_auditor::KEY_BYTES;
    let from = size.saturating_sub(key_bytes).max(key_bytes).min(size);
    read_between(file, from, size)
}

/// Where the zeros `file`, of `size` bytes, ends in begin: just past its last
/// byte that isn't one, or past what [`read_head`] reads when all the rest is
/// zeros. `None` when it can't be read.
fn data_end(file: &mut std::fs::File, size: u64) -> Option<u64> {
    const STEP_BYTES: u64 = 1024 * 1024;
    let first = hl_demo_auditor::KEY_BYTES.min(size);
    let mut to = size;
    while to > first {
        let from = to.saturating_sub(STEP_BYTES).max(first);
        let bytes = read_between(file, from, to)?;
        if let Some(last) = bytes.iter().rposition(|byte| *byte != 0) {
            return Some(from + last as u64 + 1);
        }
        to = from;
    }
    Some(first)
}

/// `file`'s bytes from `from` up to `to`, or `None` when it has fewer or can't
/// be read. `from` is never past `to`.
fn read_between(file: &mut std::fs::File, from: u64, to: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut bytes = vec![0; to.saturating_sub(from) as usize];
    file.seek(SeekFrom::Start(from)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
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

    /// The end is what the key leaves unread, 64 KB at most: a byte changed
    /// there is another end, one changed before it is not seen, and a file
    /// the key covers whole has the same (empty) end as any other such file.
    #[test]
    fn an_end_covers_the_last_64_kb_past_the_key() {
        let dir = crate::test_support::Scratch::new("demo_end");
        let path = dir.join("a.dem");
        let end_with = |len: usize, changed: Option<usize>| {
            let mut bytes: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
            if let Some(at) = changed {
                bytes[at] ^= 1;
            }
            std::fs::write(&path, &bytes).unwrap();
            DemoEnd::of(&path).unwrap()
        };
        const KB: usize = 1024;
        // (length, first byte the end covers)
        for (len, from) in [(100 * KB, 64 * KB), (300 * KB, 236 * KB)] {
            let whole = end_with(len, None);
            assert_eq!(whole.text().len(), 16);
            assert!(whole.is(whole.text()));
            for (changed, seen) in [(len - 1, true), (from, true), (from - 1, false)] {
                assert_eq!(
                    end_with(len, Some(changed)) != whole,
                    seen,
                    "{len} bytes, byte {changed} changed"
                );
            }
        }
        assert_eq!(end_with(10, None), end_with(64 * KB, Some(0)));
        assert_eq!(DemoEnd::of(&dir.join("gone.dem")), None);
    }

    /// Two copies of one demo that stopped at different points both end in
    /// zeros: not one file, though a project saved before the two were told
    /// apart has one text for both.
    #[test]
    fn copies_that_end_in_zeros_are_told_apart_by_where_the_zeros_begin() {
        let dir = crate::test_support::Scratch::new("demo_end_zeros");
        let end_with_zeros_from = |name: &str, from: usize| {
            let mut bytes: Vec<u8> = (0..3_000_000).map(|i| (i * 7 % 251 + 1) as u8).collect();
            bytes[from..].fill(0);
            std::fs::write(dir.join(name), &bytes).unwrap();
            DemoEnd::of(&dir.join(name)).unwrap()
        };
        let shorter = end_with_zeros_from("shorter.dem", 200_000);
        let fuller = end_with_zeros_from("fuller.dem", 2_900_000);
        assert_ne!(shorter.text(), fuller.text());
        assert_eq!(shorter, end_with_zeros_from("same.dem", 200_000));
        assert_eq!(shorter.zeros_from(), Some(200_000));
        assert_eq!(fuller.zeros_from(), Some(2_900_000));
        assert_eq!(
            end_with_zeros_from("whole.dem", 3_000_000).zeros_from(),
            None
        );
        // One with nothing past its first 64 KB.
        let key_bytes = hl_demo_auditor::KEY_BYTES as usize;
        let bare = end_with_zeros_from("bare.dem", key_bytes);
        assert_ne!(bare.text(), shorter.text());
        assert_eq!(bare, end_with_zeros_from("less.dem", key_bytes - 9));

        let saved_before = end_text(&vec![0; key_bytes]);
        assert!(shorter.is(&saved_before) && fuller.is(&saved_before));
        assert!(!shorter.is_surely(&saved_before));
        assert!(shorter.is_surely(shorter.text()) && !fuller.is(shorter.text()));
    }

    /// A demo that loaded a map just before its end has a server info there,
    /// which an in-place conversion changes: still the same end.
    #[test]
    fn an_end_with_a_server_info_is_the_same_in_either_protocol() {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        // A sign-on as the end: the fixture's first 64 KB hold its server info.
        let p48 = std::fs::read(fixture).unwrap();
        let p47 = crate::patch::protocol47::tests_support::as_protocol_47(&p48);
        let head = hl_demo_auditor::KEY_BYTES as usize;
        let dir = crate::test_support::Scratch::new("demo_end_swap");
        let end_of = |name: &str, demo: &[u8]| {
            let mut bytes = vec![0; head];
            bytes.extend_from_slice(&demo[crate::patch::DEMO_HEADER_SIZE..head]);
            std::fs::write(dir.join(name), &bytes).unwrap();
            DemoEnd::of(&dir.join(name)).unwrap()
        };
        let (end48, end47) = (end_of("48.dem", &p48), end_of("47.dem", &p47));
        assert_ne!(end48.text(), end47.text());
        assert!(end48.is(end47.text()));
        assert!(end47.is(end48.text()));
    }

    #[test]
    fn an_end_nobody_saved_is_never_another_one() {
        let gone = Path::new("no such demo.dem");
        assert_eq!(ends_as(gone, None), Some(true));
        assert_eq!(ends_as(gone, Some("0123456789abcdef")), None);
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
