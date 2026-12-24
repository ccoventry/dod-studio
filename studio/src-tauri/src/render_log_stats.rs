// studio/src-tauri/src/render_log_stats.rs
//
// What the activity log says about how long a render took and how big its
// file is (#1864): one render's numbers, and the totals a batch adds up so
// its end line can print them. The wording is in `messages::render`.

use native::hlcr::take_meta::RenderOutcome;

/// One render's numbers. Each is `None` when it can't be known: a render's
/// start that wasn't recorded, a failed render's file, a take whose frame
/// count or rate is unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RenderStats {
    /// From the attempt's start to its end.
    pub took_ms: Option<u64>,
    /// The output file's size; `None` for a render that did not finish.
    pub size_bytes: Option<u64>,
    /// How long the take's footage plays: frames over the rate it was
    /// captured at.
    pub footage_ms: Option<u64>,
}

impl RenderStats {
    /// Render time over footage length (`10.7` for a render that took 10.7
    /// times as long as the footage plays), the way #1816 reports speed.
    pub fn ratio(&self) -> Option<f64> {
        ratio(self.took_ms?, self.footage_ms?)
    }
}

/// Render time over footage length, `None` for footage of no length.
pub(crate) fn ratio(took_ms: u64, footage_ms: u64) -> Option<f64> {
    (footage_ms > 0).then(|| took_ms as f64 / footage_ms as f64)
}

/// How long `frames` play at `fps`, `None` when either is unknown (zero).
pub(crate) fn footage_ms(frames: usize, fps: u32) -> Option<u64> {
    (frames > 0 && fps > 0).then(|| (frames as u64).saturating_mul(1000) / u64::from(fps))
}

/// What a batch's renders add up to, counted as each one ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BatchTotals {
    pub finished: usize,
    pub failed: usize,
    pub cancelled: usize,
    /// Render time summed over every render that ended, finished or not. Not
    /// how long the batch ran: renders overlap (the end line's `wall=`).
    pub render_time_ms: u64,
    pub size_bytes: u64,
    /// Footage and render time of the finished renders that know both, so
    /// the batch's ratio compares like with like.
    pub ratio_footage_ms: u64,
    pub ratio_took_ms: u64,
}

impl BatchTotals {
    pub fn add(&mut self, outcome: RenderOutcome, stats: &RenderStats) {
        match outcome {
            RenderOutcome::Finished => self.finished += 1,
            RenderOutcome::Cancelled => self.cancelled += 1,
            RenderOutcome::Failed | RenderOutcome::Started => self.failed += 1,
        }
        self.render_time_ms = self
            .render_time_ms
            .saturating_add(stats.took_ms.unwrap_or(0));
        self.size_bytes = self
            .size_bytes
            .saturating_add(stats.size_bytes.unwrap_or(0));
        if outcome == RenderOutcome::Finished
            && let (Some(took), Some(footage)) = (stats.took_ms, stats.footage_ms)
        {
            self.ratio_took_ms = self.ratio_took_ms.saturating_add(took);
            self.ratio_footage_ms = self.ratio_footage_ms.saturating_add(footage);
        }
    }

    pub fn ratio(&self) -> Option<f64> {
        ratio(self.ratio_took_ms, self.ratio_footage_ms)
    }

    /// No render ended in this batch (it was only cancelled before any ran).
    pub fn is_empty(&self) -> bool {
        self.finished == 0 && self.failed == 0 && self.cancelled == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footage_is_frames_over_rate_and_unknown_without_either() {
        assert_eq!(footage_ms(3000, 300), Some(10_000));
        assert_eq!(footage_ms(0, 300), None);
        assert_eq!(footage_ms(3000, 0), None);
    }

    #[test]
    fn the_ratio_is_render_time_over_footage() {
        let stats = RenderStats {
            took_ms: Some(107_000),
            size_bytes: Some(1),
            footage_ms: Some(10_000),
        };
        assert!((stats.ratio().unwrap() - 10.7).abs() < 1e-9);
        assert_eq!(RenderStats::default().ratio(), None);
        assert_eq!(ratio(5, 0), None);
    }

    fn ended(took: u64, size: Option<u64>, footage: Option<u64>) -> RenderStats {
        RenderStats {
            took_ms: Some(took),
            size_bytes: size,
            footage_ms: footage,
        }
    }

    #[test]
    fn totals_count_each_outcome_apart() {
        let mut totals = BatchTotals::default();
        assert!(totals.is_empty());
        totals.add(RenderOutcome::Finished, &ended(1, None, None));
        totals.add(RenderOutcome::Failed, &ended(1, None, None));
        totals.add(RenderOutcome::Cancelled, &ended(1, None, None));
        totals.add(RenderOutcome::Cancelled, &ended(1, None, None));
        assert_eq!(
            (totals.finished, totals.failed, totals.cancelled),
            (1, 1, 2)
        );
        assert!(!totals.is_empty());
    }

    #[test]
    fn totals_keep_failures_out_of_the_ratio_and_the_size() {
        let mut totals = BatchTotals::default();
        totals.add(
            RenderOutcome::Finished,
            &ended(20_000, Some(100), Some(10_000)),
        );
        totals.add(RenderOutcome::Finished, &ended(10_000, Some(50), None));
        totals.add(RenderOutcome::Failed, &ended(5_000, None, Some(99_000)));
        assert_eq!(totals.render_time_ms, 35_000);
        assert_eq!(totals.size_bytes, 150);
        assert_eq!(totals.ratio(), Some(2.0));
    }
}
