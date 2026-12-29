//! A demo that may be deleted because another copy stays (the Demo Auditor's
//! Duplicates, #844). The two are compared first and the delete can come
//! minutes later, after every other copy was compared, so both must still be
//! as they were then.

use std::path::{Path, PathBuf};

use crate::{Stamp, comparable_path, stamp};

/// A copy and the one that stays, as they were just before they were compared.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyAndKept {
    copy: PathBuf,
    kept: PathBuf,
    seen: Option<(Stamp, Stamp)>,
}

impl CopyAndKept {
    /// Taken before the compare, so a file written to meanwhile shows.
    pub fn look(copy: &Path, kept: &Path) -> Self {
        Self {
            copy: copy.to_path_buf(),
            kept: kept.to_path_buf(),
            seen: stamps(copy, kept),
        }
    }

    pub fn copy(&self) -> &Path {
        &self.copy
    }

    pub fn kept(&self) -> &Path {
        &self.kept
    }

    /// Whether both are still there with the size and date they had.
    pub fn is_unchanged(&self) -> bool {
        self.seen.is_some() && self.seen == stamps(&self.copy, &self.kept)
    }
}

/// What became of a copy in [`delete_unchanged`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deleted {
    Yes,
    /// It or the copy that stays is not as it was when they were compared:
    /// left alone.
    Changed,
    /// Why it couldn't be deleted.
    Failed(String),
}

/// Deletes the copies of `pairs`, `at_once` at a time, looking at each pair
/// again just before. `delete` gets the copies to delete now and answers for
/// each: `None` when it went, else why not.
pub fn delete_unchanged(
    pairs: Vec<CopyAndKept>,
    at_once: usize,
    mut delete: impl FnMut(Vec<PathBuf>) -> Vec<Option<String>>,
) -> Vec<(CopyAndKept, Deleted)> {
    let mut outcome = Vec::with_capacity(pairs.len());
    let mut pairs = pairs.into_iter().peekable();
    while pairs.peek().is_some() {
        let (going, changed): (Vec<_>, Vec<_>) = pairs
            .by_ref()
            .take(at_once.max(1))
            .partition(CopyAndKept::is_unchanged);
        let copies: Vec<PathBuf> = going.iter().map(|pair| pair.copy.clone()).collect();
        let errors = if copies.is_empty() {
            Vec::new()
        } else {
            delete(copies)
        };
        let went = |error: Option<String>| error.map_or(Deleted::Yes, Deleted::Failed);
        outcome.extend(going.into_iter().zip(errors.into_iter().map(went)));
        outcome.extend(changed.into_iter().map(|pair| (pair, Deleted::Changed)));
    }
    outcome
}

fn stamps(copy: &Path, kept: &Path) -> Option<(Stamp, Stamp)> {
    Some((stamp(copy)?, stamp(kept)?))
}

/// Which of `pairs` (a copy to delete, the copy that stays) name a kept copy
/// that is to be deleted too, however it is spelled: nothing would be left of
/// such a demo.
pub fn kept_goes_too(pairs: &[(&Path, &Path)]) -> Vec<bool> {
    let going: std::collections::HashSet<String> = pairs
        .iter()
        .map(|(copy, _)| comparable_path(copy))
        .collect();
    pairs
        .iter()
        .map(|(_, kept)| going.contains(&comparable_path(kept)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_pair_holds_only_while_both_files_are_as_they_were() {
        let dir = Scratch::new("kept_copy");
        let (copy, kept) = (dir.join("copy.dem"), dir.join("kept.dem"));
        fs::write(&copy, b"HLDEMO").unwrap();
        fs::write(&kept, b"HLDEMO").unwrap();
        let pair = CopyAndKept::look(&copy, &kept);
        assert!(pair.is_unchanged());
        // Written to since: another size, then another date alone.
        fs::write(&kept, b"HLDEMO and more").unwrap();
        assert!(!pair.is_unchanged());
        let pair = CopyAndKept::look(&copy, &kept);
        let later = SystemTime::now() + Duration::from_secs(60);
        let file = fs::File::options().write(true).open(&kept).unwrap();
        file.set_modified(later).unwrap();
        assert!(!pair.is_unchanged());
        // The one that stays is gone, before the look or after it.
        let pair = CopyAndKept::look(&copy, &kept);
        fs::remove_file(&kept).unwrap();
        assert!(!pair.is_unchanged());
        assert!(!CopyAndKept::look(&copy, &kept).is_unchanged());
    }

    /// The kept copy goes away while the first copies are deleted: the ones
    /// after it stay.
    #[test]
    fn a_copy_stays_when_its_kept_one_went_away_during_the_delete() {
        let dir = Scratch::new("kept_copy_gone");
        let file = |name: &str| {
            fs::write(dir.join(name), b"HLDEMO").unwrap();
            dir.join(name)
        };
        let (kept, a, b, c) = (file("kept"), file("a"), file("b"), file("c"));
        let pairs = [&a, &b, &c].map(|copy| CopyAndKept::look(copy, &kept));
        let mut calls = 0;
        let outcome = delete_unchanged(pairs.to_vec(), 2, |copies| {
            calls += 1;
            fs::remove_file(&a).unwrap();
            fs::remove_file(&kept).unwrap();
            assert_eq!(copies, [a.clone(), b.clone()]);
            vec![None, Some("in use".into())]
        });
        let of = |copy: &Path| {
            let found = outcome.iter().find(|(pair, _)| pair.copy() == copy);
            found.map(|(_, what)| what.clone()).unwrap()
        };
        assert_eq!(of(&a), Deleted::Yes);
        assert_eq!(of(&b), Deleted::Failed("in use".into()));
        assert_eq!(of(&c), Deleted::Changed);
        assert!(c.is_file());
        assert_eq!(calls, 1, "nothing was left to delete the second time");
    }

    #[test]
    fn a_kept_copy_that_is_deleted_too_is_found_in_any_case() {
        let p = Path::new;
        let pairs = [
            (p(r"C:\a.dem"), p(r"D:\a.dem")),
            (p(r"\\?\D:\A.dem"), p(r"C:\a.dem")),
            (p(r"C:\b.dem"), p(r"D:\b.dem")),
        ];
        assert_eq!(kept_goes_too(&pairs), [true, true, false]);
    }
}
