// messages/engine_build.rs
// Activity-log lines for the unsupported-engine-build check
// (`sys::engine_build`). The player-facing warning is the frontend's
// (`studio/src/strings/capture_config.js`, ENGINE_BUILD).

use std::fmt::Display;

use crate::sys::engine_build::{EngineCheck, Unsupported};

/// "build 7561 from Jul 7 2017; hw.dll, GameUI.dll differ". The build is
/// named only when the check has one, which is only for an unknown hw.dll;
/// otherwise just the DLLs.
fn what_differs(found: &Unsupported) -> String {
    let verb = if found.differing.len() == 1 {
        "differs"
    } else {
        "differ"
    };
    let dlls = format!("{} {verb}", found.differing.join(", "));
    match &found.exe_build {
        Some(b) => format!("build {} from {}; {dlls}", b.number, b.date),
        None => dlls,
    }
}

/// Logged once a session, at the first launch with an install whose engine
/// DLLs aren't all builds the hook was checked against.
pub fn unsupported_at_launch(hl_exe: impl Display, found: &Unsupported) -> String {
    format!(
        "[Engine] {hl_exe} has engine files DoD Studio wasn't checked against ({}), so the hook turns off what needs them. Steam's steam_legacy beta is the supported pre-Anniversary build.",
        what_differs(found)
    )
}

/// Logged when the launch's check couldn't get a thread to run on.
pub fn check_not_started(err: impl Display) -> String {
    format!("[Engine] Couldn't check the engine build: {err}")
}

/// Logged when Configuration checks the Half-Life Executable's build.
pub fn checked(hl_exe: impl Display, found: &EngineCheck, elapsed_ms: u128) -> String {
    let result = match found {
        EngineCheck::Supported => "a supported build".to_string(),
        EngineCheck::Unreadable => "no readable hw.dll".to_string(),
        EngineCheck::Unsupported(u) => format!("not a supported build ({})", what_differs(u)),
    };
    format!("[Engine] Checked {hl_exe}: {result} ({elapsed_ms} ms)")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::engine_build::ExeBuild;

    fn unsupported(differing: Vec<&'static str>, exe: Option<ExeBuild>) -> Unsupported {
        Unsupported {
            differing,
            features: Vec::new(),
            exe_build: exe,
        }
    }

    #[test]
    fn the_launch_line_names_the_build_and_the_dlls() {
        let line = unsupported_at_launch(
            "Movies/hl.exe",
            &unsupported(
                vec!["hw.dll", "GameUI.dll"],
                Some(ExeBuild {
                    number: 7561,
                    date: "Jul 7 2017".into(),
                }),
            ),
        );
        assert!(
            line.starts_with(
                "[Engine] Movies/hl.exe has engine files DoD Studio wasn't checked against (build 7561 from Jul 7 2017; hw.dll, GameUI.dll differ)"
            ),
            "{line}"
        );
    }

    #[test]
    fn with_no_build_only_the_dlls_are_named() {
        assert_eq!(
            checked(
                "hl.exe",
                &EngineCheck::Unsupported(unsupported(vec!["GameUI.dll"], None)),
                4
            ),
            "[Engine] Checked hl.exe: not a supported build (GameUI.dll differs) (4 ms)"
        );
        assert_eq!(
            checked("hl.exe", &EngineCheck::Supported, 1),
            "[Engine] Checked hl.exe: a supported build (1 ms)"
        );
    }
}
