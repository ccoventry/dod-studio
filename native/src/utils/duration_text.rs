//! How long something took, the one way DoD Studio writes it (#880): `2.1 s`
//! under a minute, then whole seconds as `6 min 12 s` and `1 h 2 min 3 s`.
//! The activity log's lines use it; the frontend's twin is
//! `studio/src/time_format.js`'s `durationText`, and the tests below pin the
//! same cases as its tests. `duration_token` is the same value with no
//! spaces (`1m05s`), for a `key=value` token in a log line.

/// A duration cut into the two shapes both spellings share.
enum Parts {
    /// Under a minute, in seconds with one decimal.
    Tenths(f64),
    /// A minute or more: hours, minutes, seconds.
    Hms(u64, u64, u64),
}

/// The one clamp, rounding and cut-over: negative or NaN is 0, and a value
/// that rounds to 60.0 s is a minute (so 59.96 reads a minute, not `60.0 s`).
fn parts(secs: f64) -> Parts {
    let x = if secs.is_finite() && secs > 0.0 {
        secs
    } else {
        0.0
    };
    let tenths = (x * 10.0).round();
    if tenths < 600.0 {
        return Parts::Tenths(tenths / 10.0);
    }
    let whole = x.round() as u64;
    Parts::Hms(whole / 3600, (whole % 3600) / 60, whole % 60)
}

/// `secs` as `2.1 s`, `6 min 12 s` or `1 h 2 min 3 s`. Negative or NaN reads
/// `0.0 s`.
pub fn duration_text(secs: f64) -> String {
    match parts(secs) {
        Parts::Tenths(s) => format!("{s:.1} s"),
        Parts::Hms(0, m, s) => format!("{m} min {s} s"),
        Parts::Hms(h, m, s) => format!("{h} h {m} min {s} s"),
    }
}

/// `secs` as one space-free token: `2.1s` under a minute, `6m12s`, `1h02m03s`.
/// The same rounding and cut-over as [`duration_text`], so 59.96 reads `1m00s`.
pub fn duration_token(secs: f64) -> String {
    match parts(secs) {
        Parts::Tenths(s) => format!("{s:.1}s"),
        Parts::Hms(0, m, s) => format!("{m}m{s:02}s"),
        Parts::Hms(h, m, s) => format!("{h}h{m:02}m{s:02}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_decimal_and_a_space_under_a_minute() {
        assert_eq!(duration_text(2.14), "2.1 s");
        assert_eq!(duration_text(2.0), "2.0 s");
        assert_eq!(duration_text(0.0), "0.0 s");
        assert_eq!(duration_text(59.94), "59.9 s");
    }

    #[test]
    fn whole_minutes_and_seconds_from_a_minute() {
        assert_eq!(duration_text(59.96), "1 min 0 s");
        assert_eq!(duration_text(372.4), "6 min 12 s");
        assert_eq!(duration_text(3599.4), "59 min 59 s");
    }

    #[test]
    fn hours_from_an_hour() {
        assert_eq!(duration_text(3600.0), "1 h 0 min 0 s");
        assert_eq!(duration_text(3723.0), "1 h 2 min 3 s");
    }

    #[test]
    fn negative_or_nan_reads_zero() {
        assert_eq!(duration_text(-4.0), "0.0 s");
        assert_eq!(duration_text(f64::NAN), "0.0 s");
    }

    #[test]
    fn the_token_rounds_up_into_the_minute_like_the_spaced_form() {
        assert_eq!(duration_token(59.94), "59.9s");
        assert_eq!(duration_token(59.95), "1m00s");
        assert_eq!(duration_token(59.999), "1m00s");
        assert_eq!(duration_token(60.0), "1m00s");
    }

    #[test]
    fn the_token_has_no_spaces_at_any_scale() {
        assert_eq!(duration_token(0.0), "0.0s");
        assert_eq!(duration_token(65.0), "1m05s");
        assert_eq!(duration_token(3723.0), "1h02m03s");
        assert_eq!(duration_token(51_485.0), "14h18m05s");
        assert_eq!(duration_token(f64::NAN), "0.0s");
    }
}
