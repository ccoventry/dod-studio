//! Where the analyzer cache lives: `analysis::cache` holds the format.

use std::path::PathBuf;

/// The analyzer cache folder.
///
/// A build that redirects the activity log (a unit-test build, or the
/// `test-log-redirect` feature that every crate's tests link, see
/// `redirects_by_build` in `lib.rs`) also redirects the cache to a temp folder,
/// so `cargo test` never adds entries for scratch demos to the developer's own
/// cache (#2030).
pub fn analyzer_cache_root() -> PathBuf {
    if crate::redirects_by_build() {
        return std::env::temp_dir().join("dod_studio_test_analyzer_cache");
    }
    crate::shared::paths::get_appdata_dir().join("analyzer_cache")
}
