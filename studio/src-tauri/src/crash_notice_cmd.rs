//! The crashes Studio asks the user to report (`native::problem_report::
//! crash_notices`): a look when Studio starts or comes back to the front,
//! the user's answer to one, and whether to be asked at all. Nothing here
//! sends anything; Review opens Help > Report a problem filled in.

use native::problem_report::crash_notices::{self as notices, CrashNotice, CrashPrompt};
use serde::Serialize;

use crate::messages::report as msg;

/// What the page shows: whether to ask, and the crashes waiting, oldest
/// first.
#[derive(Serialize)]
pub struct CrashNotices {
    prompt: CrashPrompt,
    pending: Vec<CrashNotice>,
}

/// Saves `state`, logging a failure, which goes back to the page as text.
fn save(path: &std::path::Path, state: &notices::CrashNoticeState) -> Result<(), String> {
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
    let path = notices::state_path();
    let mut state = notices::load_state(&path);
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

/// The user reviewed or set aside the crash `id`: it is not asked about
/// again.
#[tauri::command(async)]
pub fn dismiss_crash_notice(id: String) -> Result<(), String> {
    let path = notices::state_path();
    let mut state = notices::load_state(&path);
    if notices::dismiss(&mut state, &id) {
        save(&path, &state)?;
        native::log_markdown(&msg::crash_notice_dismissed(&id));
    }
    Ok(())
}

/// Whether to ask about crashes; off drops what is waiting.
#[tauri::command(async)]
pub fn set_crash_prompt(prompt: CrashPrompt) -> Result<(), String> {
    let path = notices::state_path();
    let mut state = notices::load_state(&path);
    notices::set_prompt(&mut state, prompt);
    save(&path, &state)?;
    native::log_markdown(&msg::crash_prompt_set(prompt));
    Ok(())
}
