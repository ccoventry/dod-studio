use super::*;
use crate::patch::scanner::scan_demo_for_highlights_with_analysis;
use crate::patch::types::{PatchJob, PatcherConfig};
use crate::test_support::{Scratch, ci_fixture};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

fn job(input: &std::path::Path, output: &std::path::Path) -> PatchJob {
    PatchJob {
        source_demo: input.to_string_lossy().to_string(),
        output_demo: output.to_path_buf(),
        streaks: Vec::new(),
        target_player: None,
        init_commands: vec!["sys_autodir".to_string(), "mirv_movie_fps 60".to_string()],
        scheduled_commands: vec![(6, "echo six".to_string()), (900, "echo later".to_string())],
        director_events: vec![(7, "echo [dod-studio] CLIP".to_string())],
        block_routes: Vec::new(),
        blocks: Vec::new(),
    }
}

fn patch(input: &std::path::Path, output: &std::path::Path) -> std::io::Result<()> {
    let config = PatcherConfig {
        decal_flush: false,
        ..PatcherConfig::default()
    };
    StreamPatcher::new(input, output).patch(
        &job(input, output),
        &config,
        &Arc::new(AtomicBool::new(false)),
    )
}

/// The patched copy of the whole fixture, as it is on `dev` before #1810: the
/// reads that moved into `le_bytes` must not change one output byte.
const PATCHED_FIXTURE_SHA256: &str =
    "124a32cc772de4bca850fa866841864d0552f59fae89bb2c0df3606a3a2488d5";

#[test]
fn the_patched_fixture_is_byte_for_byte_what_it_was_before_the_checked_reads() {
    let scratch = Scratch::new("patched-fixture");
    let input = scratch.join("in.dem");
    let output = scratch.join("out.dem");
    std::fs::write(&input, ci_fixture()).unwrap();
    patch(&input, &output).unwrap();
    let digest = Sha256::digest(std::fs::read(&output).unwrap());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, PATCHED_FIXTURE_SHA256);
}

/// A demo cut off mid-frame, and one cut off inside its directory, are an
/// error or a clean stop in the patcher and the scanner, never a panic (a
/// panic aborts the whole app in a release build).
#[test]
fn a_truncated_fixture_is_an_error_or_a_clean_stop_not_a_panic() {
    let bytes = ci_fixture();
    let directory = i32::from_le_bytes(
        bytes[crate::patch::DIRECTORY_OFFSET_POS..crate::patch::DEMO_HEADER_SIZE]
            .try_into()
            .unwrap(),
    );
    assert!(directory > 0, "the fixture has a directory");
    let cuts = [
        crate::patch::DEMO_HEADER_SIZE + 3,
        600,
        directory as usize + 10,
    ];
    let scratch = Scratch::new("truncated-fixture");
    for cut in cuts {
        let input = scratch.join(format!("cut_{cut}.dem"));
        let output = scratch.join(format!("cut_{cut}_out.dem"));
        std::fs::write(&input, &bytes[..cut]).unwrap();
        // Either answer is fine; getting here at all is the test.
        let patched = patch(&input, &output);
        let scanned = scan_demo_for_highlights_with_analysis(&input);
        println!(
            "cut {cut}: patch {}, scan {}",
            if patched.is_ok() { "ok" } else { "error" },
            if scanned.is_ok() { "ok" } else { "error" }
        );
    }
}
