//! Every console program Studio starts runs with no window of its own
//! (#2229). Studio has no console, so Windows opens a new one for each
//! console program it starts (`cmd`, `taskkill`, `reg`, PowerShell, FFmpeg,
//! Python) unless the spawn sets `CREATE_NO_WINDOW`, and the user sees a
//! console window flash: #2148 found one at the game's end (`taskkill`),
//! #2229 one at a batch's launch (`cmd /C mklink /J`).
//!
//! A heuristic: in the non-test code of `native/src/` and
//! `studio/src-tauri/src/`, each `Command::new(` must set the flag on the
//! command it makes: `creation_flags(` with `CREATE_NO_WINDOW` (or its value,
//! `0x08000000`) chained on the same expression, or called on the `let`
//! binding the spawn makes (`cmd.creation_flags(..)`, or
//! `hd::python::no_window(&mut cmd)`) within [`WINDOW_LINES`] lines, before
//! the enclosing block ends or the next spawn starts. A flag that keeps the
//! window (`creation_flags(0)`, `CREATE_BREAKAWAY_FROM_JOB` alone) and a flag
//! on another command don't count. A windowed program (HLAE, OBS, Explorer)
//! needs no flag and is named in [`WINDOWED`] by the text of its
//! `Command::new(` argument, with the reason. It is not a proof: rebinding
//! the name to a command that isn't the spawn, a value that clears the bit
//! (`creation_flags(f & !CREATE_NO_WINDOW)`) and a flag set inside a closure
//! passed in the chain all pass the check.

// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

mod source_tree;

use source_tree::{
    TEST_PLACES, blank_comments_and_strings, is_test_file, kept_lines, read, relative, rust_files,
};

/// The folders whose code ships in Studio.
const JUDGED: [&str; 2] = ["native/src/", "studio/src-tauri/src/"];

/// Files that are test code as a whole without a test file's name: `lib.rs`
/// declares them under `#[cfg(test)]`.
const TEST_ONLY_FILES: [&str; 1] = ["native/src/test_support.rs"];

/// How far past `Command::new(` a flag on its binding may be set: the
/// longest spawn in the tree sets it 17 lines on (`hd::build`'s Python run).
const WINDOW_LINES: usize = 20;

const SPAWN: &str = "Command::new(";

/// The ways `CREATE_NO_WINDOW` is written in a `creation_flags(` call. A
/// call holding none of them keeps the console window.
const NO_WINDOW_VALUES: [&str; 3] = ["CREATE_NO_WINDOW", "0x08000000", "0x0800_0000"];

/// Spawns of windowed programs, which open no console: the file, the text of
/// the spawn's `Command::new(` argument as written, and what it starts. Each
/// entry stands for one spawn.
const WINDOWED: &[(&str, &str, &str)] = &[
    (
        "native/src/patch/types.rs",
        "hlae_exe",
        "HLAE.exe, a windowed program; its injector runs with CreateNoWindow",
    ),
    (
        "studio/src-tauri/src/obs_manager.rs",
        "&obs_exe_path",
        "OBS",
    ),
    (
        "studio/src-tauri/src/game_process_manager.rs",
        "\"explorer.exe\"",
        "Explorer",
    ),
    (
        "studio/src-tauri/src/audit_manager.rs",
        "\"explorer\"",
        "Explorer",
    ),
    (
        "studio/src-tauri/src/audit_manager.rs",
        "\"open\"",
        "macOS's open, built only off Windows",
    ),
    (
        "studio/src-tauri/src/audit_manager.rs",
        "\"xdg-open\"",
        "Linux's xdg-open, built only off Windows",
    ),
    (
        "studio/src-tauri/src/audit_cmd.rs",
        "\"explorer\"",
        "Explorer",
    ),
];

/// A spawn that sets no flag: its line in the file (1-based) and the text of
/// its `Command::new(` argument as written.
#[derive(Debug, PartialEq)]
struct Unflagged {
    line: usize,
    program: String,
}

