//! An integration test binary has `cfg(test)` off in `native`, so only the `test-log-redirect`
//! feature redirects the analyzer cache and the entity counts (#2030, as #1883 does for the
//! activity log): a test that scans a scratch demo must never add an entry to the developer's own.

use native::patch::entity_counts::{EntityCounts, FileId};
use native::shared::paths;

#[test]
fn the_analyzer_cache_root_in_a_test_is_not_the_users_cache() {
    let real = paths::get_appdata_dir().join("analyzer_cache");
    let root = native::analyzer_cache_root();
    assert_ne!(root, real);
    assert!(
        root.ends_with("dod_studio_test_analyzer_cache"),
        "{}",
        root.display()
    );
}

/// One analysis writes both, and the files it left are deleted again: the scratch demo's path and
/// modified time are new every run, so they would pile up in the temp folder.
#[test]
fn analysing_a_scratch_demo_adds_nothing_to_the_users_cache_or_counts() {
    let real_cache = paths::get_appdata_dir().join("analyzer_cache");
    let real_counts = EntityCounts::at(&paths::get_local_appdata_dir().join("entity_counts"));
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("test-fixtures")
        .join("ci_fixture.dem");
    let scratch = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("cache_redirect_{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let copy = scratch.join("scratch.dem");
    std::fs::copy(&fixture, &copy).unwrap();
    // A count is named for the demo's contents and modified time, not its path. A copy keeps the
    // fixture's time on Windows, so without a new one the developer's own count of the fixture
    // would read as this test's.
    let file = std::fs::File::options().write(true).open(&copy).unwrap();
    file.set_modified(std::time::SystemTime::now()).unwrap();
    drop(file);

    let result = native::run_analyzer_cached(&copy, |_, _| {});
    let id = FileId::of(&copy).unwrap();
    let real_entry = analysis::cache::entry_path(&real_cache, &copy).unwrap();
    let entry = analysis::cache::entry_path(&native::analyzer_cache_root(), &copy).unwrap();
    let count = EntityCounts::studio().file(&id);
    // Looked at by their own paths, so the owner's Studio writing other entries meanwhile cannot
    // fail this.
    let in_users_cache = real_entry.exists();
    let in_users_counts = real_counts.file(&id).exists();
    let (in_cache, in_counts) = (entry.exists(), count.exists());
    for left in [&entry, &entry.with_extension("players.json"), &count] {
        let _ = std::fs::remove_file(left);
    }
    let _ = std::fs::remove_dir_all(&scratch);

    assert!(result.is_ok(), "the fixture must analyse");
    assert!(!in_users_cache, "the user's analyzer cache gained an entry");
    assert!(!in_users_counts, "the user's entity counts gained one");
    assert!(in_cache, "the redirected cache has the entry");
    assert!(in_counts, "the redirected counts have the demo's");
}
