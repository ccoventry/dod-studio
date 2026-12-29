//! The activity log's line about the checksums kept of the demos that were
//! analysed (`analysed_checksums.rs`).

use std::time::Duration;

/// `working_out` is the time the checksums took, `saving` that of the file.
pub fn saved(demos: usize, working_out: Duration, saving: Duration) -> String {
    let noun = if demos == 1 { "demo" } else { "demos" };
    format!(
        "[audit] Kept the checksums of {demos} {noun} just analysed ({} ms to work out, {} ms to save)",
        working_out.as_millis(),
        saving.as_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_demo_is_no_demos() {
        let took = Duration::from_millis(26);
        assert!(saved(1, took, took).contains("of 1 demo just analysed (26 ms to work out"));
        assert!(saved(2, took, took).contains("of 2 demos just"));
    }
}
