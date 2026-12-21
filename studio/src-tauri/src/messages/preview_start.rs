// messages/preview_start.rs
// Activity-log and status lines of starting a preview (`demo_preview.rs`,
// `trimmed_demos.rs`) (#237). Each function returns the line only.

use std::fmt::Display;

/// The open game belongs to another running Studio, so the preview stays out.
pub const GAME_STARTED_BY_ANOTHER_STUDIO: &str = "[preview] the open game was started by another DoD Studio that is still open, so the preview does not go to it (#1235)";

/// The page's line once the demo is ready and the game is next.
pub const STARTING_PREVIEW: &str = "Starting the preview…";

/// A preview with no hook DLL to play it (#2269).
pub const PREVIEW_NEEDS_HOOK_DLL: &str = "Launch Preview needs DoD Studio's hook DLL, and it wasn't found. Reinstalling DoD Studio puts it back.";

/// The demo to preview is no longer at its path.
pub fn preview_demo_missing(name: impl Display) -> String {
    format!("{name} isn't where DoD Studio found it any more, so it can't be previewed.")
}

/// A demo on another drive than the game, and a hook DLL from before #779,
/// which can't open it there (#2269).
pub fn preview_hook_dll_too_old(name: impl Display) -> String {
    format!(
        "{name} is on another drive than the game, and the hook DLL DoD Studio is set to is too old to open a demo there. Use the hook DLL DoD Studio comes with, or move the demo to the game's drive."
    )
}

/// A demo whose path the game's console can't take (`native::preview_in_place`,
/// #2269).
pub fn preview_path_unplayable(name: impl Display) -> String {
    format!(
        "The game can't open {name} where it is: its path has a character the game's console can't take (a letter with an accent or from another alphabet, a \" or a ;), is over {} characters, or is a network path with no drive letter. Move or rename it, then press Launch Preview again.",
        native::preview_in_place::MAX_DEMO_ARG
    )
}

/// Studio's own copy of a demo (trimmed, #207, or converted, #1549) in a
/// folder the game's console can't take a path to, such as a Windows user
/// folder with an accented letter (#2269).
pub fn preview_copy_unplayable(name: impl Display, folder: impl Display) -> String {
    format!(
        "DoD Studio plays {name} from its own copy in {folder}, and the game can't open that folder from where it is: its path has a character the game's console can't take (a letter with an accent or from another alphabet, a \" or a ;), or is too long. Launch Preview can't play this demo on this Windows account."
    )
}

/// Studio's own copy of a demo on another drive than the game, and a hook DLL
/// from before #779, which can't open it there.
pub fn preview_copy_hook_dll_too_old(name: impl Display, folder: impl Display) -> String {
    format!(
        "DoD Studio plays {name} from its own copy in {folder}, on another drive than the game, and the hook DLL DoD Studio is set to is too old to open a demo there. Use the hook DLL DoD Studio comes with."
    )
}

/// A preview refused before it started; `line` is the toast text.
pub fn preview_not_started(line: impl Display) -> String {
    format!("⛔ **Preview not started** — {line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_start_lines_keep_their_wording() {
        assert_eq!(
            preview_demo_missing("a.dem"),
            "a.dem isn't where DoD Studio found it any more, so it can't be previewed."
        );
        assert!(preview_hook_dll_too_old("a.dem").starts_with("a.dem is on another drive"));
        let unplayable = preview_path_unplayable("Grüße.dem");
        assert!(unplayable.starts_with("The game can't open Grüße.dem where it is"));
        assert!(unplayable.contains("over 240 characters"), "{unplayable}");
        assert!(PREVIEW_NEEDS_HOOK_DLL.starts_with("Launch Preview needs"));
        let copy = preview_copy_unplayable("a.dem", "D:/Gr\u{fc}\u{df}e/data");
        assert!(
            copy.starts_with("DoD Studio plays a.dem from its own copy in D:/Gr\u{fc}\u{df}e/data")
        );
        assert!(!copy.contains("Move or rename"), "{copy}");
        assert!(preview_copy_hook_dll_too_old("a.dem", "D:/x").contains("too old"));
        assert_eq!(preview_not_started("x"), "⛔ **Preview not started** — x");
        assert!(GAME_STARTED_BY_ANOTHER_STUDIO.ends_with("(#1235)"));
    }
}
