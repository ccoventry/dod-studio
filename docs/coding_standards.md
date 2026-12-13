# Coding standards

How code in this repository is written, for people and coding agents. These apply to every crate and every language here (Rust, JavaScript, Python tools), to new code and to any code a change touches. Engine and capture rules live in [CLAUDE.md](../CLAUDE.md); module boundaries in [app_architecture.md](app_architecture.md).

The aim is code that stays clean while it is written, so no file needs a cleanup pass every few weeks. Each rule says why, so a case it doesn't fit can be argued on its merits. Where a rule and the surrounding code disagree, follow the rule in new code and fix the old code when you are already changing it.

The rules were checked against current guidance (sources at the end): the Rust API Guidelines, Google's engineering practices and TypeScript guide, Ousterhout's *A Philosophy of Software Design* and his 2024-25 exchange with Robert Martin over *Clean Code*, and what the defect-density research does and doesn't show. Where that guidance disagrees with the older "small functions, few comments" school, the rule here says which side it takes and why.

## 1. Organisation

- **One area per file.** A file holds one area of the app: one pane, one parser, one manager, one hook module. Code that belongs to another area goes in that area's file, or a new module, when it is written, never in whichever file is open. No file is a dumping ground for everything loosely related to it.
- **Size is a prompt, not a limit.** A big file with one job is fine; a small file with three jobs isn't. When a file passes about 1,000 lines (Rust) or 600 (JavaScript), check that it still has one job. The Rust prompt counts code only: a file's inline `#[cfg(test)]` module, a file that is only tests and a table of data don't count, because tests grow with the logic they cover and say nothing about how many jobs a file has (#1180). The files over it without their tests are the ones to look at; `docs/housekeeping.md` section 7 lists and counts them each full pass. Tests still get their own file once they are large: when a file's tests push it past about 1,000 lines in total, they live in a sibling test file (`tests.rs` in the module's folder, or `<name>_tests.rs` beside it) so the logic stays readable; a small file keeps its inline test module. The files in that state were moved in one sweep (#1380); a file with several test modules keeps each in its own `<name>_<module>.rs`. The same goes for a module's interface: a file whose exports keep growing is usually two areas.
- **No grab-bag modules.** A file called `utils`, `helpers`, `misc` or `common` collects unrelated code. Name a module for what it holds (`paths.rs`, `number_field.js`). A folder with a general name is fine when every file in it is named for its one job (`native/src/utils/`: `demo_hasher.rs`, `download.rs`, `duration_text.rs`, `http.rs`); a new file goes in the area it serves before it goes there. The vendored `dem-patch/src/utils.rs` keeps upstream's name.
- **Deep modules, not many shallow ones.** A good module hides a lot behind a small interface: a caller uses it without knowing how it works (`capture_room_manager.rs` decides Continue / Hold / CannotFit; the caller never sees the arithmetic). Splitting a file into several that each expose their internals, so a reader must read all of them to follow one path, adds interface without removing complexity (Ousterhout). The test for a split is "can the caller stop reading here?", not "is this file smaller?".
- **Logic in the layer that owns it.**
  - Decisions about demos, takes, capture and rendering live in `native` (or `analysis`/`dod`), where `cargo test` reaches them. A Tauri command parses its arguments, calls `native`, and shapes the reply.
  - In the frontend, logic with no DOM goes in a `_logic.js` module with Vitest tests (`obs_capture_test_logic.js`); the UI module wires it to the page.
  - `main.js` only wires (see CLAUDE.md).
- **Build features in their own module from the first line**, with a `createX({ ... })` / `startX` factory that takes what it needs as arguments rather than reaching for globals.

## 2. Functions

- **One task per function, named for it.** If the name needs "and", or a comment has to list its steps, split it. A function that reads, decides and writes is three functions; the one that runs them in order is a fourth, short one.
- **But don't split what belongs together.** A piece is worth its own function when a reader can trust its name and skip its body: it has a contract of its own, or a second caller, or a test of its own. Two functions that can only be understood together ("entangled": each reads the other's state, or one exists only to hold the other's middle) are worse than one, and a chain of five-line helpers that each hide nothing is a worse read than the forty lines they came from (Ousterhout; Martin agrees over-decomposition is possible). The research backs this: function length on its own barely predicts defects; branching and nesting do.
- **Complexity is the prompt, not length.** Past three levels of nesting, or a function where the branches outnumber the straight-line statements, look for the piece with its own name. A long function that reads top to bottom with no branches is fine.
- **At most one flag argument, and only when the name says what it switches.** `set_enabled(true)` and `show_hud(false)` read fine; `render(clip, true)` reads as nothing, and `f(true, false, true)` can't be checked by eye. A new function with two or more `bool` parameters (except a small pure predicate, one that only returns a decision, whose bools are facts it decides from, each named for its fact, and at most three, Clippy's limit below), or one whose name doesn't say what its `bool` means, takes an enum (`Mode::Preview`), an options struct, or a named option (`{ preview: true }`), or is split in two. The Rust API Guidelines prefer types to flags (C-CUSTOM-TYPE), and Clippy's `fn_params_excessive_bools` flags more than three; a single well-named bool is the common exception, which is why the rule stops there rather than at zero. The rule is about bools that switch what a function does; a fact such as "is it a POV demo" or "is a debugger attached" switches nothing. Existing functions with several bools change when touched; Clippy's `fn_params_excessive_bools` (more than three) is on as a workspace warning, so `-D warnings` gates it (#1812).
- **Few parameters.** Past three or four, pass a struct or an options object with named fields (ESLint's `max-params` defaults to three).
- **No hidden side effects.** A function named `check_`, `get_`, `is_` or `find_` doesn't write files, change state or send events. One that does says so in its name (`save_`, `apply_`, `send_`).
- **Return early** on errors and edge cases instead of nesting the main path inside them.
- **A long function that runs a pipeline in order is split by stage, with a struct for what the stages share.** When a function does stage A, then B, then C, and the stages pass many local variables along, those locals are a struct. Name it for what the stages build up (`CaptureRun`: paths, the schedule, the cancel flag), make each stage a function that takes it and does that stage's work, and leave the original as the short function that calls the stages in order and returns at the first failure. A stage earns its own function when it has a name, one input and a result you can test without running the others; don't peel off a stage that only makes sense next to the following one's variables. Pin the current behaviour with tests first, split in a pure-move PR (section 10), and change behaviour only after (#1180; the #1107 audit's `spawn_capture_engine`, `build_batch_queue` and `run_render_job`).
- **Prefer pure functions** for anything with rules in it: input in, result out, no I/O. They are the ones worth unit-testing.