/// The spawns in `rel`'s non-test code that set no flag. Only files under
/// [`JUDGED`] are read.
fn unflagged_spawns(rel: &str, src: &str) -> Vec<Unflagged> {
    if !JUDGED.iter().any(|dir| rel.starts_with(dir))
        || TEST_ONLY_FILES.contains(&rel)
        || is_test_file(rel)
    {
        return Vec::new();
    }
    // The blanked text and the text as written, cut to the same lines, so an
    // offset in one is the same place in the other.
    let blanked = blank_comments_and_strings(src);
    let kept = kept_lines(&blanked);
    let cut = |text: &str| -> Vec<char> {
        let lines: Vec<&str> = text.lines().collect();
        let joined: Vec<&str> = kept.iter().map(|&at| lines[at]).collect();
        joined.join("\n").chars().collect()
    };
    let code = cut(&blanked);
    let raw = cut(src);
    // Where each line starts, and the line an offset is on (0-based).
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain((0..code.len()).filter(|&i| code[i] == '\n').map(|i| i + 1))
        .collect();
    let line_of = |at: usize| line_starts.partition_point(|&start| start <= at) - 1;
    let spawn: Vec<char> = SPAWN.chars().collect();
    let starts: Vec<usize> = (0..code.len())
        .filter(|&at| code[at..].starts_with(&spawn))
        .collect();
    let mut out = Vec::new();
    for (n, &at) in starts.iter().enumerate() {
        let open = at + spawn.len() - 1;
        let close = closing(&code, open);
        let chain_end = expression_end(&code, close + 1);
        let chained = flag_calls(&code, at, chain_end)
            .iter()
            .any(|call| call.no_window);
        let bound = binding(&code, at).is_some_and(|name| {
            let limit = line_starts
                .get(line_of(at) + WINDOW_LINES + 1)
                .copied()
                .unwrap_or(code.len());
            let end = block_end(&code, chain_end)
                .min(limit)
                .min(starts.get(n + 1).copied().unwrap_or(code.len()));
            flag_calls(&code, chain_end, end)
                .iter()
                .any(|call| call.no_window && call.on == name)
        });
        if !chained && !bound {
            let program: String = raw[open + 1..close].iter().collect();
            out.push(Unflagged {
                line: kept[line_of(at)] + 1,
                program: program.split_whitespace().collect::<Vec<_>>().join(" "),
            });
        }
    }
    out
}

/// A `creation_flags(` or `no_window(` call: whether it keeps the window
/// shut, and the name of the command it is called on (`cmd` in
/// `cmd.creation_flags(..)` and `no_window(&mut cmd)`; empty in a chain).
struct FlagCall {
    no_window: bool,
    on: String,
}

/// The flag calls that start in `code[from..to]`.
fn flag_calls(code: &[char], from: usize, to: usize) -> Vec<FlagCall> {
    let flags: Vec<char> = "creation_flags(".chars().collect();
    let helper: Vec<char> = "no_window(".chars().collect();
    let mut out = Vec::new();
    for at in from..to {
        let rest = &code[at..];
        let is_flags = rest.starts_with(&flags);
        if !(is_flags || rest.starts_with(&helper)) || ident_char(code, at.wrapping_sub(1)) {
            continue;
        }
        let open = at + if is_flags { flags.len() } else { helper.len() } - 1;
        let args: String = code[open + 1..closing(code, open)].iter().collect();
        out.push(if is_flags {
            FlagCall {
                no_window: NO_WINDOW_VALUES.iter().any(|value| args.contains(value)),
                on: receiver(code, at),
            }
        } else {
            let arg = args.split_whitespace().collect::<Vec<_>>().join(" ");
            FlagCall {
                no_window: true,
                on: arg.strip_prefix("&mut ").unwrap_or(&arg).to_string(),
            }
        });
    }
    out
}

