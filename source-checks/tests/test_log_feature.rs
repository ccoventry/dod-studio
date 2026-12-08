//! `native`'s `test-log-redirect` feature sends the activity log to a temp folder (#1883), so it
//! must come only from `[dev-dependencies]`. A normal or build dependency edge that turned it on
//! would make a shipped app log into a temp folder. Cargo resolves features, so this asks cargo
//! itself (every Cargo.toml form, `default = [...]`, forwarding features, other crates) instead
//! of reading manifests. Needs the registry index like any cargo command (no `--offline`: CI's
//! source-checks job has a fresh cache), and fails loudly when cargo cannot run.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test: its helpers sit outside a #[test], where clippy.toml's test allowance does not reach (#1179)"
)]

use std::path::Path;
use std::process::Command;

#[test]
fn no_normal_or_build_dependency_turns_on_the_test_log_redirect() {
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
    assert!(
        !stdout.contains("test-log-redirect"),
        "a normal or build dependency turns on native's test-log-redirect:\n{stdout}"
    );
}
