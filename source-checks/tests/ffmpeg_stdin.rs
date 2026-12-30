//! Every FFmpeg Studio starts gets a stdin of its own, `.stdin(..)` on the
//! command. FFmpeg looks for a pressed key there all through a run, so one
//! that inherits Studio's shares it with a terminal (a typed `q` ends the
//! render) or with whatever else reads that stdin, which can keep it waiting.
//!
//! A heuristic, as `console_windows.rs` is: the non-test code of
//! `native/src/` and `studio/src-tauri/src/`, and the `.stdin(` within
//! [`WINDOW_LINES`] lines of a `Command::new(` whose argument names FFmpeg,
//! before the next spawn starts.

mod source_tree;

use source_tree::{blank_comments_and_strings, is_test_file, kept_lines, relative, rust_files};

const JUDGED: [&str; 2] = ["native/src/", "studio/src-tauri/src/"];

/// Test code as a whole without a test file's name.
const TEST_ONLY_FILES: [&str; 1] = ["native/src/test_support.rs"];

/// How far past the spawn its stdin may be set.
const WINDOW_LINES: usize = 20;

/// The lines (1-based) of `rel` that start an FFmpeg and set no stdin.
fn inherited(rel: &str, src: &str) -> Vec<usize> {
    if !JUDGED.iter().any(|dir| rel.starts_with(dir))
        || TEST_ONLY_FILES.contains(&rel)
        || is_test_file(rel)
    {
        return Vec::new();
    }
    let blanked = blank_comments_and_strings(src);
    let lines: Vec<&str> = blanked.lines().collect();
    let kept = kept_lines(&blanked);
    let spawns = |line: &str| line.contains("Command::new(");
    let starts_ffmpeg = |line: &str| {
        line.split("Command::new(")
            .skip(1)
            .any(|rest| rest.split(')').next().is_some_and(|a| a.contains("ffmpeg")))
    };
    let mut out = Vec::new();
    for (n, &at) in kept.iter().enumerate() {
        if !starts_ffmpeg(lines[at]) {
            continue;
        }
        let sets_it = kept[n..]
            .iter()
            .take(WINDOW_LINES + 1)
            .enumerate()
            .take_while(|(past, later)| *past == 0 || !spawns(lines[**later]))
            .any(|(_, &later)| lines[later].contains(".stdin("));
        if !sets_it {
            out.push(at + 1);
        }
    }
    out
}

#[test]
fn every_ffmpeg_has_a_stdin_of_its_own() {
    let found: Vec<String> = rust_files()
        .iter()
        .flat_map(|path| {
            let rel = relative(path);
            inherited(&rel, &source_tree::read(path))
                .into_iter()
                .map(move |line| format!("{rel}:{line}"))
        })
        .collect();
    assert!(
        found.is_empty(),
        "FFmpeg started on Studio's own stdin; set `.stdin(Stdio::null())` on the command \
         within {WINDOW_LINES} lines: {}",
        found.join(", ")
    );
}

#[test]
fn a_spawn_with_no_stdin_is_found() {
    const X: &str = "native/src/x.rs";
    let bare = "fn a() {\n    let mut cmd = Command::new(ffmpeg);\n    cmd.output();\n}\n";
    assert_eq!(inherited(X, bare), vec![2]);
    let path = bare.replace("(ffmpeg)", "(&job.config.ffmpeg_path)");
    assert_eq!(inherited(X, &path), vec![2]);
    let own = bare.replace("cmd.output", "cmd.stdin(Stdio::null()).output");
    assert!(inherited(X, &own).is_empty());
    // The next command's stdin is not this one's.
    let next = "fn a() {\n    Command::new(ffmpeg).output();\n    Command::new(ffmpeg)\n        \
                .stdin(Stdio::null())\n        .output();\n}\n";
    assert_eq!(inherited(X, next), vec![2]);
    let other = bare.replace("(ffmpeg)", "(\"reg\")");
    assert!(inherited(X, &other).is_empty());
    assert!(inherited("native/src/x_tests.rs", bare).is_empty());
}
