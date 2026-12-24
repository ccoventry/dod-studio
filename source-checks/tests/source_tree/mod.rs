#![allow(dead_code)] // each test crate uses a subset of these helpers
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

//! Shared by the source-tree standards tests (`test_attribute_scan.rs`,
//! `file_ceilings.rs`, `demo_playing_check.rs`, `hook_threads.rs`,
//! `console_windows.rs`, `engine_builds.rs`): finds the
//! workspace's `.rs` files and reads them without comments and string
//! contents, so brace counting and word searches are not fooled by `"{"` or a
//! `// fn helper` note, and leaves out test modules and test files
//! ([`non_test_code`]) for the checks that judge only shipped code.

use std::fs;
use std::path::{Path, PathBuf};

/// The workspace root (the folder holding the root `Cargo.toml`).
pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("native/ sits inside the workspace root")
        .to_path_buf()
}

/// Every tracked-looking `.rs` file under the workspace, sorted. Skips build
/// output, dependencies, `local/` (gitignored review files) and worktrees.
pub fn rust_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(&workspace_root(), &mut out);
    out.sort();
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            let skip = name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "target" | "node_modules" | "local" | "dist" | "pkg"
                )
                || name.starts_with("target-");
            if !skip {
                walk(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every file git tracks in the workspace, as absolute paths, lockfiles left
/// out (their text is generated). `local/` is gitignored, so it never appears.
pub fn tracked_files() -> Vec<PathBuf> {
    let out = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(workspace_root())
        .output()
        .expect("running git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|p| !p.is_empty())
        .filter(|p| !p.ends_with(".lock") && !p.ends_with("package-lock.json"))
        .map(|p| workspace_root().join(p))
        .collect()
}

/// `path` relative to the workspace root, with forward slashes.
pub fn relative(path: &Path) -> String {
    path.strip_prefix(workspace_root())
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

pub fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
        .replace("\r\n", "\n")
}

/// `src` with every comment and the inside of every string / char literal
/// replaced by spaces (newlines kept), so offsets and line numbers still match.
pub fn blank_comments_and_strings(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let mut out: Vec<char> = b.clone();
    let blank = |out: &mut Vec<char>, from: usize, to: usize| {
        for c in out.iter_mut().take(to).skip(from) {
            if *c != '\n' {
                *c = ' ';
            }
        }
    };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            let end = b[i..]
                .iter()
                .position(|&x| x == '\n')
                .map_or(b.len(), |p| i + p);
            blank(&mut out, i, end);
            i = end;
        } else if c == '/' && next == Some('*') {
            let mut depth = 1;
            let mut j = i + 2;
            while j < b.len() && depth > 0 {
                if b[j] == '/' && b.get(j + 1) == Some(&'*') {
                    depth += 1;
                    j += 2;
                } else if b[j] == '*' && b.get(j + 1) == Some(&'/') {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            blank(&mut out, i, j);
            i = j;
        } else if c == 'r' && matches!(next, Some('"') | Some('#')) && !prev_is_ident(&b, i) {
            // Raw string: r"..", r#".."#, r##".."##.
            let mut j = i + 1;
            let mut hashes = 0;
            while b.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if b.get(j) != Some(&'"') {
                i += 1;
                continue;
            }
            j += 1;
            let close: Vec<char> = std::iter::once('"')
                .chain(std::iter::repeat_n('#', hashes))
                .collect();
            while j < b.len() && !b[j..].starts_with(&close) {
                j += 1;
            }
            let end = (j + close.len()).min(b.len());
            blank(&mut out, i + 1, end);
            i = end;
        } else if c == '"' {
            let mut j = i + 1;
            while j < b.len() && b[j] != '"' {
                j += if b[j] == '\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(b.len());
            blank(&mut out, i + 1, end.saturating_sub(1).max(i + 1));
            i = end;
        } else if c == '\'' {
            // A char literal ('x', '\n', '\u{1F}') or a lifetime ('a).
            if next == Some('\\') {
                let mut j = i + 2;
                while j < b.len() && b[j] != '\'' {
                    j += 1;
                }
                blank(&mut out, i + 1, j);
                i = j + 1;
            } else if b.get(i + 2) == Some(&'\'') {
                blank(&mut out, i + 1, i + 2);
                i += 3;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out.into_iter().collect()
}

/// Whether the `r` at `i` continues an identifier. A `b` or `c` just before it
/// is a string prefix (`br#".."#`), not part of one.
fn prev_is_ident(b: &[char], i: usize) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    match i {
        0 => false,
        1 => ident(b[0]) && !matches!(b[0], 'b' | 'c'),
        _ => ident(b[i - 1]) && !(matches!(b[i - 1], 'b' | 'c') && !ident(b[i - 2])),
    }
}

/// Non-test lines of a file: every line but those of its top-level test
/// modules ([`kept_lines`]), and none at all for a file that is itself a test
/// module (`tests.rs`, `*_tests.rs`, anything under a `tests/` or `examples/`
/// folder). A test module drops only its own lines, wherever it sits: an
/// out-of-line `#[cfg(test)] mod x;` its declaration (#2247: `dod/src/lib.rs`
/// declares one at its top), an inline one through its closing `}`, so code
/// after a test module in the middle of a file still counts. The same counting
/// rule `docs/coding_standards.md` gives for the 1,000-line prompt.
pub fn non_test_lines(path: &Path, src: &str) -> usize {
    non_test_line_numbers(path, src).len()
}

/// The 0-based numbers of the lines [`non_test_lines`] counts, so a check can
/// read the non-test text itself (`engine_builds.rs`): a `mod tests;` near the
/// top means the counted lines are no longer the file's first N.
pub fn non_test_line_numbers(path: &Path, src: &str) -> Vec<usize> {
    let rel = relative(path);
    if is_test_file(&rel) || rel.contains("/examples/") {
        return Vec::new();
    }
    kept_lines(&blank_comments_and_strings(src))
}

/// Where test code may live, as the failure message tells an author.
pub const TEST_PLACES: &str = "a module under a top-level #[cfg(test)] (any visibility, inline or \
                           its own file), or a tests.rs / *_tests.rs file";

/// Whether `rel` is a test file as a whole: `tests.rs`, `*_tests.rs`, or
/// anything under a `tests/` folder.
pub fn is_test_file(rel: &str) -> bool {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    file == "tests.rs" || file.ends_with("_tests.rs") || rel.contains("/tests/")
}

/// Whether `line` declares a module, with or without a visibility:
/// `mod x;`, `pub(crate) mod x {`.
pub fn declares_mod(line: &str) -> bool {
    let rest = match line.strip_prefix("pub") {
        Some(after) => match after.strip_prefix('(') {
            Some(inner) => inner.split_once(')').map_or("", |(_, r)| r),
            None => after,
        },
        None => line,
    };
    rest.trim_start().starts_with("mod ")
}

/// `code` (comments and strings already blanked) without its test modules,
/// the lines [`kept_lines`] keeps.
pub fn without_test_modules(code: &str) -> String {
    let lines: Vec<&str> = code.lines().collect();
    kept_lines(code)
        .into_iter()
        .map(|at| lines[at])
        .collect::<Vec<_>>()
        .join("\n")
}

/// The 0-based numbers of the lines of `code` (comments and strings already
/// blanked, so line numbers still match the file as written) that are not in
/// a test module: one under a top-level test-only cfg ([`is_test_cfg`]), with
/// any visibility ([`declares_mod`]). An out-of-line `mod x;` drops only its
/// own lines; an inline `mod x {` (or `mod x` with the `{` below) drops
/// through the `}` that closes it, found by counting braces, which the
/// blanking makes safe from a `{` in a string or comment. Everything after a
/// test module is kept, wherever the module sits. Attributes between the cfg
/// and the `mod` (`#[path = "x_tests.rs"]`) are dropped with it. Any other
/// item under a test cfg (#1720's `QUEUE_TEST_LOCK` static) keeps its lines.
/// A check can read the same lines of the file as written (`console_windows.rs`
/// reads which program a spawn starts from its unblanked text).
pub fn kept_lines(code: &str) -> Vec<usize> {
    let lines: Vec<&str> = code.lines().collect();
    let mut kept = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        // Only a cfg at column 0 starts a dropped module: the rule is for
        // top-level test modules, and a nested one stays inside its parent.
        if !lines[at].starts_with(char::is_whitespace) && is_test_cfg(lines[at]) {
            let item = (at + 1..lines.len()).find(|&i| !lines[i].starts_with("#["));
            if let Some(item) = item.filter(|&i| declares_mod(lines[i])) {
                at = module_end(&lines, item) + 1;
                continue;
            }
        }
        kept.push(at);
        at += 1;
    }
    kept
}

/// The line the `mod` item starting on line `item` ends on: the line of its
/// `;` when out of line, else the line of the `}` that closes its `{`.
fn module_end(lines: &[&str], item: usize) -> usize {
    let mut depth = 0usize;
    for (n, line) in lines.iter().enumerate().skip(item) {
        for c in line.chars() {
            match c {
                ';' if depth == 0 => return n,
                '{' => depth += 1,
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return n;
                    }
                }
                _ => {}
            }
        }
    }
    lines.len().saturating_sub(1)
}

/// Whether `line` is a `#[cfg(..)]` that builds the item after it only for
/// tests: `#[cfg(test)]`, or `#[cfg(all(test, ..))]` with no `not(`
/// (`all(test, windows)`). `cfg(any(.., test))` builds outside tests too
/// (`review_keys.rs`' `any(target_arch = "x86", test)` draw module is shipped
/// code), so it is not one.
pub fn is_test_cfg(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(inner) = compact
        .strip_prefix("#[cfg(")
        .and_then(|r| r.strip_suffix(")]"))
    else {
        return false;
    };
    inner == "test"
        || inner
            .strip_prefix("all(")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(|list| {
                !list.contains("not(") && list.split(',').any(|item| item == "test")
            })
}

/// The non-test code of a file: nothing for a test file, else the file
/// without its test modules, comments and strings.
pub fn non_test_code(rel: &str, src: &str) -> String {
    if is_test_file(rel) {
        return String::new();
    }
    without_test_modules(&blank_comments_and_strings(src))
}
