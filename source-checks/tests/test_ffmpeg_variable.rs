//! Every test that runs FFmpeg finds it through one helper, so one variable,
//! `DODSTUDIO_TEST_FFMPEG`, points them all at it, with the old name
//! `DOD_FFMPEG` and ffmpeg on PATH as its fallbacks (#2019). A test that reads
//! the variable itself takes neither fallback, and one that reads the old name
//! brings the second variable back.
//!
//! This fails on `env::var("DODSTUDIO_TEST_FFMPEG"` or
//! `env::var_os("DODSTUDIO_TEST_FFMPEG"` (spaces and line breaks allowed
//! before the name), and on the string `"DOD_FFMPEG"` in any form, in any Rust
//! file but the two readers: `native/src/test_support.rs`
//! (`required_test_ffmpeg` and `test_ffmpeg`) and `native/tests/render_exit.rs`,
//! a test binary that can't reach `pub(crate) test_support`. Studio's
//! `DOD_FFMPEG_CAPTURE` is a separate name and doesn't match. A read through a
//! constant of another name isn't seen: review catches that.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

mod source_tree;

use source_tree::{read, relative, rust_files};

/// The files that read the variables on purpose.
const READERS: &[&str] = &["native/src/test_support.rs", "native/tests/render_exit.rs"];

/// The lines of `src` (1-based) that read the test FFmpeg's variable directly
/// or name its old one.
fn direct_reads(src: &str) -> Vec<usize> {
    let line_of = |at: usize| src[..at].matches('\n').count() + 1;
    let mut lines = Vec::new();
    for (at, _) in src.match_indices("\"DODSTUDIO_TEST_FFMPEG\"") {
        let before = src[..at].trim_end();
        if before.ends_with("env::var(") || before.ends_with("env::var_os(") {
            lines.push(line_of(at));
        }
    }
    for (at, _) in src.match_indices("\"DOD_FFMPEG\"") {
        lines.push(line_of(at));
    }
    lines.sort_unstable();
    lines.dedup();
    lines
}

#[test]
fn ffmpeg_tests_read_their_variable_only_through_test_support() {
    let mut problems = Vec::new();
    for path in rust_files() {
        let rel = relative(&path);
        if READERS.contains(&rel.as_str()) || rel.starts_with("source-checks/") {
            continue;
        }
        for line in direct_reads(&read(&path)) {
            problems.push(format!("{rel}:{line}"));
        }
    }
    assert!(
        problems.is_empty(),
        "these read DODSTUDIO_TEST_FFMPEG directly or name the old DOD_FFMPEG. Use crate::test_support::required_test_ffmpeg() (or test_ffmpeg() for a test that skips without FFmpeg), which also takes the old name and ffmpeg on PATH (#2019):\n{}",
        problems.join("\n")
    );
}

#[test]
fn direct_reads_and_the_old_name_are_found() {
    let split_call = "    let ffmpeg =\n        PathBuf::from(std::env::var(\"DODSTUDIO_TEST_FFMPEG\").expect(\"DODSTUDIO_TEST_FFMPEG\"));\n";
    assert_eq!(direct_reads(split_call), vec![2]);
    assert_eq!(
        direct_reads("let f = env::var_os(\n    \"DODSTUDIO_TEST_FFMPEG\",\n);"),
        vec![2]
    );
    assert_eq!(
        direct_reads("let f = std::env::var(\"DOD_FFMPEG\").unwrap();"),
        vec![1]
    );
}

#[test]
fn the_helper_the_message_and_the_capture_variable_pass() {
    let src = "let ffmpeg = crate::test_support::required_test_ffmpeg();\n\
               eprintln!(\"no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test\");\n\
               #[ignore = \"needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH\"]\n\
               let capture = std::env::var(\"DOD_FFMPEG_CAPTURE\");\n";
    assert!(direct_reads(src).is_empty());
}
