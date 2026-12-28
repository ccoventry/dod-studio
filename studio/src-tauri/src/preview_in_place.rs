//! Launch Preview (#434, step 2), the Studio half.
//!
//! The game runs with the goldsrc-hooks DLL and reaches the demo by a
//! relative path, or by its full path on another drive with a hook DLL from
//! #779 on (`native::preview_in_place`); Launch Preview plays the original
//! demo and opens the in-game DoD Studio window's Highlights tab, which lists
//! the highlights with Go (#565). Nothing is written to disk, except for a
//! protocol-47 demo, which `viewdemo` refuses: it plays from a converted copy
//! in Studio's own folder (#1549, `protocol48_demos`). A demo the game can't
//! reach, or a game without the hook DLL, gets no preview, and the refusal
//! says why (#2269).

use std::path::Path;
use std::time::{Duration, Instant};

use crate::demo_preview::PreviewError;
use crate::messages::preview_start::{
    preview_copy_hook_dll_too_old, preview_copy_name_unplayable, preview_copy_unplayable,
    preview_demo_missing, preview_hook_dll_too_old, preview_path_unplayable,
};

use native::patch::PatcherConfig;
use native::patch::protocol47::CONVERTED_SUFFIX;
use native::patch::settled_demo::CheckedDemos;
use native::patch::trimmed_copies::COPY_SUFFIX as TRIMMED_SUFFIX;
use native::preview_in_place::{
    MAX_DEMO_ARG, OPEN_HIGHLIGHTS, hook_plays_other_drives, is_full_path_arg, preview_lines,
    viewdemo_arg_any_drive,
};
use native::sys::game_remote::{Sent, send_console_commands};
use tauri::Emitter;

use crate::hand_over::{NotSent, send_checked};

/// How long a launched game has to open its command pipe.
const PIPE_WAIT: Duration = Duration::from_secs(90);
/// After the pipe answers, how long before the window is opened: the pipe
/// opens while the engine is still starting.
const SETTLE: Duration = Duration::from_secs(5);
/// After `viewdemo`, how long before the Highlights tab is opened. With
/// `ds_ui_viewdemo_in_panel 1`, `viewdemo` opens the window on its
/// Playback tab a frame after the command runs, so a tab command sent in
/// the same message loses to it.
const TAB_AFTER: Duration = Duration::from_secs(3);

/// Which file a refusal names: the demo the player picked, or Studio's own
/// copy of it (trimmed, #207, or converted, #1549), which the player can't
/// move, with the characters Studio adds to the demo's name for that copy
/// ([`added_to_name`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown<'a> {
    Demo,
    CopyOf(&'a Path, usize),
}

