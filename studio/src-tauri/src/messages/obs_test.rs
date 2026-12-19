//! Activity-log lines of the OBS test (`obs_test_manager.rs`, #2142).

use std::fmt::Display;

use native::utils::duration_text::duration_text;

/// The analysis of a test clip starts.
pub fn analyze_started(video: impl Display) -> String {
    format!("[obs test] analysing {video}")
}

/// The analysis ended: the verdict's level and cause, and the time taken.
pub fn analyze_ended(
    level: impl std::fmt::Debug,
    cause: impl std::fmt::Debug,
    secs: f64,
) -> String {
    format!(
        "[obs test] analysis done in {}: {level:?}, {cause:?}",
        duration_text(secs)
    )
}

/// The analysis failed.
pub fn analyze_failed(err: impl Display) -> String {
    format!("[obs test] analysis failed: {err}")
}

/// The line for a test session folder's deletion.
pub fn delete_logged(folder: &str, outcome: &Result<(), String>) -> String {
    match outcome {
        Ok(()) => format!("[obs test] deleted {folder}"),
        Err(e) => format!("[obs test] could not delete {folder}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_obs_test_lines_say_the_file_the_verdict_and_the_error() {
        assert_eq!(analyze_started("a.mkv"), "[obs test] analysing a.mkv");
        let done = analyze_ended("Steady", "None", 2.0);
        assert!(done.starts_with("[obs test] analysis done in "), "{done}");
        assert!(
            done.ends_with(": \"Steady\", \"None\"") || done.ends_with(": Steady, None"),
            "{done}"
        );
        assert_eq!(analyze_failed("x"), "[obs test] analysis failed: x");
        assert_eq!(delete_logged("D:/t", &Ok(())), "[obs test] deleted D:/t");
        assert_eq!(
            delete_logged("D:/t", &Err("busy".into())),
            "[obs test] could not delete D:/t: busy"
        );
    }
}
