//! Demos that DoD Studio's own tests made, told from a player's (#2135).
//!
//! A test names every demo it writes `dstest_...` and keeps it in a folder of
//! its own; one the game has to play goes in a `dstest` folder inside the
//! install's `dod` (`docs/pr_rules.md`). Studio's folder scans leave both out
//! unless the "Show Test Demos" setting is on. Only that prefix and that
//! folder name count: a name like `_split1` or `recovered_` can be a player's
//! own demo, so nothing is told from it.
//!
//! The rule lives here because `native` depends on this crate and both walk
//! folders for demos.

use crate::walk::comparable_path;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// What a test-made demo's file name starts with.
pub const TEST_DEMO_PREFIX: &str = "dstest_";
/// The folder test-made demos are kept in where the game has to play them.
pub const TEST_DEMO_FOLDER: &str = "dstest";

/// The saved "Show Test Demos" setting ([`set_shown`]).
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Hands the "Show Test Demos" setting over, on load and on every save.
pub fn set_shown(shown: bool) {
    SHOWN.store(shown, Ordering::Relaxed);
}

/// Whether folder scans list test-made demos. Off until [`set_shown`].
pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// `stem` as a test tool names a demo it writes: with [`TEST_DEMO_PREFIX`],
/// added only when it isn't there yet.
pub fn test_demo_name(stem: &str) -> String {
    if has_test_prefix(stem) {
        stem.to_string()
    } else {
        format!("{TEST_DEMO_PREFIX}{stem}")
    }
}

fn has_test_prefix(name: &str) -> bool {
    name.get(..TEST_DEMO_PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(TEST_DEMO_PREFIX))
}

/// Whether `folder` is a [`TEST_DEMO_FOLDER`] or lies inside one.
fn in_test_folder(folder: &Path) -> bool {
    folder.components().any(|part| {
        part.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(TEST_DEMO_FOLDER)
    })
}

/// Which of the demos found under some picked folders a scan leaves out.
#[derive(Debug, Clone)]
pub struct TestDemoFilter {
    shown: bool,
    /// The picked folders that are test folders themselves: the user asked
    /// for those by name, so everything in them is listed.
    picked_test_folders: Vec<PathBuf>,
}

impl TestDemoFilter {
    /// The filter for a scan of `roots`, by the saved setting ([`shown`]).
    pub fn saved<P: AsRef<Path>>(roots: &[P]) -> Self {
        Self::new(shown(), roots)
    }

    /// The filter for a scan of `roots`; `shown` leaves nothing out.
    pub fn new<P: AsRef<Path>>(shown: bool, roots: &[P]) -> Self {
        Self {
            shown,
            picked_test_folders: roots
                .iter()
                .map(|root| root.as_ref().to_path_buf())
                .filter(|root| in_test_folder(root))
                .collect(),
        }
    }

    /// Whether the user asked for test-made demos: by the setting, or by
    /// picking a test folder.
    pub fn lists_test_demos(&self) -> bool {
        self.shown || !self.picked_test_folders.is_empty()
    }

    fn lists_everything_at(&self, path: &Path) -> bool {
        self.shown
            || self
                .picked_test_folders
                .iter()
                .any(|picked| path.starts_with(picked))
    }

    /// Whether the scan leaves out the demo (or archive) at `file`, a path
    /// found under one of the roots.
    pub fn hides(&self, file: &Path) -> bool {
        let named_test = file
            .file_name()
            .is_some_and(|name| has_test_prefix(&name.to_string_lossy()));
        (named_test || file.parent().is_some_and(in_test_folder)) && !self.lists_everything_at(file)
    }

    /// Whether everything in `folder` is left out: it is a test folder, or
    /// inside one, that nobody picked.
    pub fn hides_folder(&self, folder: &Path) -> bool {
        in_test_folder(folder) && !self.lists_everything_at(folder)
    }

