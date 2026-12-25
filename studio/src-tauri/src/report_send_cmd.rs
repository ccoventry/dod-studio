//! Help > Report a problem's Send to DoD Studio (#2147): getting a report
//! ready to look at, sending the one the user looked at, and the ones that
//! are still waiting. The rules live in `native::problem_report` (when a
//! report is kept or removed in its `delivery`); these commands check the
//! files, send progress and write the activity log.
//!
//! A report leaves this PC only from [`post`], and only once the user pressed
//! Send on it: at once, on Try now, or when Studio next starts.

use std::path::PathBuf;
use std::time::Instant;

use native::problem_report::crash_site;
use native::problem_report::delivery::{self, Delivery};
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

#[derive(Clone, Serialize)]
struct SendProgress {
    /// Which report: the start's sending can run beside the dialog's.
    id: ReportId,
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
    /// The crash Studio asked about, by its notice's ID.
    crash_id: Option<String>,
    paths: Vec<PathBuf>,
}

/// What the start's sending did ([`delivery::AllSent`]).
#[derive(Default, Serialize)]
pub struct StartSending {
    sent: Vec<WaitingReport>,
    refused: Vec<WaitingReport>,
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
        let crash = (request.kind == ReportKind::Problem)
            .then(|| {
                crash_site::of_report(
                    &report_cmd::sources().logs_dir,
                    request.crash_id.as_deref(),
                    &files,
                    &request.versions.studio,
                )
            })
            .flatten();
        let report = OutgoingReport {
            report_text: &request.report_text,
            kind: request.kind,
            place: request.place,
            versions: &request.versions,
            crash: crash.as_ref(),
            files: &files,
            identity: &Identity::for_this_pc(),
        };
        let ready = ready_folder().prepare(&report, &mut report_cmd::progress_events(&app));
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

/// Removes the ready report `id`: the user chose not to send it, or changed
/// the form.
#[tauri::command(async)]
pub fn discard_ready_report(id: ReportId) -> Result<(), String> {
    ready_folder().discard(&id).map_err(|e| {
        native::log_markdown(&msg::ready_not_removed(&e));
        e.to_string()
    })
}

/// Sends the ready report `id` and says what came of it.
#[tauri::command]
pub async fn send_ready_report(app: AppHandle, id: ReportId) -> Result<SendOutcome, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let url = relay_url()?;
        let ready = ready_folder();
        let delivery =
            delivery::send_ready(&ready, &outbox(), &id, &mut post(&app, &url)).map_err(logged)?;
        if let Err(e) = ready.discard(&id) {
            native::log_markdown(&msg::ready_not_removed(&e));
        }
        Ok(outcome_of(delivery))
    }))
    .await
}

/// Sends the waiting report `id` now and says what came of it.
#[tauri::command]
pub async fn send_waiting_report(app: AppHandle, id: ReportId) -> Result<SendOutcome, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let url = relay_url()?;
        delivery::send_waiting(&outbox(), &id, &mut post(&app, &url))
            .map(outcome_of)
            .map_err(logged)
    }))
    .await
}

/// The reports the user sent that haven't arrived yet, oldest first.
#[tauri::command(async)]
pub fn waiting_reports() -> Vec<WaitingReport> {
    outbox().waiting()
}

/// Removes the waiting report `id`, so it is never sent. While one is being
/// sent, by this window or another, this is refused.
#[tauri::command(async)]
pub fn delete_waiting_report(id: ReportId) -> Result<(), String> {
    outbox().delete(&id).map_err(logged)?;
    native::log_markdown(&msg::waiting_deleted(id.short()));
    Ok(())
}

/// Studio's start: removes what was got ready and never sent, and sends the
/// waiting reports.
#[tauri::command]
pub async fn send_waiting_reports(app: AppHandle) -> Result<StartSending, String> {
    crate::messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        for problem in ready_folder().remove_leftovers(now) {
            native::log_markdown(&msg::ready_not_removed(&problem));
        }
        let outbox = outbox();
        if outbox.waiting().is_empty() {
            for problem in outbox.drop_old(now, &[]).1 {
                native::log_markdown(&msg::local_failure(&problem));
            }
            return Ok(StartSending::default());
        }
        let url = relay_url()?;
        let done = delivery::send_all(&outbox, now, &mut post(&app, &url));
        for problem in &done.problems {
            native::log_markdown(&msg::local_failure(problem));
        }
        for report in &done.dropped {
            native::log_markdown(&msg::waiting_dropped(report.id.short()));
        }
        Ok(StartSending {
            sent: done.sent,
            refused: done.refused,
            dropped: done.dropped,
        })
    }))
    .await
}

/// What came of a report, once a file of it that stays behind is logged.
fn outcome_of(delivery: Delivery) -> SendOutcome {
    if let Some(problem) = &delivery.not_removed {
        native::log_markdown(&msg::local_failure(problem));
    }
    delivery.outcome
}

fn ready_folder() -> ReadyFolder {
    ReadyFolder::for_this_pc(crate::updater_manager::is_local_build())
}

fn outbox() -> Outbox {
    Outbox::for_this_pc(crate::updater_manager::is_local_build())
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

/// Posts a report to `url` with progress events, and logs the start and the
/// end.
fn post<'a>(app: &'a AppHandle, url: &'a str) -> impl FnMut(&ReportId, &[u8]) -> SendOutcome + 'a {
    move |id, envelope| {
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
                id: id.clone(),
                sent_bytes,
                total_bytes,
            };
            let _ = app.emit(PROGRESS_EVENT, progress);
        });
        let secs = started.elapsed().as_secs_f64();
        native::log_markdown(&msg::sending_ended(id.short(), &outcome, secs));
        outcome
    }
}

/// Logs `error` and gives it back as the text the page shows.
fn logged(error: impl std::fmt::Display) -> String {
    let text = error.to_string();
    native::log_markdown(&msg::local_failure(&text));
    text
}
