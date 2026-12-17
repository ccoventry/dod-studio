//! An integration test binary has `cfg(test)` off in `native`, so only the `test-log-redirect`
//! feature redirects the analyzer cache (#2030, as #1883 does for the activity log): a test that
//! scans a scratch demo must never add an entry to the developer's own cache.

#[test]
fn the_analyzer_cache_root_in_a_test_is_not_the_users_cache() {
    let real = native::shared::paths::get_appdata_dir().join("analyzer_cache");
    let root = native::analyzer_cache_root();
    assert_ne!(root, real);
    assert!(
        root.ends_with("dod_studio_test_analyzer_cache"),
        "{}",
        root.display()
    );
}

#[test]
fn analysing_a_scratch_demo_adds_nothing_to_the_users_cache() {
    let real = native::shared::paths::get_appdata_dir().join("analyzer_cache");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("test-fixtures")
        .join("ci_fixture.dem");
    let scratch = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("cache_redirect_{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let copy = scratch.join("scratch.dem");
    std::fs::copy(&fixture, &copy).unwrap();
    let result = native::run_analyzer_cached(&copy, |_, _| {});
    let real_entry = analysis::cache::entry_path(&real, &copy);
    let redirected_entry = analysis::cache::entry_path(&native::analyzer_cache_root(), &copy);
    let _ = std::fs::remove_dir_all(&scratch);
    assert!(result.is_ok(), "the fixture must analyse");
    // Compared by the entry's own path, so the owner's Studio writing other entries meanwhile
    // cannot fail it.
    assert!(
        real_entry.is_none_or(|p| !p.exists()),
        "the user's analyzer cache gained an entry"
    );
    assert!(
        redirected_entry.is_some_and(|p| p.exists()),
        "the redirected cache has the entry"
    );
}