impl Shown<'_> {
    /// The name the line gives: the picked demo's, for a copy too.
    fn name(self, demo: &Path) -> String {
        let named = match self {
            Shown::Demo => demo,
            Shown::CopyOf(original, _) => original,
        };
        named
            .file_name()
            .unwrap_or(named.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    /// The folder Studio keeps the copy `demo` in, for a copy's line.
    fn folder(demo: &Path) -> String {
        demo.parent().unwrap_or(demo).display().to_string()
    }

    fn too_old(self, demo: &Path) -> String {
        match self {
            Shown::Demo => preview_hook_dll_too_old(self.name(demo)),
            Shown::CopyOf(..) => preview_copy_hook_dll_too_old(self.name(demo), Self::folder(demo)),
        }
    }

    /// Why the game can't play `demo`, a path the console can't take. For
    /// Studio's copy, [`copy_fault`] says whether the demo's name (a trimmed
    /// copy keeps it, #207), the hook DLL or the copy's folder is at fault.
    fn unplayable(self, demo: &Path, dod_dir: &Path, dll: &Path) -> String {
        let Shown::CopyOf(_, added) = self else {
            return preview_path_unplayable(self.name(demo));
        };
        let folder_arg = demo
            .parent()
            .and_then(|folder| viewdemo_arg_any_drive(dod_dir, folder, true));
        match copy_fault(folder_arg.as_deref(), added, || {
            hook_plays_other_drives(dll)
        }) {
            CopyFault::Name => preview_copy_name_unplayable(self.name(demo)),
            CopyFault::OldDll => self.too_old(demo),
            CopyFault::Folder => preview_copy_unplayable(self.name(demo), Self::folder(demo)),
        }
    }
}

/// What keeps the game from playing Studio's copy of a demo.
#[derive(Debug, PartialEq, Eq)]
enum CopyFault {
    /// Its name, the demo's own: renaming the demo fixes it.
    Name,
    /// The hook DLL is older than #779, and the copy's folder is on another
    /// drive.
    OldDll,
    /// Its folder, which no name of the demo's fixes.
    Folder,
}

/// [`CopyFault`] from the copy's folder as a `viewdemo` argument (`None`
/// when the console can't take it), the characters Studio adds to the
/// demo's name for the copy, and whether the hook DLL plays another drive's
/// demo (read only for a folder on another drive with room for a name). The
/// folder is at fault when not even a one-character demo name would fit:
/// the folder, a `/`, the name and what Studio adds, within [`MAX_DEMO_ARG`].
fn copy_fault(
    folder_arg: Option<&str>,
    added: usize,
    plays_other_drives: impl FnOnce() -> bool,
) -> CopyFault {
    let Some(arg) = folder_arg else {
        return CopyFault::Folder;
    };
    if arg.len() + "/x".len() + added > MAX_DEMO_ARG {
        return CopyFault::Folder;
    }
    if is_full_path_arg(arg) && !plays_other_drives() {
        return CopyFault::OldDll;
    }
    CopyFault::Name
}

/// The characters Studio adds to a demo's name for its copy: `_trimmed` for
/// a trimmed copy (#207) and the converted suffix for a converted one
/// (#1549), both for a trimmed copy that is then converted. A converted
/// copy's name is the demo's made safe (`playdemo_safe_stem`), which never
/// lengthens it.
fn added_to_name(trimmed: bool, converted: bool) -> usize {
    let trimmed = if trimmed { TRIMMED_SUFFIX.len() } else { 0 };
    let converted = if converted { CONVERTED_SUFFIX.len() } else { 0 };
    trimmed + converted
}

/// Which file a refusal of the preview of `original` names: Studio's own copy
/// when the game plays its trimmed copy (#207) or a converted copy (#1549).
fn shown_for(original: &Path, trimmed: bool, converted: bool) -> Shown<'_> {
    if trimmed || converted {
        Shown::CopyOf(original, added_to_name(trimmed, converted))
    } else {
        Shown::Demo
    }
}

/// How the game reaches a demo it can open.
#[derive(Debug, PartialEq, Eq)]
enum Reach {
    /// By this `viewdemo` argument.
    Arg(String),
    /// By its full path, but the hook DLL is older than #779 and can't.
    TooOldDll,
    /// Not at all: a path the console can't take, or a network path.
    Unreachable,
}

/// [`Reach`] from the demo's path relative to the game's folder and its full
/// path (`native::preview_in_place::viewdemo_arg_any_drive`), each `None`
/// when there is none the console takes. `plays_other_drives` reads the hook
/// DLL, so it is asked only for a demo with no relative path.
fn reach(
    relative: Option<String>,
    full_path: Option<String>,
    plays_other_drives: impl FnOnce() -> bool,
) -> Reach {
    if let Some(arg) = relative {
        return Reach::Arg(arg);
    }
    match full_path {
        Some(arg) if plays_other_drives() => Reach::Arg(arg),
        Some(_) => Reach::TooOldDll,
        None => Reach::Unreachable,
    }
}

/// The `viewdemo` argument for previewing `demo` in place with the hook DLL
/// `dll`. `Err` is the line saying why the game can't play it: no such file,
/// an older hook DLL and a demo on another drive, or a path the console
/// can't take (#2269). `shown` says which file the line names.
fn plan(dll: &Path, dod_dir: &Path, demo: &Path, shown: Shown<'_>) -> Result<String, String> {
    if !demo.is_file() {
        return Err(preview_demo_missing(shown.name(demo)));
    }
    let relative = viewdemo_arg_any_drive(dod_dir, demo, false);
    let full_path = match relative {
        Some(_) => None,
        None => viewdemo_arg_any_drive(dod_dir, demo, true),
    };
    match reach(relative, full_path, || hook_plays_other_drives(dll)) {
        Reach::Arg(arg) => Ok(arg),
        Reach::TooOldDll => Err(shown.too_old(demo)),
        Reach::Unreachable => Err(shown.unplayable(demo, dod_dir, dll)),
    }
}

/// What Launch Preview sends the game: the `viewdemo` argument, and whether
/// it plays a converted copy, which the page is told once the preview starts
/// (`demo_preview`).
pub struct PlayablePreview {
    pub arg: String,
    pub converted: bool,
}

