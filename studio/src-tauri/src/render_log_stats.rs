// studio/src-tauri/src/render_log_stats.rs
//
// What the activity log says about how long a render took and how big its
// file is (#1864): one render's numbers, and the totals a batch adds up so
// its end line can print them. The wording is in `messages::render`.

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

/// Milliseconds from `started_unix_ms` to `now_unix_ms`, `None` when the
/// start is unknown (0) or after now (the clock was set back).
pub(crate) fn elapsed_ms(started_unix_ms: u64, now_unix_ms: u64) -> Option<u64> {
    (started_unix_ms > 0).then(|| now_unix_ms.checked_sub(started_unix_ms))?
}

/// What a batch's renders add up to, counted as each one ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BatchTotals {
    pub finished: usize,
    pub failed_or_cancelled: usize,
    /// Time of every render that ended, finished or not.
    pub took_ms: u64,
    pub size_bytes: u64,
    /// Footage and render time of the finished renders that know both, so
    /// the batch's ratio compares like with like.
    pub ratio_footage_ms: u64,
    pub ratio_took_ms: u64,
}

impl BatchTotals {
    pub fn add(&mut self, finished: bool, stats: &RenderStats) {
        if finished {
            self.finished += 1;
        } else {
            self.failed_or_cancelled += 1;
        }
        self.took_ms = self.took_ms.saturating_add(stats.took_ms.unwrap_or(0));
        self.size_bytes = self
            .size_bytes
            .saturating_add(stats.size_bytes.unwrap_or(0));
        if finished && let (Some(took), Some(footage)) = (stats.took_ms, stats.footage_ms) {
            self.ratio_took_ms = self.ratio_took_ms.saturating_add(took);
            self.ratio_footage_ms = self.ratio_footage_ms.saturating_add(footage);
        }
    }

    pub fn ratio(&self) -> Option<f64> {
        ratio(self.ratio_took_ms, self.ratio_footage_ms)
    }

    /// No render ended in this batch (it was only cancelled before any ran).
    pub fn is_empty(&self) -> bool {
        self.finished == 0 && self.failed_or_cancelled == 0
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
    fn elapsed_is_none_for_an_unknown_start_or_a_clock_set_back() {
        assert_eq!(elapsed_ms(1_000, 4_500), Some(3_500));
        assert_eq!(elapsed_ms(0, 4_500), None);
        assert_eq!(elapsed_ms(5_000, 4_500), None);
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

    #[test]
    fn totals_count_failures_but_keep_them_out_of_the_ratio_and_size() {
        let mut totals = BatchTotals::default();
        assert!(totals.is_empty());
        totals.add(
            true,
            &RenderStats {
                took_ms: Some(20_000),
                size_bytes: Some(100),
                footage_ms: Some(10_000),
            },
        );
        totals.add(
            true,
            &RenderStats {
                took_ms: Some(10_000),
                size_bytes: Some(50),
                footage_ms: None,
            },
        );
        totals.add(
            false,
            &RenderStats {
                took_ms: Some(5_000),
                size_bytes: None,
                footage_ms: Some(99_000),
            },
        );
        assert_eq!((totals.finished, totals.failed_or_cancelled), (2, 1));
        assert_eq!(totals.took_ms, 35_000);
        assert_eq!(totals.size_bytes, 150);
        assert_eq!(totals.ratio(), Some(2.0));
        assert!(!totals.is_empty());
    }
}
