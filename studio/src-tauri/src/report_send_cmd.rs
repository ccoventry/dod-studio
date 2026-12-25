//! Help > Report a problem's Send to DoD Studio (#2147): getting a report
//! ready to look at, sending the one the user looked at, and the ones that
//! are still waiting. The rules live in `native::problem_report`; these
//! commands check the files, send progress and write the activity log.
//!
//! A report leaves this PC only from [`deliver`], and only once the user
//! pressed Send on it: at once, on Try now, or when Studio next starts.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use lock_recover::lock_or_recover;
use native::problem_report::envelope::{ReportId, ReportKind, ReportPlace};
use native::problem_report::outbox::{Outbox, WaitingReport};
use native::problem_report::outgoing::{OutgoingReport, ReadyFolder, ReadyReport};
use native::problem_report::relay::{self, SendOutcome};
use native::problem_report::{Identity, ReportVersions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::messages::report as msg;
use crate::report_cmd;

/// The upload's progress event: [`SendProgress`].
const PROGRESS_EVENT: &str = "report_send_progress";
/// At most one progress event this often (CLAUDE.md, ~30 a second).
const PROGRESS_EVERY_MS: u128 = 33;

/// Held while a report is sent, so the start's sending and the user's never
/// send one report twice at once.
static SENDING: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize)]
struct SendProgress {
    sent_bytes: u64,
    total_bytes: u64,
}

/// What the dialog asks to send.
#[derive(Deserialize)]
pub struct SendRequest {
    report_text: String,
    kind: ReportKind,
    place: Option<ReportPlace>,
    versions: ReportVersions,
    paths: Vec<PathBuf>,
}

/// What the start's sending did.
#[derive(Default, Serialize)]
pub struct StartSending {
    sent: Vec<WaitingReport>,
    /// Waited too long and were removed unsent.
    dropped: Vec<WaitingReport>,
}

/// Gets a report ready and returns what is in it. Nothing is sent. Each file
/// must still be one the dialog may attach; when one is not, the error names
/// it. Sends `report_progress` as it goes and logs its start and end.
#[tauri::command]
pub async fn prepare_report(app: AppHandle, request: SendRequest) -> Result<ReadyReport, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let files = report_cmd::files_still_there(&request.paths)?;
        native::log_markdown(&msg::readying(files.len()));
        let started = Instant::now();
        let report = OutgoingReport {
            report_text: &request.report_text,
            kind: request.kind,
            place: request.place,
            versions: &request.versions,
            files: &files,
            identity: &Identity::for_this_pc(),
        };
        let ready =
            ReadyFolder::for_this_pc().prepare(&report, &mut report_cmd::progress_events(&app));
        match ready {
            Ok(ready) => {
                native::log_markdown(&msg::ready(&ready, started.elapsed().as_secs_f64()));
                Ok(ready)
            }
            Err(e) => {
                native::log_markdown(&msg::not_ready(&e));
                Err(e.to_string())
            }
        }
    }))
    .await
}

/// Removes the report that is ready: the user chose not to send it, or
/// changed the form.
#[tauri::command(async)]
pub fn discard_ready_report() -> Result<(), String> {
    ReadyFolder::for_this_pc().clear().map_err(|e| {
        native::log_markdown(&msg::ready_not_removed(&e));
        e.to_string()
    })
}

/// Sends the report `id`, which must be the one that is ready. It goes in the
/// outbox first and stays there unless it arrives, or the relay refuses it
/// for good (the dialog still has it then).
#[tauri::command]
pub async fn send_ready_report(app: AppHandle, id: ReportId) -> Result<SendOutcome, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let url = relay_url()?;
        let _held = lock_or_recover(&SENDING);
        let (ready, outbox) = (ReadyFolder::for_this_pc(), Outbox::for_this_pc());
        let envelope = ready.envelope(&id).map_err(logged)?;
        outbox.keep(&id, &envelope).map_err(logged)?;
        if let Err(e) = ready.clear() {
            native::log_markdown(&msg::ready_not_removed(&e));
        }
        let outcome = deliver(&app, &url, &outbox, &id, &envelope);
        if matches!(outcome, SendOutcome::Refused { .. }) {
            outbox.remove(&id).map_err(logged)?;
        }
        Ok(outcome)
    }))
    .await
}

