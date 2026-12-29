//! Activity-log line of each captured clip
//! (`capture_engine/markers/clip_summary.rs`, #1221) (#237). Its wording tests
//! are there, on summaries as the hook writes them.

use crate::capture_engine::ClipSummary;

/// What the hook reported of one clip: its length, frames and markers, or the
/// marker that never arrived.
pub fn recorded(clip: &ClipSummary) -> String {
    let mut head = match clip.number {
        Some(n) => format!("Clip {n}"),
        None => "A clip".to_string(),
    };
    let mut place = Vec::new();
    if let Some((n, of)) = clip.demo {
        place.push(format!("demo {n} of {of}"));
    }
    if let Some((n, of)) = clip.demo_clip {
        place.push(format!("clip {n} of {of}"));
    }
    if !place.is_empty() {
        head.push_str(&format!(" ({})", place.join(", ")));
    }
    let mut parts = Vec::new();
    match (clip.start, clip.stop) {
        // The demo's clock didn't run, so it measures nothing: the clip's
        // verdict goes by the frames instead (`clip_verdict`, #2227).
        (Some(start), Some(stop)) if stop <= start => {
            parts.push(format!("no usable demo time ({start:.2} to {stop:.2} s)"));
        }
        (Some(start), Some(stop)) => parts.push(format!(
            "demo time {start:.2}–{stop:.2} s ({:.2} s)",
            stop - start
        )),
        (Some(start), None) => parts.push(format!("from demo time {start:.2} s")),
        (None, Some(stop)) => parts.push(format!("to demo time {stop:.2} s")),
        (None, None) => {}
    }
    if let Some(frames) = clip.frames {
        parts.push(format!("{frames} frames"));
    }
    let markers = if clip.markers.is_empty() {
        "none".to_string()
    } else {
        clip.markers.join(", ")
    };
    parts.push(format!("markers {markers}"));
    let missing: Vec<&str> = ["START_RECORD", "STOP_RECORD"]
        .into_iter()
        .filter(|m| !clip.saw(m))
        .collect();
    if missing.is_empty() {
        format!("[HLAE] {head} recorded: {}", parts.join("; "))
    } else {
        format!(
            "⚠️ [HLAE] {head} has no {}: {}",
            missing.join(" or "),
            parts.join("; ")
        )
    }
}
