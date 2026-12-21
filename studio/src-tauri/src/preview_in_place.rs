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
//! says why: the `<stem>_preview.dem` copy with a bookmark per highlight that
//! Launch Preview used to patch instead is gone (#2269).

use std::path::Path;
use std::time::{Duration, Instant};

use crate::messages::preview_start::{
    PREVIEW_NEEDS_HOOK_DLL, preview_demo_missing, preview_hook_dll_too_old, preview_path_unplayable,
};

use native::patch::PatcherConfig;
use native::patch::settled_demo::CheckedDemos;
use native::preview_in_place::{
    OPEN_HIGHLIGHTS, hook_plays_other_drives, preview_lines, viewdemo_arg_any_drive,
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

/// The `viewdemo` argument for previewing `demo` in place (the highlights'
/// demo, or its trimmed copy, #207). `Err` is the line saying why the game
/// can't play it: no hook DLL, no such file, an older hook DLL and a demo on
/// another drive, or a path the console can't take (#2269).
pub fn plan(config: &PatcherConfig, dod_dir: &Path, demo: &Path) -> Result<String, String> {
    let Some(dll) = config.goldsrc_hooks_dll() else {
        return Err(PREVIEW_NEEDS_HOOK_DLL.to_string());
    };
    let name = demo_name(demo);
    if !demo.is_file() {
        return Err(preview_demo_missing(&name));
    }
    if let Some(arg) = viewdemo_arg_any_drive(dod_dir, demo, false) {
        return Ok(arg);
    }
    // The DLL file is only read for a demo on another drive.
    let full_path = viewdemo_arg_any_drive(dod_dir, demo, true);
    match full_path {
        Some(arg) if hook_plays_other_drives(&dll) => Ok(arg),
        Some(_) => Err(preview_hook_dll_too_old(&name)),
        None => Err(preview_path_unplayable(&name)),
    }
}

/// `demo`'s file name, for a refusal line.
fn demo_name(demo: &Path) -> String {
    demo.file_name()
        .unwrap_or(demo.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// [`plan`] for the file the game plays for `demo`: a protocol-47 demo's
/// converted copy, made now if there is none yet, since `viewdemo` refuses
/// the original (#1549, `protocol48_demos`). Nothing is converted without the
/// hook DLL or the demo. `Err` when the game can't play it, as [`plan`] says,
/// or when a protocol-47 demo's copy can't be made: the preview must not
/// start.
pub fn plan_playable(
    app: &tauri::AppHandle,
    config: &PatcherConfig,
    dod_dir: &Path,
    demo: &Path,
) -> Result<String, String> {
    if config.goldsrc_hooks_dll().is_none() {
        return Err(PREVIEW_NEEDS_HOOK_DLL.to_string());
    }
    if !demo.is_file() {
        return Err(preview_demo_missing(demo_name(demo)));
    }
    let playing = crate::protocol48_demos::for_preview(app, demo)?;
    let arg = plan(config, dod_dir, &playing.file)?;
    // Only a copy the game is really sent says so.
    if playing.is_copy {
        crate::protocol48_demos::preview_plays_copy(app, &playing.file);
    }
    Ok(arg)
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
