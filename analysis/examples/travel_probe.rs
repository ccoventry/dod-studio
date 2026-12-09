//! Distance walked per player, over one or more demos (#448): the survey
//! behind `docs/position_data_in_demos.md`'s "Distance travelled" section, and
//! the load-time check for `position::Travel`.
//!
//! For each demo: the analysis time (best of seven runs), the demo type, and
//! per player the distance walked, the time followed and the average speed.
//! A speed far above running (about 250 units/s) or a distance that does not
//! grow with time followed would mean the step filter is wrong.
//!
//!     cargo run --release -p analysis --example travel_probe -- <demo.dem>...
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::Analysis;
use std::time::Instant;

fn main() {
    let verbose = std::env::var_os("VERBOSE").is_some();
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("read");
        let mut best = f64::MAX;
        let mut analysis = None;
        let runs = std::env::var("RUNS")
            .ok()
            .and_then(|r| r.parse().ok())
            .unwrap_or(7);
        for _ in 0..runs {
            let start = Instant::now();
            let a = Analysis::try_from_bytes(&bytes).expect("analyse");
            best = best.min(start.elapsed().as_secs_f64() * 1000.0);
            analysis = Some(a);
        }
        let analysis = analysis.unwrap();
        let kind = analysis.demo_info.demo_type.clone();
        let state = analysis.state;
        let demo_secs = state.current_time.viewdemo_offset.as_secs_f32();
        println!(
            "analysis {} ms {kind:<4} {demo_secs:.0} s  {path}",
            best as u64
        );
        let mut speeds = Vec::new();
        for p in &state.players {
            let t = p.travel;
            if t.seconds < 30.0 {
                continue;
            }
            let speed = t.distance / t.seconds;
            speeds.push(speed);
            if verbose {
                println!(
                    "    {:<24} {:>8.0} m over {:>6.0} s ({:>3.0}% of demo)  {:>5.1} units/s",
                    p.name,
                    t.distance * 0.0254,
                    t.seconds,
                    100.0 * t.seconds / demo_secs.max(1.0),
                    speed
                );
            }
        }
        speeds.sort_by(f32::total_cmp);
        if let (Some(lo), Some(hi)) = (speeds.first(), speeds.last()) {
            println!(
                "    {} players followed 30 s+, speed {lo:.0} .. {hi:.0} units/s (median {:.0})",
                speeds.len(),
                speeds[speeds.len() / 2]
            );
        }
    }
}