    /// Takes the left-out ones out of `files` and returns how many files they
    /// were. Overlapping roots find a file twice: it counts once, and not at
    /// all when it stays in `files` through a test folder the user picked.
    pub fn take_out(&self, files: &mut Vec<PathBuf>) -> usize {
        let mut hidden = HashSet::new();
        files.retain(|file| {
            let hides = self.hides(file);
            if hides {
                hidden.insert(comparable_path(file));
            }
            !hides
        });
        if !hidden.is_empty() {
            for file in files.iter() {
                hidden.remove(&comparable_path(file));
            }
        }
        hidden.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path under the made-up install the tests scan.
    fn at(rel: &str) -> PathBuf {
        Path::new("games").join("dod").join(rel)
    }

    #[test]
    fn a_dstest_name_or_folder_is_left_out_in_any_case() {
        let filter = TestDemoFilter::new(false, &[at("")]);
        for test_made in [
            "dstest_a.dem",
            "DSTEST_A.DEM",
            "old/dstest_a_split1_anzio.dem",
            "dstest/a.dem",
            "DsTest/deeper/a.dem",
        ] {
            assert!(filter.hides(&at(test_made)), "{test_made}");
        }
    }

    #[test]
    fn a_players_demo_is_never_left_out() {
        let filter = TestDemoFilter::new(false, &[at("")]);
        for own in [
            "match_split1_anzio.dem",
            "recovered_m1_h2_v1.dem",
            "match (1).dem",
            "match_repaired.dem",
            "my_dstest_a.dem",
            "dstest.dem",
            "dstest-a.dem",
            "dstests/a.dem",
            "dstest_old/a.dem",
            "tests/a.dem",
            // Shorter than the prefix, and a letter that ends past it.
            "ds.dem",
            "dstestü.dem",
        ] {
            assert!(!filter.hides(&at(own)), "{own}");
        }
    }

    #[test]
    fn a_picked_test_folder_lists_everything_in_it() {
        let filter = TestDemoFilter::new(false, &[at("dstest"), at("lan")]);
        assert!(!filter.hides(&at("dstest/dstest_a.dem")));
        assert!(!filter.hides(&at("dstest/deeper/a.dem")));
        assert!(!filter.hides_folder(&at("dstest/deeper")));
        // The other picked folder keeps the rule.
        assert!(filter.hides(&at("lan/dstest_a.dem")));
        assert!(filter.hides_folder(&at("lan/dstest")));
    }

    #[test]
    fn a_picked_folder_that_only_holds_test_demos_still_leaves_them_out() {
        let filter = TestDemoFilter::new(false, &[at("2135")]);
        assert!(filter.hides(&at("2135/dstest_a.dem")));
        assert!(!filter.hides_folder(&at("2135")));
    }

    #[test]
    fn the_setting_lists_them_all() {
        let filter = TestDemoFilter::new(true, &[at("")]);
        assert!(!filter.hides(&at("dstest_a.dem")));
        assert!(!filter.hides(&at("dstest/a.dem")));
        assert!(!filter.hides_folder(&at("dstest")));
    }

    #[test]
    fn take_out_counts_what_it_took() {
        let filter = TestDemoFilter::new(false, &[at("")]);
        let mut files = vec![at("a.dem"), at("dstest_a.dem"), at("dstest/b.dem")];
        assert_eq!(filter.take_out(&mut files), 2);
        assert_eq!(files, [at("a.dem")]);
        assert_eq!(filter.take_out(&mut files), 0);
    }

    #[test]
    fn a_demo_found_through_two_roots_counts_once_and_not_when_it_stays() {
        let filter = TestDemoFilter::new(false, &[at(""), at("old")]);
        let mut files = vec![at("old/dstest_a.dem"), at("old/dstest_a.dem")];
        assert_eq!(filter.take_out(&mut files), 1);

        // The test folder picked in another letter case, beside a folder
        // around it: the walk finds the demo once by each spelling.
        let filter = TestDemoFilter::new(false, &[at(""), at("DSTEST")]);
        let mut files = vec![at("dstest/a.dem"), at("DSTEST/a.dem")];
        assert_eq!(filter.take_out(&mut files), 0);
        assert_eq!(files, [at("DSTEST/a.dem")]);
    }

    #[test]
    fn test_demos_are_asked_for_by_the_setting_or_a_picked_test_folder() {
        assert!(!TestDemoFilter::new(false, &[at("lan")]).lists_test_demos());
        assert!(TestDemoFilter::new(false, &[at("lan"), at("dstest/a")]).lists_test_demos());
        assert!(TestDemoFilter::new(true, &[at("lan")]).lists_test_demos());
    }

    #[test]
    fn a_tool_adds_the_prefix_once() {
        assert_eq!(test_demo_name("a_split1"), "dstest_a_split1");
        assert_eq!(test_demo_name("dstest_a_split1"), "dstest_a_split1");
    }
}