/// Sends the waiting report `id` now. One that is no longer waiting has just
/// been sent by the start's sending, which this waits for.
#[tauri::command]
pub async fn send_waiting_report(app: AppHandle, id: ReportId) -> Result<SendOutcome, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let url = relay_url()?;
        let _held = lock_or_recover(&SENDING);
        let outbox = Outbox::for_this_pc();
        if !outbox.holds(&id) {
            return Ok(SendOutcome::Sent);
        }
        let envelope = outbox.read(&id).map_err(logged)?;
        Ok(deliver(&app, &url, &outbox, &id, &envelope))
    }))
    .await
}

/// The reports the user sent that haven't arrived yet, oldest first.
#[tauri::command(async)]
pub fn waiting_reports() -> Vec<WaitingReport> {
    Outbox::for_this_pc().waiting()
}

/// Removes the waiting report `id`, so it is never sent. Doesn't wait for a
/// sending that is running: one that has started can't be called back.
#[tauri::command(async)]
pub fn delete_waiting_report(id: ReportId) -> Result<(), String> {
    Outbox::for_this_pc().remove(&id).map_err(logged)?;
    native::log_markdown(&msg::waiting_deleted(id.short()));
    Ok(())
}

/// Studio's start: removes a report that was got ready and never sent, and
/// the ones that waited too long, then sends the waiting ones, oldest first.
/// Stops at the first that doesn't arrive: the next would go the same way.
#[tauri::command]
pub async fn send_waiting_reports(app: AppHandle) -> Result<StartSending, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        if let Err(e) = ReadyFolder::for_this_pc().clear() {
            native::log_markdown(&msg::ready_not_removed(&e));
        }
        let _held = lock_or_recover(&SENDING);
        let outbox = Outbox::for_this_pc();
        let mut done = StartSending {
            dropped: outbox.drop_old_now().map_err(logged)?,
            ..Default::default()
        };
        for report in &done.dropped {
            native::log_markdown(&msg::waiting_dropped(report.id.short()));
        }
        let waiting = outbox.waiting();
        if waiting.is_empty() {
            return Ok(done);
        }
        let url = relay_url()?;
        for report in waiting {
            // Deleted by the user since the list was read, or unreadable
            // (logged): the others still go.
            if !outbox.holds(&report.id) {
                continue;
            }
            let Ok(envelope) = outbox.read(&report.id).map_err(logged) else {
                continue;
            };
            match deliver(&app, &url, &outbox, &report.id, &envelope) {
                SendOutcome::Sent => done.sent.push(report),
                SendOutcome::NotYet { .. } => break,
                SendOutcome::Refused { .. } => {}
            }
        }
        Ok(done)
    }))
    .await
}

/// Where this build sends reports, or why it doesn't.
fn relay_url() -> Result<String, String> {
    let from_env = std::env::var(relay::RELAY_URL_ENV).ok();
    relay::relay_url(crate::updater_manager::is_local_build(), from_env).ok_or_else(|| {
        let error = msg::local_build_sends_nowhere(relay::RELAY_URL_ENV);
        native::log_markdown(&msg::local_failure(&error));
        error
    })
}

/// Posts `envelope`, which `outbox` holds as `id`, with progress events, and
/// takes it out of the outbox once it arrived. Logs the start and the end.
fn deliver(
    app: &AppHandle,
    url: &str,
    outbox: &Outbox,
    id: &ReportId,
    envelope: &[u8],
) -> SendOutcome {
    let total_bytes = envelope.len() as u64;
    native::log_markdown(&msg::sending(id.short(), total_bytes));
    let started = Instant::now();
    let mut last_event = None;
    let version = app.package_info().version.to_string();
    let outcome = relay::send(url, id, envelope, &version, &mut |sent_bytes| {
        let now = started.elapsed().as_millis();
        let too_soon = last_event.is_some_and(|last| now - last < PROGRESS_EVERY_MS);
        if too_soon && sent_bytes < total_bytes {
            return;
        }
        last_event = Some(now);
        let progress = SendProgress {
            sent_bytes,
            total_bytes,
        };
        let _ = app.emit(PROGRESS_EVENT, progress);
    });
    native::log_markdown(&msg::sending_ended(
        id.short(),
        &outcome,
        started.elapsed().as_secs_f64(),
    ));
    if outcome == SendOutcome::Sent
        && let Err(e) = outbox.remove(id)
    {
        // It would only be sent again, and Sentry keeps one of the two.
        native::log_markdown(&msg::local_failure(&e));
    }
    outcome
}

/// Logs `error` and gives it back as the text the page shows.
fn logged(error: impl std::fmt::Display) -> String {
    let text = error.to_string();
    native::log_markdown(&msg::local_failure(&text));
    text
}
