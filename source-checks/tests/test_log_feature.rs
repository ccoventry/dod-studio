//! `native`'s `test-log-redirect` feature sends the activity log to a temp folder (#1883), and its
//! `test-fake-game` feature lets a test serve a game's pipes (#1959), so both must come only from
//! `[dev-dependencies]`. A normal or build dependency edge that turned one on would make a shipped
//! app log into a temp folder, or ship the fake-game allowance. Cargo resolves features, so this
//! asks cargo itself (every Cargo.toml form, `default = [...]`, forwarding features, other
//! crates) instead of reading manifests. Needs the registry index like any cargo command (no
//! `--offline`: CI's source-checks job has a fresh cache), and fails loudly when cargo cannot run.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]
// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

use std::path::Path;
use std::process::Command;

#[test]
fn no_normal_or_build_dependency_turns_on_a_test_only_feature() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let out = Command::new(cargo)
        .current_dir(root)
        .args([
            "tree",
            "--workspace",
            "--target",
            "all",
            "-e",
            "features,normal,build",
            "-i",
            "native",
            "--locked",
        ])
        .output()
        .expect("cargo could not be started");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Proves the query reached native, so an empty answer cannot pass.
    assert!(
        stdout.contains("native feature \"default\""),
        "cargo tree did not list native:\n{stdout}"
    );
    for feature in ["test-log-redirect", "test-fake-game"] {
        assert!(
            !stdout.contains(feature),
            "a normal or build dependency turns on native's {feature}:\n{stdout}"
        );
    }
}