## 3. Names

- **Say what it is in the app's words.** The terms the UI uses: highlight, take, clip, batch, project. One name per idea everywhere: not `streak` in one file and `highlight` in the next for the same thing. When the UI renames something, the code follows (CLAUDE.md, renames).
- **A name that is written to disk or sent over IPC keeps its old spelling until a migration PR renames it.** Saved project files, the analyzer cache and the IPC payloads between the frontend and Tauri hold names as data, so renaming one breaks every existing file. Code that never touches the wire uses the new word at once. The one place that does keeps the old name (`#[serde(rename = "kill_streaks")]`, or a payload field left as it was) with a comment saying it is the stored spelling. The stored name changes in its own PR, which reads both spellings, writes the new one and bumps or migrates the cache as CLAUDE.md describes. Many `streak` identifiers remain; the ones on the wire stay until then (#1180).
- **Functions are verbs, data are nouns, booleans are yes/no questions**: `verify_takes`, `take_folder`, `is_running`, `has_audio`.
- **Each language's own conventions on top.** Rust: the API Guidelines' names (a getter is the field's name, `fn take_folder(&self)`, not `get_take_folder`; conversions are `as_` / `to_` / `into_` by cost; `iter` / `iter_mut` / `into_iter`; RFC 430 casing). JavaScript: `lowerCamelCase` for functions and variables, `UpperCamelCase` for classes, `CONSTANT_CASE` for module-level constants, `getX` is fine for a reader (Google's guide). Python tools: PEP 8. The vendored `dem-patch` keeps upstream's names (`get_offset`).
- **Long names are not comments.** A name says what a thing is; what a caller must know to use it goes in its doc comment (section 8). A name that tries to carry the contract (`verifyTakesAndMarkCapturedUnlessSkipped`) is hard to read and still incomplete.
- **Units in the name** when a number has one: `delay_ms`, `start_tick`, `size_bytes`, `fps`.
- **No abbreviations** beyond the domain's own (`hl`, `obs`, `fps`, `dem`). `cnt`, `tmp2` and single letters outside short loops and closures don't say enough.

## 4. Data and types

- **Named constants, not magic numbers or strings.** `FAILOVER_THRESHOLD`, not `5 * 1024 * 1024 * 1024`; one constant per value, defined once and imported.
- **Enums over strings** for a fixed set of choices, in Rust and at the IPC boundary. A string compared in five places is an enum waiting to happen.
- **Parse at the boundary.** Wire values, settings and IPC payloads become typed values where they arrive. Code past that point doesn't re-check them.
- **`Option` / `Result`, not sentinel values** (`-1`, `""`, `0` meaning "none"). JavaScript uses `null` for "none", never a magic number.
- **No `unwrap()` / `expect()` outside tests.** Clippy's `unwrap_used` and `expect_used` refuse them (`[workspace.lints.clippy]`, #1179); `clippy.toml` allows both in `#[test]` functions and `#[cfg(test)]` modules, out-of-line `*_tests.rs` files included. A value that can be missing or bad at run time (a file, a demo, the OS, the user, a parse, an index from data) returns or propagates an error, or is skipped the way the code already skips bad input. Prefer rewriting a call that can't fail so it needs no unwrap (`let ... else`, `if let`, a match guard, a loop). Where that reads worse, put `#[expect(clippy::unwrap_used, reason = "...")]` (or `expect_used`) on the smallest item, a `let` statement or the function, with the reason saying why it can't fail in plain words: `` #[expect(clippy::expect_used, reason = "`Pattern::parse` refuses an empty pattern and a leading wildcard")] `` (`goldsrc-hooks/src/scan.rs`). `#[expect]`, not `#[allow]`, so the attribute fails the build once the call is gone. Whole files opt out with `#![allow(clippy::unwrap_used, clippy::expect_used, reason = "...")]` only where a panic is the error report: dev-only probes in `examples/` and `analysis/src/bin/parse_demo.rs`, `benchmark/src/bin/inspect_garand.rs`, build scripts, and integration-test helpers outside a `#[test]` (including a `*_tests.rs` file under `cfg(all(test, windows))`, which clippy's test exemption does not recognise, `native/src/capture_engine/batch_tests.rs`); the vendored `dem-patch` allows them at its crate root to keep its diff from upstream small. The bins a player or the app runs (`preview_cli`, `dod-studio-cli`, `check_maps`, `check_cfgs`) comply. Locks go through `lock_or_recover` / `read_or_recover` / `write_or_recover`: the `lock-recover` workspace crate (`lock-recover/src/lib.rs`), which `native`, `analysis`, `goldsrc-hooks`, `hl-demo-auditor` and Studio all use (#1377). Debug and test builds unwind, so there one panicking thread poisons the lock and every later `.lock().unwrap()` panics too, which buries the first failure under copies of it. Recover only when the data behind the lock is still valid after a panic mid-update; if it might not be, unwrap with an `#[expect]` saying so and let the panic stand. The wider Rust view is "unwrap is fine where a panic means a bug" (BurntSushi); here release builds abort on a panic and the hook DLL takes the game down with it (CLAUDE.md), so the bar is higher.
- **New types for distinct ideas.** A tick, a frame count and a byte count are all integers; a `Tick(i64)` newtype can't be handed where a byte count goes (C-NEWTYPE). Use one where mixing two numbers up has bitten, or plausibly could.

## 5. Errors

CLAUDE.md has the rules: name what failed, print paths with `.display()`, no panics on bad input, `.catch()` on every `invoke()`. In addition:
- **Don't swallow an error.** `let _ =` and an empty `catch {}` say why the error doesn't matter, in a comment, or the error is logged where the user can see it (`log_markdown`). Two kinds need no comment, because the reason is the same every time and the call shows it (#1180):
  - **A send to a receiver that may be gone**: `let _ = tx.send(..)`, `let _ = app.emit(..)`. A closed channel means the listener finished or the window closed, and there is nobody left to tell. If a dropped message would leave the user waiting or the state wrong, it isn't this case: handle it.
  - **Best-effort cleanup of something we made**: `let _ = std::fs::remove_dir_all(&scratch)`. Failing to delete our own temp file doesn't change the result. Deleting something the user owns is not cleanup: report it.

  Every other `let _ =` (a write, a kill, a flush, any call whose result is a real outcome) keeps its comment or log. `let _ = unused;` to silence a warning isn't an ignored error: delete the unused name (section 7). File, process and write calls outnumber sends and emits among the `let _ =` sites, so cleanup matters as much as channels; `docs/housekeeping.md` section 7 counts the uncommented ones each full pass.
- **One error message per failure**, written where it is detected; callers add context ("while checking take X"), not a second message.
- **New backend code returns a named error type, not `Result<_, String>`.** This holds in `native` and at the public edges of `dod`, `analysis` and `dem-patch`: an enum (`thiserror`-style) whose variants name the failures, with the message written where the error is detected. A `String` error hides the kind of failure, so a caller cannot tell a missing file from a bad demo and falls back to matching on text (#1376). Today's code is mostly `String` (`docs/housekeeping.md` section 7 counts `native`'s each full pass), and it converts over time, one area per PR (#1382); touching a `String` site is a reason to convert it only when the PR already covers that area. The Tauri command boundary still hands the front end text: it converts the error to the one string the user sees there, adding context as the error rises. When the front end has to tell kinds of failure apart (a cancel from a failure), the command rejects with a small serialized struct, `message` plus typed flags, instead of bare text: `MapDownloadError` (`studio/src-tauri/src/map_manager.rs`, #1650) is the pattern.
- **Define errors out of existence where you can** (Ousterhout). An operation whose "error" case is a normal outcome shouldn't have one: deleting a file that is already gone is success, a lookup of a demo with no highlights returns an empty list, not `Err`. Fewer error paths means fewer branches for callers to get wrong.

## 6. Duplication

- **Look before writing.** Search for an existing helper before adding one; the second copy of a check is where the two start to drift.
- **The second time, consider it; the third time, share it.** Two similar blocks can stay if they may change apart. Three become one function.
- **One source of truth for shared values**: a constant the frontend and backend both need is defined once and checked by a test when it has to be mirrored (`HIGHLIGHTS_VERSION` and `scan_version.js` are the pattern).

## 7. Dead code

- **Delete it; don't comment it out.** Git keeps it.
- **No unused parameters, settings, flags or exports.** Before deleting what looks unused, read the `#[cfg]` lines around it (CLAUDE.md, WASM).
- **Temporary code** (a probe, a debug log) is removed in the same PR or lives in `native/examples/`.

## 8. Comments

CLAUDE.md has the rules: comments say why, in the present tense; cite the issue, not a date. In addition, two kinds of comment with different jobs:
- **Interface comments say the contract.** A doc comment says what an item does, what it needs, what it returns, what it can fail with, and any side effect (writes a file, sends an event). That is what the code can't express and a name can't carry (Ousterhout; Rust C-FAILURE: docs cover errors, panics and safety). A reader should be able to use the function from its comment without opening its body. The one-line summary is enough for a small helper; anything with a precondition says so. Which items need one:
  - **Every public item of a library crate** (`analysis`, `dod`, `lock-recover`): their `pub` items are an API other crates build on, which is what rustc's `missing_docs` lint is for; `analysis` and `dod` carry `#![warn(missing_docs)]`, so CI's `-D warnings` gates it (#1813). The vendored `dem-patch` is exempt (its diff from upstream stays small).
  - **In the app crates (`native`, `studio/src-tauri`, `goldsrc-hooks`) and exported JS functions**, any item another module calls, unless its name and types already say everything a caller needs (a plain getter, a thin `invoke` wrapper in `ipc_bridge.js` named after its command). Anything that can fail, has a precondition or has a side effect always gets one. This matches common practice for applications (Google's style guides let an obvious item go without), and new code follows it from its first line.
- **Implementation comments say why, and only where the code isn't obvious.** Inside a function, a comment that restates the next lines ("increment the counter") is noise: a better name or a split fixes that. A comment that says why this way and not the obvious one, which invariant holds, or which bug this guards (with its number) is worth more than the code it sits on. Both sides of the *Clean Code* debate agree on this one.
- **Comments are kept with the code they describe.** Change the code, check the comment, in the same edit. A comment left behind by a rename is the commonest wrong comment here (CLAUDE.md, renames).

## 9. Tests

- **Logic ships with its tests** in the same PR, beside it (Rust `#[cfg(test)]` module, `x.test.js` next to `x.js`).
- **A test's name states the behaviour**: `a_take_rendered_and_deleted_while_capturing_verifies_as_captured`, not `test_verify_2`.
- **One behaviour per test.** A failing test should say what broke without reading its body.
- Fixtures and real demos: CLAUDE.md.

## 10. Changes and PRs

- **One change per PR.** A refactor and a behaviour change go in separate PRs, or at least separate commits, so a reviewer can see that the refactor changed nothing. Google's guidance for review: about 100 changed lines is a comfortable review, about 1,000 is too many; a reviewer may send a PR back to be split.
- **Leave code you touch a little better**, within limits: a clearer local name, a stale comment fixed, a dead line removed can ride along in the PR. A split function, a moved module or a renamed public item is its own commit, or its own PR when it touches more than the files the change already touches.
- **A pure move is exempt from the size guide.** Moving code to a new file or module with no edit to the code itself may be as large as the file it splits, if the PR says it is only a move, the diff shows it (git's move detection, or the same lines under a new path) and the tests pass unchanged. Any change beyond the move goes in another PR, so a reviewer reads either a move or a change, never both (#1180). Not a rewrite of what you didn't need to change. Something noticed but out of scope gets an issue (CLAUDE.md, issues).
- **Follow the surrounding code's style** where these rules are silent. `rustfmt` and Clippy (pinned toolchain, CLAUDE.md) settle Rust formatting.

## Checked by tools

Today, all in CI (#1179):
- `cargo fmt --check` and Clippy with `-D warnings`, which includes `too_many_arguments` at threshold 7 (`clippy.toml`). A function that still needs more carries `#[allow(clippy::too_many_arguments)]` with a one-line reason above it; there is no workspace-wide allow.
- Clippy `unwrap_used` and `expect_used` outside tests (section 4).
- `source-checks/tests/test_attribute_scan.rs` (CLAUDE.md, #743): a `fn` in a `#[cfg(test)] mod` with no `#[test]` that nothing calls fails the build. The heuristic is written at the top of the file.
- Guideline tests for file size, like `main_js_budget.test.js`: `source-checks/tests/file_ceilings.rs` and `studio/src/file_ceilings.test.js` hold a non-test line ceiling per hot file. A prompt to look, not a limit: raise a number with a reason in the PR.
- `source-checks/tests/silent_catches.rs` (#1836): an empty catch handler in any tracked script (`.catch(() => {})` in any of its forms, or a `try`/`catch` block holding nothing or only `return;`) needs a reason comment inside it or after it on the same line (section 5). A fallback value (`.catch(() => null)`) is not a swallow.
- `studio/src/unused_exports.test.js` (#1809, #1828): a JS export no other module imports fails the unit tests. It matches names as words, so a local variable of the same name elsewhere can hide one.
- ESLint on `studio/src` (`npm run lint`, CI job "Frontend lint"): `no-unused-vars` is an error, `max-params` (5) a warning. A leading underscore marks a name taken only to be left out.

Measured, not gated (a warning would fail `-D warnings`): `cognitive_complexity` at Clippy's default threshold of 25 (`clippy.toml`). Run it when touching a long function, or before a refactor PR:

    rustup run 1.98.1 cargo clippy --workspace --all-targets -- -A clippy::all -W clippy::cognitive_complexity

On the day it was added it flagged 23 functions (12 outside `examples/`). Lower `cognitive-complexity-threshold` in `clippy.toml` to see more (15 flagged 81). Turn it on as a CI gate only once the list is short.

Candidates, not yet turned on (lint rules change only with the owner's OK), each enabled by name rather than as a group, since Clippy's `pedantic` group is known for false positives:
- More ESLint rules: `max-params` as an error once its warnings are gone (`docs/housekeeping.md` section 7 counts them), `no-magic-numbers` with the usual 0, 1, -1 and array-index exceptions. Not `max-lines-per-function`: length is the weak signal (section 2).

Everything else here is for review: the person writing the code checks it, and a reviewer (or a review agent) checks it again. Rules that a tool can check should move to the tool over time: a 2026 study of agent instruction files found they help with the conventions an agent can't guess from the code and cost context for everything else, which is why this doc is separate from CLAUDE.md and CLAUDE.md only points here.

## Sources

- [A Philosophy of Software Design vs Clean Code](https://github.com/johnousterhout/aposd-vs-clean-code): Ousterhout and Martin's written exchange (Sept 2024 to Feb 2025) on function length, comments and TDD; sections 1, 2 and 8 take positions from it.
- [Rust API Guidelines checklist](https://rust-lang.github.io/api-guidelines/checklist.html): naming (C-CASE, C-CONV, C-GETTER, C-ITER), types over flags (C-CUSTOM-TYPE, C-NEWTYPE), docs cover failures (C-FAILURE), validate arguments (C-VALIDATE).
- [Google: small CLs](https://google.github.io/eng-practices/review/developer/small-cls.html): sizes, refactors apart from features, what may ride along.
- [Google TypeScript style guide](https://google.github.io/styleguide/tsguide.html) (the JavaScript guide is frozen and points here): casing, descriptive names, no abbreviations.
- [Using unwrap() in Rust is okay](https://burntsushi.net/unwrap/): the mainstream Rust view this doc is stricter than, and why.
- [rustc `missing_docs`](https://doc.rust-lang.org/stable/nightly-rustc/rustc_lint/builtin/static.MISSING_DOCS.html) and [rustdoc's lints](https://doc.rust-lang.org/rustdoc/lints.html): the lint is meant to keep a library well documented; section 8's split between library and app crates follows it.
- [Clippy `fn_params_excessive_bools`](https://rust-lang.github.io/rust-clippy/master/index.html#fn_params_excessive_bools) (default limit 3) and [Against bool parameters](https://learn.microsoft.com/en-us/archive/blogs/twistylittlepassagesallalike/against-bool-parameters): why several bools hide meaning at the call site; section 2's one-flag limit.
- [ESLint `max-params`](https://oxc.rs/docs/guide/usage/linter/rules/eslint/max-params): the default of three.
- Defect-density research as summarised on [embedded.com](https://www.embedded.com/?p=4007519) (Coverity: no correlation between function length and defects) and the [SystemSafety list](https://lists.techfak.uni-bielefeld.de/pipermail/systemsafety/2013-June/000281.html) (complexity correlates, with no usable threshold).
- [Evaluating AGENTS.md](https://arxiviq.substack.com/p/evaluating-agentsmd-are-repository) (Gloaguen et al., arXiv 2602.11988, 2026): instruction files help with non-guessable conventions and otherwise cost more than they return.
