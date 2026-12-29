// messages/combine.rs
// Activity-log line of joining clips (`combine_manager.rs`) (#237).

use native::hlcr::combine;
use std::fmt::Display;

/// A join started over `clips` clips.
pub fn combine_started(clips: impl Display) -> String {
    format!("[combine] started: {clips} clips")
}

/// The activity log's last line for a join.
pub fn combine_ended(result: &Result<(), String>, output: &str, secs: f64) -> String {
    let took = native::utils::duration_text::duration_text(secs);
    match result {
        Ok(()) => format!(
            "[combine] done in {took}: {}",
            std::path::Path::new(output).display()
        ),
        Err(e) if combine::is_cancelled(e) => {
            format!("[combine] cancelled after {took}")
        }
        Err(e) => format!("[combine] failed after {took}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_line_keeps_its_wording() {
        assert_eq!(combine_started(3), "[combine] started: 3 clips");
    }

    #[test]
    fn the_end_line_says_how_it_ended_and_how_long_it_took() {
        assert_eq!(
            combine_ended(&Ok(()), "D:/renders/reel.mp4", 42.04),
            "[combine] done in 42.0 s: D:/renders/reel.mp4"
        );
        assert_eq!(
            combine_ended(&Err(combine::cancelled_error()), "x.mp4", 3.0),
            "[combine] cancelled after 3.0 s"
        );
        assert_eq!(
            combine_ended(&Err("FFmpeg: not found".into()), "x.mp4", 0.31),
            "[combine] failed after 0.3 s: FFmpeg: not found"
        );
    }
}
