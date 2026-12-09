//! A test that fills the crate's statics runs in a process of its own.

/// Runs `check` in a copy of this test binary that runs only the named test,
/// and fails unless that test ran and passed.
///
/// A fake engine, and the cvars `install` is handed by one, sit in the crate's
/// statics; in the shared test process they would leak into every other test
/// that reads them. A child process takes them with it. A name that
/// matches no test makes libtest run nothing and exit 0, so the child's
/// report is read, not only its exit code.
///
/// The child is told it is the child by an environment variable; setting that
/// by hand for a whole run makes every such test run in the shared process.
pub(crate) fn in_own_process(test: &str, check: fn()) {
    const CHILD: &str = "DS_OWN_PROCESS_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        check();
        return;
    }
    let exe = std::env::current_exe().expect("the test binary's own path");
    let out = std::process::Command::new(exe)
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("start the test binary again");
    let report = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{report}");
    // With `--exact` one named test can match, so `1 passed` and a zero exit
    // code mean it ran and passed. (Not `test <name> ... ok`: anything the
    // test prints between the two halves of that line would break it.)
    assert!(
        report.contains("1 passed"),
        "the child run did not run {test} and pass it: {report}"
    );
}
