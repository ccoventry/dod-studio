// messages/blender.rs
// Activity-log line of a Blender step (`blender_manager.rs`) (#237).

use native::blender::Outcome;
use std::fmt::Display;
use std::path::Path;

/// A step (`import`, `scene`, ...) started for `map`.
pub fn step_started(step: impl Display, map: impl Display) -> String {
    format!("[blender] {step} started for {map}")
}

/// Which Blender a step runs with, from the `--version` the step's own
/// resolve already read; logged once as the step starts (#1492).
pub fn version_used(exe: impl Display, version: Option<&str>) -> String {
    match version {
        Some(v) => format!("[blender] Using Blender {v} ({exe})"),
        None => format!("[blender] Using {exe}: its version could not be read"),
    }
}

/// The activity log's line when a Blender step ends.
pub fn step_ended(step: &str, map: &str, result: &Result<Outcome, String>) -> String {
    match result {
        Ok(o) => format!(
            "[blender] {step} done for {map} in {} s: {}, {}, in {}",
            o.elapsed_secs,
            native::utils::plural::counted(o.saved.len(), "file", "files"),
            native::utils::plural::counted(o.images.len(), "still", "stills"),
            Path::new(&o.work_dir).display()
        ),
        Err(e) => format!("[blender] {step} stopped for {map}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_lines_name_the_build_or_say_it_is_unreadable() {
        assert_eq!(
            version_used("Blender/blender.exe", Some("4.4.3")),
            "[blender] Using Blender 4.4.3 (Blender/blender.exe)"
        );
        assert_eq!(
            version_used("blender.exe", None),
            "[blender] Using blender.exe: its version could not be read"
        );
    }

    #[test]
    fn step_line_keeps_its_wording() {
        assert_eq!(
            step_started("import", "dod_x"),
            "[blender] import started for dod_x"
        );
    }

    #[test]
    fn the_blender_end_line_counts_what_it_wrote() {
        let ok = Ok(Outcome {
            saved: vec!["a.blend".into()],
            images: vec![],
            elapsed_secs: 12,
            work_dir: "work".into(),
        });
        assert_eq!(
            step_ended("import", "dod_anzio", &ok),
            "[blender] import done for dod_anzio in 12 s: 1 file, 0 stills, in work"
        );
        assert_eq!(
            step_ended("scene", "m", &Err("cancelled".into())),
            "[blender] scene stopped for m: cancelled"
        );
    }
}
