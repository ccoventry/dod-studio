//! An integration test binary has `cfg(test)` off in `native`, so only the `test-log-redirect`
//! feature (switched on by `native`'s self dev-dependency, #1883) redirects its activity log
//! (#1867: `render_exit` wrote `dod_render_exit_*` lines into the real one).
//! Any test that logs without an env var must still land outside the user's log folder.

#[test]
fn an_integration_test_that_logs_never_writes_to_the_users_activity_log() {
    // The only test in this binary, so nothing else reads the env var while it is removed.
    // Without this, the env var could be the thing redirecting and the feature go untested.
    unsafe { std::env::remove_var("DOD_STUDIO_LOG_DIR") };
    let real = native::shared::paths::get_appdata_dir().join("logs");
    let dir = native::activity_log_dir();
    assert_ne!(dir, real);
    assert!(
        dir.ends_with("dod_studio_test_logs"),
        "the feature did not redirect: {}",
        dir.display()
    );
    assert!(!native::activity_log_path().starts_with(&real));
}
