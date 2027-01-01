//! The versions every problem report carries (#934): Studio's, its update
//! channel, the game engine's build, HLAE's and Windows'.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::messages::problem_report as msg;

/// The versions, as the report shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportVersions {
    pub studio: String,
    pub channel: String,
    pub engine: String,
    pub hlae: String,
    pub windows: String,
}

/// What [`report_versions`] reads the versions from.
pub struct VersionSources<'a> {
    pub studio_version: &'a str,
    pub channel: &'a str,
    pub hlae_exe: &'a Path,
    pub game_exe: &'a Path,
}

/// Windows' name and build, from the OS ("Windows 11 Home (26300)").
fn windows_version() -> String {
    msg::windows_version(
        sysinfo::System::long_os_version().as_deref(),
        sysinfo::System::kernel_version().as_deref(),
    )
}

/// The versions for a report. Reads HLAE's version resource and the engine's
/// DLLs (a few MB), so call it off the main thread. A path that isn't set, or
/// a version that can't be read, says so instead of failing.
pub fn report_versions(sources: &VersionSources<'_>) -> ReportVersions {
    let (hlae, engine) = crate::tool_versions::versions(sources.hlae_exe, sources.game_exe);
    ReportVersions {
        studio: sources.studio_version.to_string(),
        channel: sources.channel.to_string(),
        engine: if sources.game_exe.as_os_str().is_empty() {
            msg::ENGINE_GAME_NOT_SET.to_string()
        } else {
            msg::engine(engine)
        },
        hlae: if sources.hlae_exe.as_os_str().is_empty() {
            msg::HLAE_NOT_SET.to_string()
        } else {
            msg::hlae(hlae.as_deref())
        },
        windows: windows_version(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_paths_say_not_set_and_windows_is_named() {
        let versions = report_versions(&VersionSources {
            studio_version: "0.2.1-17",
            channel: "experimental",
            hlae_exe: Path::new(""),
            game_exe: Path::new(""),
        });
        assert_eq!(versions.studio, "0.2.1-17");
        assert_eq!(versions.channel, "experimental");
        assert_eq!(versions.hlae, msg::HLAE_NOT_SET);
        assert_eq!(versions.engine, msg::ENGINE_GAME_NOT_SET);
        assert!(!versions.windows.is_empty());
    }

    #[test]
    fn a_missing_file_reads_as_unreadable_not_unset() {
        let versions = report_versions(&VersionSources {
            studio_version: "1",
            channel: "stable",
            hlae_exe: Path::new("no-such-folder/HLAE.exe"),
            game_exe: Path::new("no-such-folder/hl.exe"),
        });
        assert_eq!(versions.hlae, msg::hlae(None));
        assert_eq!(versions.engine, msg::engine(None));
    }
}
