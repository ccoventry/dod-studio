//! The crashes Studio asks the user to report (`native::problem_report::
//! crash_notices`): a look when Studio starts or comes back to the front,
//! the user's answer to one, and whether to be asked at all. Nothing here
//! sends anything; Review opens Help > Report a problem filled in.

use std::path::Path;
use std::sync::Mutex;

use lock_recover::lock_or_recover;
use native::problem_report::crash_notices::{
    self as notices, CrashNotice, CrashNoticeState, CrashPrompt,
};
use serde::Serialize;

use crate::messages::report as msg;

/// Held across each command's read, change and save of the state file, so a
/// look that runs while the user answers can't save over their answer.
static STATE_LOCK: Mutex<()> = Mutex::new(());

/// What the page shows: whether to ask, and the crashes waiting, oldest
/// first.
#[derive(Serialize)]
pub struct CrashNotices {
    prompt: CrashPrompt,
    pending: Vec<CrashNotice>,
}

/// The saved state. A file that isn't one is logged and starts afresh; one
/// that couldn't be read is logged and the command stops, saving nothing.
fn load(path: &Path) -> Result<CrashNoticeState, String> {
    match notices::load_or_start_afresh(path) {
        Ok((state, error)) => {
            if let Some(e) = error {
                native::log_markdown(&msg::crash_notices_unreadable(&e));
            }
            Ok(state)
        }
        Err(e) => {
            native::log_markdown(&msg::crash_notices_not_read(&e));
            Err(e.to_string())
        }
    }
}

/// Saves `state`, logging a failure, which goes back to the page as text.
fn save(path: &Path, state: &CrashNoticeState) -> Result<(), String> {
    notices::save_state(path, state).map_err(|e| {
        native::log_markdown(&msg::crash_notices_failed(&e));
        e.to_string()
    })
}

/// Looks for crashes since the last look and returns what is waiting. The
/// first look ever only notes the time. Reads the dump folders and logs, so
/// off the window's thread.
#[tauri::command(async)]
pub fn crash_notices() -> Result<CrashNotices, String> {
    let _held = lock_or_recover(&STATE_LOCK);
    let path = notices::state_path();
    let mut state = load(&path)?;
    let new = notices::look_now(&mut state, &crate::report_cmd::sources());
    save(&path, &state)?;
    if new > 0 {
        native::log_markdown(&msg::crashes_found(new, state.pending.len()));
    }
    Ok(CrashNotices {
        prompt: state.prompt,
        pending: state.pending,
    })
}

/// The user reviewed the crash `id`: it is not asked about again.
#[tauri::command(async)]
pub fn dismiss_crash_notice(id: String) -> Result<(), String> {
    let _held = lock_or_recover(&STATE_LOCK);
    let path = notices::state_path();
    let mut state = load(&path)?;
    if notices::dismiss(&mut state, &id) {
        save(&path, &state)?;
        native::log_markdown(&msg::crash_notice_dismissed(&id));
    }
    Ok(())
}

/// Whether to ask about crashes; off drops what is waiting.
#[tauri::command(async)]
pub fn set_crash_prompt(prompt: CrashPrompt) -> Result<(), String> {
    let _held = lock_or_recover(&STATE_LOCK);
    let path = notices::state_path();
    let mut state = load(&path)?;
    notices::set_prompt(&mut state, prompt);
    save(&path, &state)?;
    native::log_markdown(&msg::crash_prompt_set(prompt));
    Ok(())
}
