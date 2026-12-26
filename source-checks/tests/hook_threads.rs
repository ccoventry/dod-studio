//! `goldsrc-hooks` starts its threads with `std::thread::Builder::spawn`
//! (`crate::threads::spawn`), never `std::thread::spawn` or
//! `std::thread::scope` (#2168). `thread::spawn`, and `Scope::spawn` inside a
//! `thread::scope`, panic when Windows can't create the thread, and a panic in
//! the hook ends `hl.exe`; a 32-bit game low on address space (HD textures)
//! is where that happens. `Builder::spawn` (or `Builder::spawn_scoped`)
//! returns the error, which the caller logs. Test code may use either. Reads
//! the sources as text, without comments and strings, so it runs in the fast
//! `Source checks` CI job. A heuristic: it looks for the words
//! `thread::spawn(` and `thread::scope(`, so a bare `spawn(` after
//! `use std::thread::spawn` would slip by.

// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

mod source_tree;

use source_tree::{TEST_PLACES, non_test_code, read, relative, rust_files};

/// The calls whose thread start panics when Windows refuses it.
const CALLS: [&str; 2] = ["thread::spawn(", "thread::scope("];

/// The lines (1-based) of `rel`'s non-test code that call `thread::spawn` or
/// `thread::scope`. Only files under `goldsrc-hooks/src/` are judged.
fn spawns_in(rel: &str, src: &str) -> Vec<usize> {
    if !rel.starts_with("goldsrc-hooks/src/") {
        return Vec::new();
    }
    non_test_code(rel, src)
        .lines()
        .enumerate()
        .filter(|(_, line)| CALLS.iter().any(|call| line.contains(call)))
        .map(|(at, _)| at + 1)
        .collect()
}

#[test]
fn hook_threads_start_with_the_builder() {
    let offenders: Vec<String> = rust_files()
        .iter()
        .filter_map(|path| {
            let rel = relative(path);
            let lines = spawns_in(&rel, &read(path));
            (!lines.is_empty()).then(|| format!("{rel} ({} call(s))", lines.len()))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "start goldsrc-hooks threads with crate::threads::spawn (std::thread::Builder::spawn) \
         and log its error, not std::thread::spawn, and scoped ones with \
         Builder::spawn_scoped, not std::thread::scope; those panic and end the game when \
         Windows can't make the thread (#2168): {}\n(test code may use either in {TEST_PLACES})",
        offenders.join("; ")
    );
}

const X: &str = "goldsrc-hooks/src/x.rs";

#[test]
fn a_spawn_in_hook_code_is_found() {
    let src = "fn a() {\n    std::thread::spawn(move || work());\n}\n";
    assert_eq!(spawns_in(X, src), vec![2]);
}

#[test]
fn the_builder_is_let_through() {
    let src =
        "fn a() {\n    let t = std::thread::Builder::new().name(\"x\".into()).spawn(work);\n}\n";
    assert!(spawns_in(X, src).is_empty());
}

#[test]
fn a_scoped_spawn_in_hook_code_is_found() {
    let src = "fn a() {\n    std::thread::scope(|s| { s.spawn(|| ()); });\n}\n";
    assert_eq!(spawns_in(X, src), vec![2]);
}

#[test]
fn a_spawn_in_a_test_module_or_test_file_is_let_through() {
    let src =
        "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { std::thread::spawn(|| ()); }\n}\n";
    assert!(spawns_in(X, src).is_empty());
    let call = "fn t() { std::thread::spawn(|| ()); }\n";
    assert!(spawns_in("goldsrc-hooks/src/x_tests.rs", call).is_empty());
}

#[test]
fn comments_strings_and_other_crates_do_not_count() {
    let words = "// std::thread::spawn(\nconst S: &str = \"thread::spawn(\";\n";
    assert!(spawns_in(X, words).is_empty());
    let call = "fn a() { std::thread::spawn(|| ()); }\n";
    assert!(spawns_in("native/src/x.rs", call).is_empty());
}
