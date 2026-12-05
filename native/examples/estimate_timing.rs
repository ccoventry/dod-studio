//! Times the rescan estimate (#1714) on a given analyzer cache at a given
//! number of threads, for every `.dem` directly in the given folders.
//!
//! cargo run --release -p native --example estimate_timing -- <cache root> <workers> <folder>...
//!
//! For a cold-disk figure, copy the cache with `robocopy /J` (unbuffered, so
//! the copy is not left in the OS file cache) and time each copy once.

#![allow(
    clippy::expect_used,
    reason = "a probe run by hand: a panic is its error report"
)]

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: estimate_timing <cache root> <workers> <folder>...");
        std::process::exit(2);
    }
    let root = PathBuf::from(&args[0]);
    let workers: usize = args[1].parse().expect("workers must be a number");
    let mut demos = Vec::new();
    for folder in &args[2..] {
        let Ok(entries) = std::fs::read_dir(folder) else {
            eprintln!("can't read {folder}");
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("dem"))
            {
                demos.push(path);
            }
        }
    }
    let started = std::time::Instant::now();
    let estimate = analysis::cache::RescanEstimate::new_while_on(&root, &demos, || true, workers)
        .expect("never stopped");
    let ms = started.elapsed().as_millis();
    println!(
        "{} demos, {workers} workers: {ms} ms (cached {}, upgradable {}, to parse {})",
        demos.len(),
        estimate.cached,
        estimate.upgradable,
        estimate.to_parse
    );
}
