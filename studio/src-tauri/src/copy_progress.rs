//! What the page shows while Studio reads and copies demos before a Launch
//! Preview or a review (`trimmed_demos`, `protocol48_demos`,
//! `review_copies`): one event for both, each naming which of the two it is
//! for, so a preview started during a review doesn't write on its line
//! (`studio/src/preview_trim_status.js`).

use tauri::Emitter;

/// The event's name; its payload is a [`Report`].
const EVENT: &str = "preview_trim";

/// Which job an event is about.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopiesFor {
    Preview,
    Review,
}

/// Where the work on one demo is: the line to show, and how far through that
/// demo it is (0.0-1.0). A later step can start behind an earlier one's end
/// (a demo counted, then trimmed, then converted); the page never moves its
/// bar back.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyStep {
    pub status: String,
    pub fraction: f32,
}

/// A demo's place among the ones a job goes through, `index` from 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemoPlace {
    pub index: usize,
    pub total: usize,
}

impl DemoPlace {
    /// The only demo of a Launch Preview.
    pub const ONLY: Self = Self { index: 0, total: 1 };
}

/// One event's payload.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
struct Report {
    job: CopiesFor,
    status: String,
    /// The job plays a copy: `status` is a toast, not a step.
    done: bool,
    /// How far through the whole job (0-100); `None` when that can't be
    /// measured.
    percent: Option<f32>,
    /// The demo's number, from 1, and how many there are; both `None` when
    /// the step isn't about one demo.
    demo: Option<usize>,
    demos: Option<usize>,
}

impl Report {
    fn without_demo(job: CopiesFor, status: String, done: bool) -> Self {
        Self {
            job,
            status,
            done,
            percent: None,
            demo: None,
            demos: None,
        }
    }

    fn of_step(job: CopiesFor, place: DemoPlace, step: CopyStep) -> Self {
        let total = place.total.max(1);
        let through = place.index as f32 + step.fraction.clamp(0.0, 1.0);
        Self {
            percent: Some(100.0 * through / total as f32),
            demo: Some(place.index + 1),
            demos: Some(total),
            ..Self::without_demo(job, step.status, false)
        }
    }
}

/// Sends where the work on one of `job`'s demos is.
pub fn emit_step(app: &tauri::AppHandle, job: CopiesFor, place: DemoPlace, step: CopyStep) {
    let _ = app.emit(EVENT, Report::of_step(job, place, step));
}

/// Sends a step that can't be measured and isn't about one demo.
pub fn emit_waiting(app: &tauri::AppHandle, job: CopiesFor, status: &str) {
    let _ = app.emit(EVENT, Report::without_demo(job, status.to_string(), false));
}

/// Says in a toast that a Launch Preview plays a copy.
pub fn emit_preview_plays_copy(app: &tauri::AppHandle, status: String) {
    let _ = app.emit(
        EVENT,
        Report::without_demo(CopiesFor::Preview, status, true),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_says_which_demo_it_is_and_how_far_the_whole_job_is() {
        let step = CopyStep {
            status: "Checking a.dem".to_string(),
            fraction: 0.5,
        };
        let place = DemoPlace {
            index: 11,
            total: 23,
        };
        let sent = serde_json::to_value(Report::of_step(CopiesFor::Review, place, step)).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({
                "job": "review", "status": "Checking a.dem", "done": false,
                "percent": 50.0, "demo": 12, "demos": 23,
            })
        );
    }

    #[test]
    fn a_step_about_no_demo_has_no_percent() {
        let report = Report::without_demo(CopiesFor::Preview, "Waiting".to_string(), false);
        let sent = serde_json::to_value(report).unwrap();
        assert_eq!(sent["job"], "preview");
        assert!(sent["percent"].is_null() && sent["demo"].is_null());
    }
}
