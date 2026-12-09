//! `goldsrc-hooks` asks "is a demo playing" in one place,
//! `engine::playing_demo` (#1932): about eleven private copies of the demo
//! API's `IsPlayingback` call had grown before it, each one a place a fix to
//! the check could be missed. Reads the sources as text, without comments
//! and strings, so it runs in the fast `Source checks` CI job.

mod source_tree;

use source_tree::{blank_comments_and_strings, read, relative, rust_files};

/// The files that may name the demo API's `is_playingback` slot: the table
/// that declares it and the one function that calls it.
const ALLOWED: &[&str] = &[
    "goldsrc-hooks/src/engine.rs",
    "goldsrc-hooks/src/engine/sdk.rs",
];

#[test]
fn only_engine_playing_demo_calls_is_playingback() {
    let offenders: Vec<String> = rust_files()
        .iter()
        .filter(|path| {
            let rel = relative(path);
            rel.starts_with("goldsrc-hooks/src/")
                && !ALLOWED.contains(&rel.as_str())
                && blank_comments_and_strings(&read(path)).contains("is_playingback")
        })
        .map(|path| relative(path))
        .collect();
    assert!(
        offenders.is_empty(),
        "call crate::engine::playing_demo() instead of the demo API's is_playingback in: {}",
        offenders.join(", ")
    );
}
