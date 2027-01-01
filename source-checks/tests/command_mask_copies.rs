//! The rule that hides a password command's value in a log or a take's record
//! (#1955, #2450) lives in two copies, `goldsrc-hooks/src/command_mask.rs` for
//! the hook log and `native/src/game_config/command_mask.rs` for the activity
//! log and the records, since the hook DLL builds for 32-bit Windows on its
//! own. Both are tested on `test-fixtures/secret_command_lines.txt`, but that
//! list checks outputs, so a later fix made in one copy only (a new quoting rule, say) would pass
//! both crates' tests unless a line covers it. This check keeps the code the
//! same: from each file's `use std::borrow::Cow;` on, the two copies must
//! match line for line, the fixture's relative `include_str!` path aside.
//! Above that line each copy has its own module docs and its own import of
//! `is_secret_name`.

mod source_tree;

use source_tree::{read, workspace_root};

const COPIES: [&str; 2] = [
    "goldsrc-hooks/src/command_mask.rs",
    "native/src/game_config/command_mask.rs",
];

/// Where the shared code starts in each copy.
const SHARED_FROM: &str = "use std::borrow::Cow;";

/// The shared part of a copy: its lines from [`SHARED_FROM`] on, with the
/// `../` steps of an `include_str!` path dropped (each copy sits at its own
/// depth below the fixture). None when the copy has no such line.
fn shared_lines(src: &str) -> Option<Vec<String>> {
    let start = src.find(SHARED_FROM)?;
    Some(
        src[start..]
            .lines()
            .map(|line| match line.split_once("include_str!(\"") {
                Some((before, path)) => {
                    format!("{before}include_str!(\"{}", path.trim_start_matches("../"))
                }
                None => line.to_string(),
            })
            .collect(),
    )
}

/// The first line (1-based, counted from [`SHARED_FROM`]) where the shared
/// parts of `a` and `b` differ, with each side's text ("(none)" past a
/// copy's end); None when they match.
fn first_difference(a: &str, b: &str) -> Option<(usize, String, String)> {
    let (Some(a), Some(b)) = (shared_lines(a), shared_lines(b)) else {
        return Some((0, format!("no `{SHARED_FROM}` line"), String::new()));
    };
    let none = || "(none)".to_string();
    (0..a.len().max(b.len())).find_map(|i| {
        let (x, y) = (a.get(i).cloned(), b.get(i).cloned());
        (x != y).then(|| (i + 1, x.unwrap_or_else(none), y.unwrap_or_else(none)))
    })
}

#[test]
fn the_two_command_mask_copies_hold_the_same_code() {
    let root = workspace_root();
    let [hook, native] = COPIES.map(|rel| read(&root.join(rel)));
    if let Some((line, a, b)) = first_difference(&hook, &native) {
        panic!(
            "{} and {} differ at line {line} after `{SHARED_FROM}`:\n  {a}\n  {b}\n\
             Make the same change in both copies (#1955).",
            COPIES[0], COPIES[1]
        );
    }
}

/// The comparison catches a one-character change to either copy, in the
/// code or in a test, and is not fooled by the fixture's path.
#[test]
fn a_one_character_change_to_one_copy_is_caught() {
    let root = workspace_root();
    let [hook, native] = COPIES.map(|rel| read(&root.join(rel)));
    let start = hook.find(SHARED_FROM).expect("the shared part");
    let letters: Vec<usize> = (start..hook.len())
        .filter(|&i| hook.as_bytes()[i].is_ascii_alphanumeric())
        .collect();
    assert!(letters.len() > 100, "{} letters", letters.len());
    // The `use` line itself, the middle of the code, and the last test.
    for at in [
        letters[0],
        letters[letters.len() / 2],
        letters[letters.len() - 1],
    ] {
        let mut edited = hook.clone();
        let was = edited.as_bytes()[at];
        edited.replace_range(at..=at, if was == b'x' { "y" } else { "x" });
        assert!(
            first_difference(&edited, &native).is_some(),
            "an edit at byte {at}"
        );
        assert!(
            first_difference(&native, &edited).is_some(),
            "an edit at byte {at}"
        );
    }
    let moved = native.replace("../../../test-fixtures/", "../test-fixtures/");
    assert_eq!(first_difference(&hook, &moved), None);
}