/// [`plan`] for the file the game plays for the demo `original`: its trimmed
/// copy `trimmed` (#207) when there is one, and a protocol-47 demo's converted
/// copy, made now if there is none yet, since `viewdemo` refuses the original
/// (#1549, `protocol48_demos`); that copy is pinned for the game. `dll` is
/// the hook DLL the game runs with (`demo_preview::needs_hook_dll`). Nothing
/// is converted without the demo. `Err` is a refusal, logged once: the game
/// can't play it, as [`plan`] says, or a protocol-47 demo's copy can't be
/// made (logged there). The preview must not start.
pub fn plan_playable(
    app: &tauri::AppHandle,
    dll: &Path,
    dod_dir: &Path,
    original: &Path,
    trimmed: Option<&Path>,
) -> Result<PlayablePreview, PreviewError> {
    let demo = trimmed.unwrap_or(original);
    if !demo.is_file() {
        let shown = shown_for(original, trimmed.is_some(), false);
        return Err(PreviewError::refused(preview_demo_missing(
            shown.name(demo),
        )));
    }
    let playing =
        crate::protocol48_demos::for_preview(app, demo).map_err(PreviewError::refused_logged)?;
    let shown = shown_for(original, trimmed.is_some(), playing.is_copy);
    let arg = plan(dll, dod_dir, &playing.file, shown).map_err(PreviewError::refused)?;
    if playing.is_copy {
        crate::protocol48_demos::pin_preview_copy(&playing.file);
    }
    Ok(PlayablePreview {
        arg,
        converted: playing.is_copy,
    })
}

/// Starts the game, then, once it takes commands, plays the original demo and
/// opens the Highlights tab.
///
/// Not `+viewdemo` on the launch line: the engine cuts its command line at
/// every '-', and a relative path to a demo elsewhere almost always has one
/// ("Half-Life", "dod-studio", most demo names). Over the pipe, the line is
/// the console's own, where a quoted argument keeps its dashes.
///
/// `originals` is checked once more before the game is sent the demo: when it
/// changed while the game started, nothing is sent and a toast says why.
pub fn launch(
    app: tauri::AppHandle,
    config: &PatcherConfig,
    arg: &str,
    originals: CheckedDemos,
) -> Result<(), String> {
    // One read of the games before the launch, for the watcher and the pipe.
    let before_launch = native::sys::process::games();
    let before: Vec<u32> = before_launch.iter().map(|g| g.pid).collect();
    let mut cmd = config.build_hlae_process("");
    native::tool_versions::log_hlae_launch(config);
    native::problem_report::console_log::note_launch(std::path::Path::new(&config.game_path));
    let launcher = native::sys::launcher::Launcher::spawn(&mut cmd)
        .map_err(crate::messages::failed_to_launch_hlae_for_preview)?;
    native::log_markdown(&crate::messages::preview::preview_launched_in_place(arg));
    crate::launch_error_boxes::watch_for_error_dialogs(app.clone(), launcher, before_launch);
    let lines = preview_lines(arg);
    std::thread::spawn(move || match send_when_ready(&before, &lines, &originals) {
        Ok(Some(pid)) => open_highlights_later(pid),
        Ok(None) => {}
        Err(line) => {
            let _ = app.emit("external_error", line);
        }
    });
    Ok(())
}

/// Opens the Highlights tab in `pid`'s game once `viewdemo` has opened the
/// window (`TAB_AFTER`).
fn open_highlights_later(pid: u32) {
    std::thread::sleep(TAB_AFTER);
    let sent = send_console_commands(pid, &[OPEN_HIGHLIGHTS.to_string()]);
    native::log_markdown(&crate::messages::preview::preview_sent_to_game(
        OPEN_HIGHLIGHTS,
        pid,
        &sent,
    ));
}

/// Logs that the preview isn't started, as `line` says.
fn log_refusal(line: &String) {
    native::log_markdown(&crate::messages::preview_start::preview_not_started(line));
}

/// Sends the preview to a running game. `Ok(Some(line))` when one took it,
/// `Ok(None)` when none takes commands. `Err` when it can't be sent to, or
/// (logged) when one of `originals` isn't the file that was checked any more.
pub fn send_to_running(
    pids: &[u32],
    arg: &str,
    originals: &CheckedDemos,
) -> Result<Option<String>, String> {
    let lines = preview_lines(arg);
    let viewdemo = lines.last().cloned().unwrap_or_default();
    for &pid in pids {
        match send_checked(pid, &lines, originals) {
            Err(NotSent::Refused(line)) => {
                log_refusal(&line);
                return Err(line);
            }
            Err(NotSent::Failed(e)) => {
                return Err(crate::messages::failed_to_send_to_running_game(e));
            }
            Ok(Sent::Delivered) => {
                native::log_markdown(&crate::messages::preview::preview_sent_to_running_game(
                    &viewdemo, pid,
                ));
                std::thread::spawn(move || open_highlights_later(pid));
                return Ok(Some(viewdemo));
            }
            Ok(Sent::NotListening) => continue,
        }
    }
    Ok(None)
}

