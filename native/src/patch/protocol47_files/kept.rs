//! Telling a kept original from any other demo (#1553): after an in-place
//! convert, `<stem>_p47.dem` holds the same recording as `<stem>.dem` beside
//! it, in protocol 47. Folder scans (a project's, Rename Demos, Split Maps,
//! Damaged Demos, this tab's Find) leave it out, so each converted recording
//! is listed once, under its converted name.
//!
//! Told by contents, never by the name alone: the name must map back to a
//! partner beside it ([`partner_of_kept`]), and that partner's first 64 KB
//! and size must be exactly this file's converted
//! (`protocol47::with_protocol_swapped`). A protocol-47 demo that merely has
//! a `_p47` name, or one beside an unrelated `<stem>.dem`, is a demo like any
//! other.

use std::path::{Path, PathBuf};

use super::swap::{kept_name, partner_of_kept};
use crate::patch::protocol47::{is_protocol_47, with_protocol_swapped};
use crate::utils::demo_hasher::read_head;

/// The converted demo `kept` is the original of, when it is a kept original
/// (see the module doc). Reads the first 64 KB of both, and only for a
/// `_p47` name.
pub fn converted_partner(kept: &Path) -> Option<PathBuf> {
    let partner = partner_of_kept(kept)?;
    let (size, head) = read_head(kept)?;
    if !is_protocol_47(&head) {
        return None;
    }
    let converted = with_protocol_swapped(&head)?;
    let (partner_size, partner_head) = read_head(&partner)?;
    (partner_size == size && partner_head == converted).then_some(partner)
}

/// Whether `path` is a kept original beside its converted demo.
pub fn is_kept_original(path: &Path) -> bool {
    converted_partner(path).is_some()
}

/// How many of a demo's `_p47` names [`has_kept_original`] looks at.
const KEPT_NAMES_CHECKED: usize = 20;

/// Whether `demo` is the converted half of a kept pair: a kept original of
/// it sits beside it under one of its `_p47` names. Such a demo belongs to
/// that pair, so it is never adopted as another demo's twin (two copies of
/// one recording in a folder convert to the same bytes).
pub fn has_kept_original(demo: &Path) -> bool {
    !kept_originals_of(demo).is_empty()
}

/// The kept originals of `demo` beside it, under its `_p47` names: what
/// Rename Demos renames with it, so the pair stays a pair.
pub fn kept_originals_of(demo: &Path) -> Vec<PathBuf> {
    (1..=KEPT_NAMES_CHECKED)
        .filter_map(|n| kept_name(demo, n))
        .filter(|kept| kept.is_file() && converted_partner(kept).is_some())
        .collect()
}

/// `paths` without the kept originals in it, and which were left out.
pub fn without_kept_originals(paths: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    paths.into_iter().partition(|p| !is_kept_original(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::protocol47::tests_support::as_protocol_47;
    use crate::test_support::Scratch;

    fn recording(n: u8) -> Vec<u8> {
        let mut bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        ))
        .unwrap();
        let last = bytes.len() - 1;
        bytes[last] = n;
        bytes
    }

    #[test]
    fn a_kept_original_is_told_by_its_partner_holding_the_same_recording() {
        let dir = Scratch::new("p47_kept_partner");
        std::fs::write(dir.join("a.dem"), recording(1)).unwrap();
        std::fs::write(dir.join("a_p47.dem"), as_protocol_47(&recording(1))).unwrap();
        assert_eq!(
            converted_partner(&dir.join("a_p47.dem")),
            Some(dir.join("a.dem"))
        );
        // Beside an unrelated protocol-48 demo of the same name: no.
        std::fs::write(dir.join("b.dem"), recording(2)).unwrap();
        let mut other = recording(2);
        other[2000] ^= 1;
        std::fs::write(dir.join("b_p47.dem"), as_protocol_47(&other)).unwrap();
        assert!(!is_kept_original(&dir.join("b_p47.dem")));
        // No partner, or not a `_p47` name: no.
        std::fs::write(dir.join("c_p47.dem"), as_protocol_47(&recording(3))).unwrap();
        assert!(!is_kept_original(&dir.join("c_p47.dem")));
        assert!(!is_kept_original(&dir.join("a.dem")));
        assert!(has_kept_original(&dir.join("a.dem")));
        assert!(!has_kept_original(&dir.join("b.dem")));
        let (kept, left) = without_kept_originals(vec![
            dir.join("a.dem"),
            dir.join("a_p47.dem"),
            dir.join("b_p47.dem"),
        ]);
        assert_eq!(kept, vec![dir.join("a.dem"), dir.join("b_p47.dem")]);
        assert_eq!(left, vec![dir.join("a_p47.dem")]);
    }
}
