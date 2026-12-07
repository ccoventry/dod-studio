//! An integration test binary has `cfg(test)` off in `native`, so nothing used to redirect
//! its activity log (#1867: `render_exit` wrote `dod_render_exit_*` lines into the real one).
//! Any test that logs without an env var must still land outside the user's log folder.

#[test]
fn an_integration_test_that_logs_never_writes_to_the_users_activity_log() {
    let real = native::shared::paths::get_appdata_dir().join("logs");
    assert_ne!(native::activity_log_dir(), real);
    assert!(!native::activity_log_path().starts_with(&real));
}