/// Waits for the game launched after `before` was listed to open its pipe,
/// then sends it `lines`. `Ok` is the game's pid, or `None` when they couldn't
/// be sent; `Err` when one of `originals` isn't the file that was checked any
/// more, and nothing was sent. All three are logged.
fn send_when_ready(
    before: &[u32],
    lines: &[String],
    originals: &CheckedDemos,
) -> Result<Option<u32>, String> {
    let started = Instant::now();
    while started.elapsed() < PIPE_WAIT {
        std::thread::sleep(Duration::from_millis(500));
        let fresh: Vec<u32> = crate::game_process_manager::running_game_pids()
            .into_iter()
            .filter(|pid| !before.contains(pid))
            .collect();
        for pid in fresh {
            // An empty message checks the pipe without running anything.
            if matches!(send_console_commands(pid, &[]), Ok(Sent::Delivered)) {
                // The pipe opens before the hook has wrapped `viewdemo`, which
                // is what lets the Highlights tab know the demo.
                std::thread::sleep(SETTLE);
                return send_to_started(pid, lines, originals);
            }
        }
    }
    native::log_markdown(crate::messages::preview::PREVIEW_PIPE_NEVER_OPENED);
    Ok(None)
}

/// [`send_when_ready`]'s send, to the game `pid` it waited for.
fn send_to_started(
    pid: u32,
    lines: &[String],
    originals: &CheckedDemos,
) -> Result<Option<u32>, String> {
    let sent = send_checked(pid, lines, originals);
    if let Err(NotSent::Refused(line)) = sent {
        log_refusal(&line);
        return Err(line);
    }
    native::log_markdown(&crate::messages::preview::preview_sent_to_game(
        lines.join("; "),
        pid,
        &sent,
    ));
    Ok(matches!(sent, Ok(Sent::Delivered)).then_some(pid))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::test_support::{CheckedDemo, FakeGame};

    #[test]
    fn a_demo_replaced_before_it_goes_to_the_open_game_stops_the_preview() {
        let demo = CheckedDemo::new("preview_open_game");
        let game = FakeGame::start();
        demo.replace();
        let line = send_to_running(&[game.pid], "a", &demo.originals).unwrap_err();
        assert!(line.starts_with("a.dem could not be read"), "{line}");
        assert_eq!(game.received(), "");
    }

    #[test]
    fn a_demo_replaced_while_the_game_starts_stops_the_preview() {
        let demo = CheckedDemo::new("preview_started_game");
        let game = FakeGame::start();
        demo.replace();
        let sent = send_to_started(game.pid, &["viewdemo a".to_string()], &demo.originals);
        let line = sent.unwrap_err();
        assert!(line.starts_with("a.dem could not be read"), "{line}");
        assert_eq!(game.received(), "");
    }

    #[test]
    fn a_started_game_is_sent_the_preview_of_an_unchanged_demo() {
        let demo = CheckedDemo::new("preview_started_same");
        let game = FakeGame::start();
        let sent = send_to_started(game.pid, &["viewdemo a".to_string()], &demo.originals);
        assert_eq!(sent, Ok(Some(game.pid)));
        assert_eq!(game.received(), "viewdemo a\n");
    }
}

