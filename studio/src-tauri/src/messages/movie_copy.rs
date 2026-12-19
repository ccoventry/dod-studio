//! Errors of the movie copy dialog (`movie_copy_manager.rs`).

/// The game path is not a path to `hl.exe`.
pub fn not_a_path_to_hl_exe(game_path: &str) -> String {
    format!("{game_path} is not a path to hl.exe")
}

/// The copy starts.
pub fn copy_started(
    from: impl std::fmt::Display,
    to: impl std::fmt::Display,
    include_demos: bool,
) -> String {
    let demos = if include_demos { "with" } else { "without" };
    format!("[movie copy] copying {from} to {to} ({demos} demos)")
}

/// The copy finished.
pub fn copy_done(files: usize, bytes: u64, secs: f64) -> String {
    format!(
        "[movie copy] done in {}: {files} file(s), {bytes} bytes copied",
        native::utils::duration_text::duration_text(secs)
    )
}

/// Cancel stopped the copy and the half-made folder was removed.
pub fn copy_cancelled(secs: f64) -> String {
    format!(
        "[movie copy] cancelled after {}",
        native::utils::duration_text::duration_text(secs)
    )
}

/// The copy failed.
pub fn copy_failed(err: impl std::fmt::Display) -> String {
    format!("[movie copy] failed: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_keeps_its_wording() {
        assert_eq!(not_a_path_to_hl_exe("x"), "x is not a path to hl.exe");
    }

    #[test]
    fn the_log_lines_say_what_was_copied_how_much_and_how_long() {
        assert_eq!(
            copy_started("G:/hl/dod", "G:/hl/movie", false),
            "[movie copy] copying G:/hl/dod to G:/hl/movie (without demos)"
        );
        assert!(copy_started("a", "b", true).ends_with("(with demos)"));
        let done = copy_done(12, 2048, 3.0);
        assert!(done.starts_with("[movie copy] done in "), "{done}");
        assert!(done.ends_with("12 file(s), 2048 bytes copied"), "{done}");
        assert!(copy_cancelled(1.0).starts_with("[movie copy] cancelled after "));
        assert_eq!(copy_failed("boom"), "[movie copy] failed: boom");
    }
}
