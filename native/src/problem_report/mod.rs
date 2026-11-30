//! Help > Report a problem / Suggest something (#934): which files a report
//! can attach, the versions it carries, and the `.zip` the user saves and
//! sends themselves. Nothing here sends anything anywhere.
//!
//! - [`files`]: the last two days' logs and the newest crash dump.
//! - [`scrub`]: the Windows user name out of every attached file.
//! - [`bundle`]: the zip, with a long log cut to its end.
//! - [`versions`]: Studio, channel, engine build, HLAE, Windows.

pub mod bundle;
pub mod files;
pub mod scrub;
pub mod versions;

pub use bundle::{BundleProgress, BundleSummary, ReportBundle, ReportError, write_report_zip};
pub use files::{
    ReportFile, ReportFileKind, ReportSources, list_report_files, list_report_files_today,
};
pub use versions::{ReportVersions, VersionSources, report_versions};