/// Each reason Launch Preview refuses a demo (#2269), and the two ways it
/// plays one.
#[cfg(test)]
mod plan_tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_relative_path_plays_without_reading_the_dll() {
        let read = std::cell::Cell::new(false);
        let got = reach(Some("../demos/a".into()), None, || {
            read.set(true);
            true
        });
        assert_eq!(got, Reach::Arg("../demos/a".into()));
        assert!(!read.get(), "the DLL is read only for another drive");
    }

    #[test]
    fn another_drive_plays_by_its_full_path_with_a_current_dll() {
        let got = reach(None, Some("D:/demos/a".into()), || true);
        assert_eq!(got, Reach::Arg("D:/demos/a".into()));
    }

    #[test]
    fn another_drive_with_an_older_dll_is_too_old() {
        assert_eq!(
            reach(None, Some("D:/demos/a".into()), || false),
            Reach::TooOldDll
        );
    }

    #[test]
    fn no_path_the_console_takes_is_unreachable() {
        assert_eq!(reach(None, None, || true), Reach::Unreachable);
    }

    /// A game folder `dod` in a scratch folder, a stand-in hook DLL, and a
    /// demo at `rel` under the scratch folder.
    fn setup(tag: &str, rel: &str) -> (Scratch, std::path::PathBuf, std::path::PathBuf) {
        let root = Scratch::new(format_args!("plan_{tag}"));
        let dod = root.join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        let dll = root.join("hooks.dll");
        std::fs::write(&dll, b"dll").unwrap();
        let demo = root.join(rel);
        std::fs::create_dir_all(demo.parent().unwrap()).unwrap();
        std::fs::write(&demo, b"HLDEMO").unwrap();
        (root, dod, demo)
    }

    #[test]
    fn a_demo_beside_the_game_folder_plays() {
        let (root, dod, demo) = setup("plays", "demos/a.dem");
        let got = plan(&root.join("hooks.dll"), &dod, &demo, Shown::Demo);
        assert_eq!(got, Ok("../demos/a".to_string()));
    }

    #[test]
    fn a_missing_demo_is_refused() {
        let (root, dod, demo) = setup("missing", "demos/a.dem");
        std::fs::remove_file(&demo).unwrap();
        let line = plan(&root.join("hooks.dll"), &dod, &demo, Shown::Demo).unwrap_err();
        assert_eq!(line, preview_demo_missing("a.dem"));
    }

    #[test]
    fn a_path_with_an_accented_letter_is_refused() {
        let (root, dod, demo) = setup("accent", "Grüße/a.dem");
        let line = plan(&root.join("hooks.dll"), &dod, &demo, Shown::Demo).unwrap_err();
        assert_eq!(line, preview_path_unplayable("a.dem"));
    }

    #[test]
    fn a_path_over_the_engines_buffer_is_refused() {
        let long = format!("{}/{}/a.dem", "d".repeat(130), "e".repeat(130));
        let (root, dod, demo) = setup("long", &long);
        let line = plan(&root.join("hooks.dll"), &dod, &demo, Shown::Demo).unwrap_err();
        assert_eq!(line, preview_path_unplayable("a.dem"));
    }

    /// The file a refusal names: Studio's copy for a trimmed or converted one.
    #[test]
    fn a_refusal_names_studios_copy_only_for_a_copy() {
        let original = std::path::Path::new("D:/demos/match.dem");
        assert_eq!(shown_for(original, false, false), Shown::Demo);
        assert_eq!(
            shown_for(original, true, false),
            Shown::CopyOf(original, TRIMMED)
        );
        assert_eq!(
            shown_for(original, false, true),
            Shown::CopyOf(original, CONVERTED)
        );
        assert_eq!(
            shown_for(original, true, true),
            Shown::CopyOf(original, TRIMMED + CONVERTED)
        );
    }

    /// A trimmed copy keeps the demo's own name (#207): a name the console
    /// can't take is the demo's to rename, whatever folder the copy is in.
    #[test]
    fn a_copy_refused_for_its_name_says_to_rename_the_demo() {
        let (root, dod, copy) = setup("copyname", "copies/Grüße_trimmed.dem");
        let original = std::path::Path::new("D:/demos/Grüße.dem");
        let line = plan(
            &root.join("hooks.dll"),
            &dod,
            &copy,
            Shown::CopyOf(original, TRIMMED),
        )
        .unwrap_err();
        assert_eq!(line, preview_copy_name_unplayable("Grüße.dem"));
    }

    /// A copy whose name fits the console on its own but not after Studio's
    /// folder is still the name's fault when the folder alone is reachable.
    #[test]
    fn a_copy_refused_for_its_long_name_says_to_rename_the_demo() {
        let stem = "d".repeat(230);
        let (root, dod, copy) = setup("copylong", &format!("copies/{stem}_trimmed.dem"));
        let original_path = format!("D:/demos/{stem}.dem");
        let original = std::path::Path::new(&original_path);
        let line = plan(
            &root.join("hooks.dll"),
            &dod,
            &copy,
            Shown::CopyOf(original, TRIMMED),
        )
        .unwrap_err();
        assert_eq!(line, preview_copy_name_unplayable(format!("{stem}.dem")));
    }

    /// What Studio adds to a demo's name for a trimmed copy, and for a
    /// converted one.
    const TRIMMED: usize = TRIMMED_SUFFIX.len();
    const CONVERTED: usize = CONVERTED_SUFFIX.len();

    /// A copy folder as a relative `viewdemo` argument of `len` characters.
    fn folder_of(len: usize) -> String {
        format!("../{}", "f".repeat(len - "../".len()))
    }

    #[test]
    fn a_copy_folder_the_game_reaches_with_room_blames_the_name() {
        assert_eq!(
            copy_fault(Some("../copies/v1"), TRIMMED, || false),
            CopyFault::Name
        );
    }

    /// The folder, a `/`, a one-character name and `_trimmed` just fit.
    #[test]
    fn a_copy_folder_with_room_for_a_one_character_name_blames_the_name() {
        let folder = folder_of(MAX_DEMO_ARG - "/x".len() - TRIMMED);
        assert_eq!(copy_fault(Some(&folder), TRIMMED, || true), CopyFault::Name);
    }

    #[test]
    fn a_copy_folder_with_no_room_for_a_name_is_the_folders_fault() {
        let folder = folder_of(MAX_DEMO_ARG - "/x".len() - TRIMMED + 1);
        assert_eq!(
            copy_fault(Some(&folder), TRIMMED, || true),
            CopyFault::Folder
        );
    }

    #[test]
    fn a_copy_folder_the_console_cant_take_is_the_folders_fault() {
        assert_eq!(copy_fault(None, TRIMMED, || true), CopyFault::Folder);
    }

    #[test]
    fn a_copy_folder_on_another_drive_with_an_older_dll_is_too_old() {
        assert_eq!(
            copy_fault(Some("D:/copies/v1"), TRIMMED, || false),
            CopyFault::OldDll
        );
    }

    #[test]
    fn a_copy_folder_on_another_drive_with_a_current_dll_blames_the_name() {
        assert_eq!(
            copy_fault(Some("D:/copies/v1"), TRIMMED, || true),
            CopyFault::Name
        );
    }

    /// No room for a name is the folder's fault, whatever the hook DLL, so
    /// the player isn't sent to update a DLL that wouldn't help.
    #[test]
    fn a_full_copy_folder_on_another_drive_is_the_folders_fault() {
        let folder = format!("D:/{}", "f".repeat(MAX_DEMO_ARG - "D:/".len()));
        assert_eq!(
            copy_fault(Some(&folder), TRIMMED, || false),
            CopyFault::Folder
        );
    }

    #[test]
    fn studio_adds_its_suffixes_to_a_copys_name() {
        assert_eq!(added_to_name(true, true), TRIMMED + CONVERTED);
    }

    /// A converted copy's name is the demo's, made safe, plus `_p48`, so a
    /// folder with room for `x_p48` but not `x_trimmed` still blames the name.
    #[test]
    fn a_converted_copy_counts_only_its_own_suffix() {
        let folder = folder_of(MAX_DEMO_ARG - "/x".len() - CONVERTED);
        let added = added_to_name(false, true);
        assert_eq!(copy_fault(Some(&folder), added, || true), CopyFault::Name);
    }

    /// A copy folder a few characters short of the limit: renaming the demo
    /// can't help, so the line names the folder.
    #[test]
    fn a_copy_folder_near_the_limit_names_the_folder() {
        let folder = format!("{}/{}", "f".repeat(120), "g".repeat(108));
        let (root, dod, copy) = setup("copyfolder", &format!("{folder}/a_trimmed.dem"));
        let original = std::path::Path::new("D:/demos/a.dem");
        let line = plan(
            &root.join("hooks.dll"),
            &dod,
            &copy,
            Shown::CopyOf(original, TRIMMED),
        )
        .unwrap_err();
        assert_eq!(
            line,
            preview_copy_unplayable("a.dem", copy.parent().unwrap().display())
        );
    }

    /// Studio's own copy in a folder the game can't reach: the line names the
    /// picked demo and the copy's folder, and gives no advice to move it.
    #[test]
    fn studios_own_copy_out_of_reach_names_the_picked_demo() {
        let (root, dod, copy) = setup("copy", "Grüße/a_trimmed.dem");
        let original = std::path::Path::new("D:/demos/match.dem");
        let line = plan(
            &root.join("hooks.dll"),
            &dod,
            &copy,
            Shown::CopyOf(original, TRIMMED),
        )
        .unwrap_err();
        assert_eq!(
            line,
            preview_copy_unplayable("match.dem", copy.parent().unwrap().display())
        );
    }
}
