// messages/engine_build.rs
// Activity-log lines for the unsupported-engine-build check
// (`sys::engine_build`). The player-facing warning is the frontend's
// (`studio/src/strings/capture_config.js`, ENGINE_BUILD).

use std::fmt::Display;

use crate::sys::engine_build::{EngineCheck, ExeBuild, Unsupported};

/// "build 7561 from Jul 7 2017", or that `hw.dll` doesn't say.
fn exe_build(exe_build: Option<&ExeBuild>) -> String {
    exe_build.map_or_else(
        || "its build number unreadable".to_string(),
        |b| format!("build {} from {}", b.number, b.date),
    )
}

/// Logged once a session, at the first launch with an install whose engine
/// DLLs aren't all builds the hook was checked against.
pub fn unsupported_at_launch(hl_exe: impl Display, found: &Unsupported) -> String {
    format!(
        "[Engine] {hl_exe} is a Half-Life build DoD Studio wasn't checked against ({}); {} differ from the supported builds, so the hook turns off what needs them. Steam's steam_legacy beta is the supported pre-Anniversary build.",
        exe_build(found.exe_build.as_ref()),
        found.differing.join(", ")
    )
}

/// Logged when Configuration checks the Half-Life Executable's build.
pub fn checked(hl_exe: impl Display, found: &EngineCheck, elapsed_ms: u128) -> String {
    let result = match found {
        EngineCheck::Supported => "a supported build".to_string(),
        EngineCheck::Unreadable => "no readable hw.dll".to_string(),
        EngineCheck::Unsupported(u) => format!(
            "not a supported build ({}; {} differ)",
            exe_build(u.exe_build.as_ref()),
            u.differing.join(", ")
        ),
    };
    format!("[Engine] Checked {hl_exe}: {result} ({elapsed_ms} ms)")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unsupported(exe: Option<ExeBuild>) -> Unsupported {
        Unsupported {
            differing: vec!["hw.dll", "GameUI.dll"],
            features: Vec::new(),
            exe_build: exe,
        }
    }

    #[test]
    fn the_launch_line_names_the_build_and_the_dlls() {
        let line = unsupported_at_launch(
            "Movies/hl.exe",
            &unsupported(Some(ExeBuild {
                number: 7561,
                date: "Jul 7 2017".into(),
            })),
        );
        assert!(
            line.starts_with(
                "[Engine] Movies/hl.exe is a Half-Life build DoD Studio wasn't checked against (build 7561 from Jul 7 2017); hw.dll, GameUI.dll differ"
            ),
            "{line}"
        );
    }

    #[test]
    fn an_unreadable_build_number_says_so() {
        assert_eq!(
            checked("hl.exe", &EngineCheck::Unsupported(unsupported(None)), 4),
            "[Engine] Checked hl.exe: not a supported build (its build number unreadable; hw.dll, GameUI.dll differ) (4 ms)"
        );
        assert_eq!(
            checked("hl.exe", &EngineCheck::Supported, 1),
            "[Engine] Checked hl.exe: a supported build (1 ms)"
        );
    }
}
