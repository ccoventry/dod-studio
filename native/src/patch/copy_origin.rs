//! Which demo a copy the game plays was made from.
//!
//! The game names the file it plays in its requests to Studio (the Review
//! tab's From the start and From here, the damaged-demo notice), and while it
//! plays one of Studio's copies (`protocol48_copies`, `trimmed_copies`) that
//! is the copy, which no Master Demo Queue row holds. Each copy's analyzer
//! cache entry keeps the file info of the demo it was made from
//! (`copy_cache::seed_analysis`), so that is read back here. A copy of a
//! copy (a converted copy of a trimmed one, in a batch) gets the entry it
//! was made from and names the first original in one step; only its
//! folder's key says a trimmed copy came between. An entry that names
//! another copy is followed back ([`origin`]).
//!
//! A review from the game only takes a chain of converted copies
//! ([`original_for_review`]): a review never trims, so reviewing the
//! original of a trimmed copy would play a demo over the engine's limit.
//! A damaged-demo notice takes any chain ([`original_of`]).

use std::path::{Path, PathBuf};

/// The two kinds of copy, by the folder they live in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum CopyKind {
    Converted,
    Trimmed,
}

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

    /// The kind of copy `file` is, or `None` when it is under neither root.
    /// Canonical on both sides: the game may name the copy in another case
    /// or with other slashes than Studio wrote it.
    fn kind_of(&self, file: &Path) -> Option<CopyKind> {
        let file = std::fs::canonicalize(file).ok()?;
        let under = |root: &Path| std::fs::canonicalize(root).is_ok_and(|r| file.starts_with(r));
        if under(&self.converted) {
            Some(CopyKind::Converted)
        } else if under(&self.trimmed) {
            Some(CopyKind::Trimmed)
        } else {
            None
        }
    }
}

/// The demo at the start of a chain of copies.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    /// The demo itself, not a copy: what the Master Demo Queue holds.
    pub original: PathBuf,
    /// Whether a trimmed copy may be on the way from it: a step is a trimmed
    /// copy, or a copy that wasn't made straight from the file its entry
    /// names. A converted copy of a trimmed copy names the first original
    /// itself, since its entry is the trimmed copy's, and only its folder,
    /// keyed by the file it was made from, tells (see [`made_straight_from`]).
    pub through_trimmed: bool,
}

/// The longest chain followed. A copy's entry is the one it was made from,
/// so it names the first original in one step, a converted copy of a trimmed
/// copy too; a longer chain only comes of an entry written again since (a
/// trimmed copy read as itself before its converted copy was made), and a
/// loop of such entries ends here.
const MAX_CHAIN: usize = 4;

/// Where `demo` was copied from, under `roots`, read from the cache at
/// `cache_root`; `None` when it isn't a copy, or a step of its chain can't
/// be followed (see [`made_from`]).
pub fn origin(roots: &CopyRoots, cache_root: &Path, demo: &Path) -> Option<Origin> {
    let mut file = demo.to_path_buf();
    let mut through_trimmed = false;
    let mut steps = 0;
    while let Some(kind) = roots.kind_of(&file) {
        if steps == MAX_CHAIN {
            return None;
        }
        let from = made_from(cache_root, &file)?;
        through_trimmed |= kind == CopyKind::Trimmed || !made_straight_from(&file, &from);
        file = from;
        steps += 1;
    }
    (steps > 0).then_some(Origin {
        original: file,
        through_trimmed,
    })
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

/// Whether `copy` was made from `original` itself: each copy's folder ends
/// with the size-and-header key of the file it was made from
/// (`protocol48_copies::copy_path`, `trimmed_copies::copy_path`).
fn made_straight_from(copy: &Path, original: &Path) -> bool {
    let folder = copy.parent().and_then(|p| p.file_name());
    match (folder, crate::utils::demo_hasher::demo_key_text(original)) {
        (Some(folder), Some(key)) => folder.to_string_lossy().ends_with(&format!("-{key}")),
        _ => false,
    }
}

/// The original a review from the game reviews for `demo`: only through
/// converted copies. A review never trims (`protocol48_review` converts,
/// nothing trims), so a demo the game plays a trimmed copy of would be
/// reviewed as the original, over the engine's limit, and close the game
/// where the copy plays: such a copy names itself, as before.
/// Logged when it keeps a copy's own name for that reason.
pub fn original_for_review(demo: &Path) -> Option<PathBuf> {
    let found = origin(&CopyRoots::studio(), &crate::analyzer_cache_root(), demo);
    if let Some(original) = kept_for_trimming(&found) {
        crate::log_markdown(&crate::messages::review_keeps_trimmed_copy(
            demo.display(),
            original.display(),
        ));
    }
    review_original(found)
}

/// [`original_for_review`]'s rule.
fn review_original(origin: Option<Origin>) -> Option<PathBuf> {
    origin.filter(|o| !o.through_trimmed).map(|o| o.original)
}

/// The original [`review_original`] doesn't take because a trimmed copy is
/// on the way from it, if that is why it takes none.
fn kept_for_trimming(origin: &Option<Origin>) -> Option<&Path> {
    origin
        .as_ref()
        .filter(|o| o.through_trimmed)
        .map(|o| o.original.as_path())
}

/// The original at the start of `demo`'s chain of copies, any kind, for a
/// damaged-demo notice: the copies are made from its frames.
pub fn original_of(demo: &Path) -> Option<PathBuf> {
    origin(&CopyRoots::studio(), &crate::analyzer_cache_root(), demo).map(|o| o.original)
}

/// The demo a request from the game means by `demo`, the file it plays:
/// what `original_of` names for it (one of the two above), else `demo`
/// itself. Logged when it names another.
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
