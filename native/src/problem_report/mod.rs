//! Help > Report a problem / Suggest something (#934): which files a report
//! can attach, the versions it carries, and the `.zip` the user saves and
//! sends themselves. Nothing here sends anything anywhere.
//!
//! - [`files`]: the last two days' logs and the newest crash dump.
//! - [`identity`]: the profile folder and the other names that give the
//!   Windows account away.
//! - [`scrub`]: the Windows user name out of every attached text file.
//! - [`mask`]: the account, the PC and the Steam sign-in masked in a crash
//!   dump, and the PC and the Steam sign-in in the text files too.
//! - [`secrets`]: a password's value blanked in the logs.
//! - [`bundle`]: the zip, with a long log cut to its end.
//! - [`versions`]: Studio, channel, engine build, HLAE, Windows.
//! - [`crash_notices`]: the crashes since Studio last looked, which it asks
//!   the user to report.

pub mod bundle;
pub mod crash_notices;
pub mod files;
pub mod identity;
pub mod mask;
pub mod scrub;
pub mod secrets;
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
