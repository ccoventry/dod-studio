//! Help > Report a problem / Suggest something (#934): which files a report
//! can attach, the versions it carries, the `.zip` the user saves and sends
//! themselves, and the same report sent to DoD Studio when the user presses
//! Send (#2147). Only [`relay::send`] sends anything, and only a report the
//! user pressed Send on.
//!
//! - [`files`]: the last two days' logs, the last game's console log and the
//!   newest crash dump.
//! - [`console_log`]: which part of the console log is that game's.
//! - [`identity`]: the profile folder and the other names that give the
//!   Windows account away.
//! - [`scrub`]: the Windows user name out of every attached text file.
//! - [`user_name`]: that name wherever else a log holds it.
//! - [`mask`]: the account, the PC and the Steam sign-in masked in a crash
//!   dump, and the PC and the Steam sign-in in the text files too.
//! - [`secrets`]: a password's value blanked in the logs.
//! - [`console_secrets`]: what else can show one in the console log.
//! - [`bundle`]: the zip, with a long log cut to its end.
//! - [`cut_paths`]: folder paths cut to their last name in a sent log.
//! - [`envelope`]: a report as Sentry takes it.
//! - [`outgoing`]: a report got ready for the user to look at and send.
//! - [`outbox`]: the reports the user sent that haven't arrived yet.
//! - [`relay`]: posts one and reads the answer.
//! - [`delivery`]: when a report goes in and out of the outbox.
//! - [`versions`]: Studio, channel, engine build, HLAE, Windows.
//! - [`crash_notices`]: the crashes since Studio last looked, which it asks
//!   the user to report.
//! - [`crash_site`]: where a crash happened, so reports of the same one are
//!   grouped.

pub mod bundle;
mod code_page;
pub mod console_log;
pub mod console_secrets;
pub mod crash_notices;
pub mod crash_site;
pub mod cut_paths;
pub mod delivery;
pub mod envelope;
pub mod files;
pub mod identity;
pub mod mask;
pub mod outbox;
pub mod outgoing;
pub mod relay;
pub mod scrub;
pub mod secrets;
pub mod user_name;
pub mod versions;

#[cfg(test)]
mod fuzz_tests;

pub use bundle::{BundleProgress, BundleSummary, ReportBundle, ReportError, write_report_zip};
pub use files::{
    CheckedFiles, ReportFile, ReportFileKind, ReportSources, check_report_files,
    check_report_files_today, list_report_files, list_report_files_today,
};
pub use identity::Identity;
pub use versions::{ReportVersions, VersionSources, report_versions};

/// `%APPDATA%\dod-studio\reports`, what Studio keeps about reports: the crash
/// notices, the reports that are ready and the ones waiting to be sent.
pub(crate) fn reports_dir() -> std::path::PathBuf {
    crate::shared::paths::get_appdata_dir().join("reports")
}

/// Where the ready and the waiting reports are. A build made on this PC has
/// its own folder, since it sends to another address: else a test's waiting
/// report would go to the real relay when the installed Studio starts, and a
/// real one to the test's.
fn sending_dir(is_local_build: bool) -> std::path::PathBuf {
    if is_local_build {
        reports_dir().join("local_build")
    } else {
        reports_dir()
    }
}

/// When `path` was last written, in Unix seconds, or `None` when that can't
/// be read.
fn modified_unix_secs(path: &std::path::Path) -> Option<i64> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    Some(chrono::DateTime::<chrono::Utc>::from(modified).timestamp())
}