/// The name at the head of the chain ahead of `at`: `cmd` for
/// `cmd.creation_flags(` and for `cmd.args([..]).creation_flags(`. Empty
/// when the chain starts with anything but a plain name (`Command::new(..)`,
/// `make()`, `a.b` after `::`).
fn receiver(code: &[char], at: usize) -> String {
    let before_space = |mut i: usize| {
        while i > 0 && code[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    };
    let mut i = before_space(at);
    if i == 0 || code[i - 1] != '.' {
        return String::new();
    }
    loop {
        // One link of the chain, read backwards: its `(..)` and `[..]`, then
        // its name.
        i = before_space(i - 1);
        let mut called = false;
        while i > 0 && matches!(code[i - 1], ')' | ']') {
            let Some(open) = opening(code, i - 1) else {
                return String::new();
            };
            called = true;
            i = before_space(open);
        }
        let end = i;
        while i > 0 && ident_char(code, i - 1) {
            i -= 1;
        }
        if i == end {
            return String::new();
        }
        let start = i;
        i = before_space(i);
        if i > 0 && code[i - 1] == '.' {
            continue;
        }
        let after_path = i > 0 && code[i - 1] == ':';
        return if called || after_path {
            String::new()
        } else {
            code[start..end].iter().collect()
        };
    }
}

/// The `(` (or `[`, `{`) that opens the bracket closing at `close`.
fn opening(code: &[char], close: usize) -> Option<usize> {
    let mut depth = 0usize;
    for i in (0..=close).rev() {
        match code[i] {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The name a spawn's statement binds, for `let [mut] NAME = ..Command::new(`.
fn binding(code: &[char], at: usize) -> Option<String> {
    let mut depth = 0usize;
    let mut i = at;
    while i > 0 {
        i -= 1;
        match code[i] {
            ')' | ']' => depth += 1,
            '(' | '[' if depth == 0 => return None,
            '(' | '[' => depth -= 1,
            ';' | '{' | '}' if depth == 0 => {
                i += 1;
                break;
            }
            _ => {}
        }
    }
    let mut head: String = code[i..at].iter().collect();
    // Attributes on the statement (`#[cfg(windows)]`).
    while head.trim_start().starts_with("#[") {
        let attr: Vec<char> = head.trim_start().chars().collect();
        let close = closing(&attr, 1);
        head = attr.get(close + 1..).unwrap_or_default().iter().collect();
    }
    let rest = head.trim_start().strip_prefix("let ")?.trim_start();
    let rest = rest.strip_prefix("mut ").unwrap_or(rest).trim_start();
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let after = rest[name.len()..].trim_start();
    (!name.is_empty() && (after.starts_with('=') || after.starts_with(':'))).then_some(name)
}

/// The `)` (or `]`, `}`) that closes the bracket at `open`.
fn closing(code: &[char], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, &c) in code.iter().enumerate().skip(open) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// Where the expression going on at `from` ends: a `;`, `,` or `{` outside
/// brackets, or the bracket that closes around it.
fn expression_end(code: &[char], from: usize) -> usize {
    let mut depth = 0usize;
    for (i, &c) in code.iter().enumerate().skip(from) {
        match c {
            '(' | '[' => depth += 1,
            ';' | ',' | '{' if depth == 0 => return i,
            ')' | ']' | '}' if depth == 0 => return i,
            ')' | ']' => depth -= 1,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
    }
    code.len()
}

/// The `}` (or `)`, `]`) that closes the block `from` sits in.
fn block_end(code: &[char], from: usize) -> usize {
    let mut depth = 0usize;
    for (i, &c) in code.iter().enumerate().skip(from) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return i,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    code.len()
}

fn ident_char(code: &[char], at: usize) -> bool {
    code.get(at)
        .is_some_and(|c| c.is_alphanumeric() || *c == '_')
}

/// What is wrong in one file: each unflagged spawn [`WINDOWED`] doesn't name,
/// each entry for the file that names no spawn (`used` marks the entries met).
fn offenders(rel: &str, src: &str, used: &mut [bool]) -> Vec<String> {
    let mut out = Vec::new();
    for spawn in unflagged_spawns(rel, src) {
        let listed = WINDOWED
            .iter()
            .enumerate()
            .position(|(n, (file, program, _))| {
                !used[n] && *file == rel && *program == spawn.program
            });
        match listed {
            Some(n) => used[n] = true,
            None => out.push(format!(
                "{rel}:{} starts `{}` with no flag",
                spawn.line, spawn.program
            )),
        }
    }
    out
}

/// Each [`WINDOWED`] entry that no unflagged spawn met (`used` is false).
fn unused_entries(used: &[bool]) -> Vec<String> {
    WINDOWED
        .iter()
        .zip(used)
        .filter(|(_, used)| !**used)
        .map(|((file, program, _), _)| {
            format!("{file}: WINDOWED names `{program}`, which no unflagged spawn starts")
        })
        .collect()
}

#[test]
fn console_programs_start_with_no_window() {
    let mut used = vec![false; WINDOWED.len()];
    let mut found: Vec<String> = rust_files()
        .iter()
        .flat_map(|path| offenders(&relative(path), &read(path), &mut used))
        .collect();
    found.extend(unused_entries(&used));
    assert!(
        found.is_empty(),
        "start a console program with creation_flags(sys::CREATE_NO_WINDOW) (or \
         hd::python::no_window) on the command its Command::new makes, chained or on its let \
         binding within {WINDOW_LINES} lines, or Windows flashes a console window over the game \
         (#2229); a windowed program goes in console_windows.rs's WINDOWED list by its \
         Command::new argument with the reason, and an entry that no longer matches is \
         removed: {}\n(test code is left out: {TEST_PLACES})",
        found.join("; ")
    );
}

const X: &str = "native/src/x.rs";

fn lines(rel: &str, src: &str) -> Vec<usize> {
    unflagged_spawns(rel, src)
        .iter()
        .map(|spawn| spawn.line)
        .collect()
}

#[test]
fn a_spawn_with_no_flag_is_found() {
    let src = "fn a() {\n    let out = Command::new(\"cmd\").args([\"/C\"]).output();\n}\n";
    assert_eq!(
        unflagged_spawns(X, src),
        vec![Unflagged {
            line: 2,
            program: "\"cmd\"".to_string()
        }]
    );
}

#[test]
fn a_spawn_that_sets_the_flag_is_let_through() {
    let src = "fn a() {\n    let mut cmd = Command::new(\"cmd\");\n    cmd.args([\"/C\"]);\n    \
               #[cfg(windows)]\n    cmd.creation_flags(super::CREATE_NO_WINDOW);\n}\n";
    assert!(lines(X, src).is_empty());
    let python = "fn a() {\n    let mut cmd = Command::new(exe);\n    no_window(&mut cmd);\n}\n";
    assert!(lines(X, python).is_empty());
    let chained = "fn a() {\n    let out = std::process::Command::new(\"reg\")\n        .arg(k)\n        \
                   .creation_flags(0x08000000)\n        .output();\n}\n";
    assert!(lines(X, chained).is_empty());
    let nested = "fn a() {\n    #[cfg(windows)]\n    let mut ps = Command::new(\"powershell\");\n    \
                  #[cfg(windows)]\n    {\n        ps.creation_flags(0x0800_0000 | OTHER);\n    }\n}\n";
    assert!(lines(X, nested).is_empty());
    let after_args = "fn a() {\n    let mut cmd = Command::new(\"x\");\n    \
                      cmd.args([\"a\", \"b\"]).creation_flags(CREATE_NO_WINDOW);\n}\n";
    assert!(lines(X, after_args).is_empty());
    let split = "fn a() {\n    let mut cmd = Command::new(\"x\");\n    cmd.args([\"a\", \"b\"])\n        \
                 .creation_flags(CREATE_NO_WINDOW);\n}\n";
    assert!(lines(X, split).is_empty());
}

#[test]
fn a_flag_that_keeps_the_window_does_not_count() {
    let zero =
        "fn a() {\n    let mut cmd = Command::new(\"cmd\");\n    cmd.creation_flags(0);\n}\n";
    assert_eq!(lines(X, zero), vec![2]);
    let breakaway = "fn a() {\n    let mut cmd = Command::new(\"cmd\");\n    \
                     cmd.creation_flags(CREATE_BREAKAWAY_FROM_JOB);\n}\n";
    assert_eq!(lines(X, breakaway), vec![2]);
    let chained = "fn a() {\n    Command::new(\"cmd\").creation_flags(0).output();\n}\n";
    assert_eq!(lines(X, chained), vec![2]);
}

#[test]
fn a_flag_on_another_command_does_not_count() {
    let src = "fn a() {\n    Command::new(\"reg\").output();\n    let mut b = config.build_x();\n    \
               b.creation_flags(CREATE_NO_WINDOW);\n}\n";
    assert_eq!(lines(X, src), vec![2]);
    let helper =
        "fn a() {\n    let mut cmd = Command::new(\"cmd\");\n    no_window(&mut other);\n}\n";
    assert_eq!(lines(X, helper), vec![2]);
    let past_the_block = "fn a() {\n    {\n        let mut cmd = Command::new(\"cmd\");\n        \
                          cmd.output();\n    }\n    cmd.creation_flags(CREATE_NO_WINDOW);\n}\n";
    assert_eq!(lines(X, past_the_block), vec![3]);
    let no_binding = "fn a() {\n    Command::new(\"reg\").output();\n    \
                      make().creation_flags(CREATE_NO_WINDOW);\n}\n";
    assert_eq!(lines(X, no_binding), vec![2]);
}

#[test]
fn a_flag_on_the_next_spawn_does_not_count_for_this_one() {
    let src = "fn a() {\n    Command::new(\"cmd\").output();\n    let mut b = \
               Command::new(\"reg\");\n    b.creation_flags(0x0800_0000);\n}\n";
    assert_eq!(lines(X, src), vec![2]);
    let shadowed = "fn a() {\n    let mut cmd = Command::new(\"cmd\");\n    cmd.output();\n    \
                    let mut cmd = Command::new(\"reg\");\n    cmd.creation_flags(0x0800_0000);\n}\n";
    assert_eq!(lines(X, shadowed), vec![2]);
}

#[test]
fn a_flag_too_far_past_the_spawn_does_not_count() {
    let gap = "    work();\n".repeat(WINDOW_LINES);
    let src = format!(
        "fn a() {{\n    let mut cmd = Command::new(\"cmd\");\n{gap}    \
         cmd.creation_flags(CREATE_NO_WINDOW);\n}}\n"
    );
    assert_eq!(lines(X, &src), vec![2]);
}

#[test]
fn a_listed_program_is_named_by_its_argument() {
    let rel = "studio/src-tauri/src/obs_manager.rs";
    let listed = "fn a() {\n    let mut cmd = std::process::Command::new(&obs_exe_path);\n}\n";
    let mut used = vec![false; WINDOWED.len()];
    assert!(offenders(rel, listed, &mut used).is_empty());
    assert_eq!(used.iter().filter(|used| **used).count(), 1);
    let swapped = listed.replace("&obs_exe_path", "\"cmd\"");
    let mut used = vec![false; WINDOWED.len()];
    assert_eq!(
        offenders(rel, &swapped, &mut used),
        vec![format!("{rel}:2 starts `\"cmd\"` with no flag")]
    );
    assert!(!used.iter().any(|used| *used));
}

#[test]
fn a_listed_program_no_spawn_starts_is_reported() {
    assert!(unused_entries(&vec![true; WINDOWED.len()]).is_empty());
    let mut used = vec![true; WINDOWED.len()];
    used[1] = false;
    assert_eq!(
        unused_entries(&used),
        vec![
            "studio/src-tauri/src/obs_manager.rs: WINDOWED names `&obs_exe_path`, which no \
             unflagged spawn starts"
                .to_string()
        ]
    );
}

#[test]
fn test_code_comments_and_other_folders_do_not_count() {
    let in_tests = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { \
                    Command::new(\"cmd\").output(); }\n}\n";
    assert!(lines(X, in_tests).is_empty());
    let call = "fn t() { Command::new(\"cmd\").output(); }\n";
    assert!(lines("native/src/x_tests.rs", call).is_empty());
    assert!(lines("native/examples/probe.rs", call).is_empty());
    assert!(lines(X, "// Command::new(\"cmd\")\nfn a() {}\n").is_empty());
}

#[test]
fn the_app_backend_is_judged_too() {
    let call = "fn a() { Command::new(\"reg\").output(); }\n";
    assert_eq!(lines("studio/src-tauri/src/x.rs", call), vec![1]);
}

#[test]
fn a_spawn_after_a_test_module_reports_its_line_in_the_file() {
    let src =
        "#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn a() { Command::new(\"reg\").output(); }\n";
    assert_eq!(lines(X, src), vec![5]);
}
