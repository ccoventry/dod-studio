//! The app's text catalogs speak about players, recorders and users without a
//! gender ("the player", "they", "their recording"): women play DoD too (#2062,
//! CLAUDE.md "Comments & Docs"). This scans the catalogs (`studio/src/strings/`,
//! `studio/src/strings.js`, `native/src/messages.rs` and `native/src/messages/`,
//! `studio/src-tauri/src/messages.rs` and `studio/src-tauri/src/messages/`,
//! `hl-demo-auditor/src/messages.rs`) for the words he, his, him and himself,
//! and fails with `file:line` for each.
//!
//! Docs and code comments are not scanned: a doc quotes the game's own text and
//! source citations, which a word list cannot tell apart from a player, so
//! review reads those. A catalog line that quotes the game on purpose goes in
//! `ALLOWED` with the reason.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]
// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

mod source_tree;

use source_tree::{read, relative, tracked_files};

/// `(file, reason)` pairs whose hits are deliberate. Keep it short.
const ALLOWED: &[(&str, &str)] = &[];

const WORDS: [&str; 4] = ["he", "his", "him", "himself"];

/// Whether `rel` is one of the app's text catalogs.
fn is_catalog(rel: &str) -> bool {
    let catalog_file =
        rel.ends_with(".js") || (rel.ends_with(".rs") && !rel.ends_with("_tests.rs"));
    catalog_file
        && (rel.starts_with("studio/src/strings/")
            || rel.starts_with("native/src/messages/")
            || rel.starts_with("studio/src-tauri/src/messages/")
            || matches!(
                rel,
                "studio/src/strings.js"
                    | "native/src/messages.rs"
                    | "hl-demo-auditor/src/messages.rs"
                    | "studio/src-tauri/src/messages.rs"
            ))
}

/// Line numbers (1-based) of `text` that hold one of `WORDS` as a whole word.
fn find_hits(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            line.split(|c: char| !c.is_alphanumeric())
                .any(|w| WORDS.iter().any(|x| w.eq_ignore_ascii_case(x)))
        })
        .map(|(i, _)| i + 1)
        .collect()
}

#[test]
fn app_text_catalogs_name_no_gender() {
    let mut report = Vec::new();
    let mut seen = 0;
    for path in tracked_files() {
        let rel = relative(&path);
        if !is_catalog(&rel) || ALLOWED.iter().any(|(f, _)| *f == rel) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue; // deleted in the working tree
        };
        if std::str::from_utf8(&bytes).is_err() {
            continue;
        }
        seen += 1;
        for line in find_hits(&read(&path)) {
            report.push(format!("{rel}:{line}"));
        }
    }
    assert!(
        seen > 0,
        "no text catalog found: is_catalog's paths are stale"
    );
    assert!(
        report.is_empty(),
        "app text says he/his/him/himself (write \"they\", \"their\", \"them\" or \"the player\"; \
         quoted game text goes in ALLOWED with its reason):\n{}",
        report.join("\n")
    );
}

#[test]
fn finds_the_words_and_passes_real_text() {
    for bad in [
        "He ran",
        "the recorder and his demo",
        "show him",
        "he's here",
        "by himself.",
    ] {
        assert_eq!(find_hits(bad), vec![1], "{bad}");
    }
    for good in [
        "the player",
        "they lose their gun",
        "Hello",
        "hers",
        "the hero",
        "history",
    ] {
        assert!(find_hits(good).is_empty(), "{good}");
    }
}

#[test]
fn catalog_paths_are_recognised() {
    assert!(is_catalog("studio/src/strings/highlights.js"));
    assert!(is_catalog("native/src/messages.rs"));
    assert!(is_catalog("native/src/messages/bsp.rs"));
    assert!(is_catalog("hl-demo-auditor/src/messages.rs"));
    assert!(is_catalog("studio/src-tauri/src/messages/capture.rs"));
    assert!(!is_catalog("studio/src-tauri/src/messages_tests.rs"));
    assert!(!is_catalog("docs/goldsrc_xray.md"));
}
