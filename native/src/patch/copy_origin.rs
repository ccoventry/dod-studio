//! Which demo a copy the game plays was made from.
//!
//! The game names the file it plays in its requests to Studio (the Review
//! tab's From the start and From here, the damaged-demo notice), and while it
//! plays one of Studio's copies (`protocol48_copies`, `trimmed_copies`) that
//! is the copy, which no Master Demo Queue row holds. Each copy's analyzer
//! cache entry keeps the file info of the demo it was made from
//! (`copy_cache::seed_analysis`), so that is read back here. A copy of a
//! copy (a converted copy of a trimmed one) gets the entry it was made from
//! and names the first original in one step. An entry that names another
//! copy is followed back ([`origin`]).
//!
//! Every request takes the original at the start of the chain
//! ([`original_of`]), a trimmed copy's too: a review trims the original
//! again for the configured engine, as a capture batch does (Studio's
//! `review_copies`), so it plays the same copy rather than a demo over the
//! engine's limit.

use std::path::{Path, PathBuf};

/// Where each kind of copy lives.
#[derive(Debug, Clone)]
pub struct CopyRoots {
    /// Converted copies of protocol-47 demos (`protocol48_copies`).
    pub converted: PathBuf,
    /// Copies trimmed under the engine's entity limit (`trimmed_copies`).
    pub trimmed: PathBuf,
}

impl CopyRoots {
    /// Studio's own folders.
    pub fn studio() -> Self {
        Self {
            converted: crate::patch::protocol48_copies::copies_root(),
            trimmed: crate::patch::trimmed_copies::copies_root(),
        }
    }

    /// Whether `file` is under either root. Canonical on both sides: the game
    /// may name the copy in another case or with other slashes than Studio
    /// wrote it.
    fn holds(&self, file: &Path) -> bool {
        let Ok(file) = std::fs::canonicalize(file) else {
            return false;
        };
        let under = |root: &Path| std::fs::canonicalize(root).is_ok_and(|r| file.starts_with(r));
        under(&self.converted) || under(&self.trimmed)
    }
}

/// The longest chain followed. A copy's entry is the one it was made from,
/// so it names the first original in one step, a converted copy of a trimmed
/// copy too; a longer chain only comes of an entry written again since (a
/// trimmed copy read as itself before its converted copy was made), and a
/// loop of such entries ends here.
const MAX_CHAIN: usize = 4;

/// The demo at the start of `demo`'s chain of copies under `roots`, read
/// from the cache at `cache_root`: the demo itself, not a copy, which is what
/// the Master Demo Queue holds. `None` when it isn't a copy, or a step of its
/// chain can't be followed (see [`made_from`]).
pub fn origin(roots: &CopyRoots, cache_root: &Path, demo: &Path) -> Option<PathBuf> {
    let mut file = demo.to_path_buf();
    let mut steps = 0;
    while roots.holds(&file) {
        if steps == MAX_CHAIN {
            return None;
        }
        file = made_from(cache_root, &file)?;
        steps += 1;
    }
    (steps > 0).then_some(file)
}

/// One step back: the file `copy`'s current entry names, with its dots
/// worked out (an entry the game's own analyze request wrote keeps them),
/// when that is another file and still the size the entry saw (else it
/// isn't the demo the copy was made from any more).
fn made_from(cache_root: &Path, copy: &Path) -> Option<PathBuf> {
    let info = analysis::cache::fresh_file_info(cache_root, copy)?;
    let original = crate::shared::paths::without_dots(Path::new(&info.path));
    let same_size =
        std::fs::metadata(&original).is_ok_and(|m| m.is_file() && m.len() == info.size_bytes);
    let other_file = std::fs::canonicalize(&original).ok()? != std::fs::canonicalize(copy).ok()?;
    (same_size && other_file).then_some(original)
}

/// The original at the start of `demo`'s chain of copies, any kind: what a
/// review from the game reviews (it makes the same copies again) and what a
/// damaged-demo notice repairs (the copies are made from its frames).
pub fn original_of(demo: &Path) -> Option<PathBuf> {
    origin(&CopyRoots::studio(), &crate::analyzer_cache_root(), demo)
}

/// The demo a request from the game means by `demo`, the file it plays:
/// what `original_of` (the function above, outside tests) names for it,
/// else `demo` itself. Logged when it names another.
pub fn queued_demo(demo: PathBuf, original_of: impl Fn(&Path) -> Option<PathBuf>) -> PathBuf {
    match original_of(&demo) {
        Some(original) => {
            crate::log_markdown(&crate::messages::game_plays_copy(
                demo.display(),
                original.display(),
            ));
            original
        }
        None => demo,
    }
}

#[cfg(test)]
#[path = "copy_origin_tests.rs"]
mod tests;
