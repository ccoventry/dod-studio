//! The demos a batch writes into the game's folder before its game starts:
//! the patched ones (`dodstudio_chain_NN.dem`, the primer) and the plain
//! copies a Seek Between Clips batch plays from (`source_copies`). The capture
//! engine's own clean-up only knows them once the engine runs, so until then
//! this holds them: a batch cancelled or failed while it gets its demos ready
//! leaves none of them behind.

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Deletes the demos written so far when dropped, whatever the auto-clear
/// settings say, as the engine does for a batch that stops before its launch.
/// Drop it before the running flag goes down: the next batch writes demos of
/// the same names.
#[derive(Debug)]
pub struct PreparedDemos(Mutex<Vec<PathBuf>>);

impl PreparedDemos {
    /// `copies` are the source copies already made (none for a patched batch).
    pub fn new(copies: Vec<PathBuf>) -> Self {
        Self(Mutex::new(copies))
    }

    /// `demo` is about to be written, so one left half written goes too.
    pub fn writing(&self, demo: &Path) {
        lock_or_recover(&self.0).push(demo.to_path_buf());
    }

    /// The batch reached the capture engine, which cleans up from here.
    pub fn hand_over(self) {
        lock_or_recover(&self.0).clear();
    }
}

impl Drop for PreparedDemos {
    fn drop(&mut self) {
        if let Some(line) = remove(std::mem::take(&mut *lock_or_recover(&self.0))) {
            crate::log_markdown(&line);
        }
    }
}

/// Removes `demos` and gives the log's line for it. `None` when none went:
/// one that couldn't be removed has a line of its own.
fn remove(mut demos: Vec<PathBuf>) -> Option<String> {
    demos.retain(|demo| demo.exists());
    super::source_copies::remove_all(demos.iter().map(PathBuf::as_path));
    let removed = demos.iter().filter(|demo| !demo.exists()).count();
    (removed > 0).then(|| crate::messages::source_copies::unplayed_demos_removed(removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game folder with the demos a batch wrote and one of the user's.
    fn dod(name: &str) -> (crate::test_support::Scratch, Vec<PathBuf>, PathBuf) {
        let dir = crate::test_support::Scratch::new(name);
        let written = [
            "dodstudio_src_01_a.dem",
            "dodstudio_chain_01.dem",
            "dodstudio_chain_02.dem",
        ]
        .map(|name| dir.path().join(name))
        .to_vec();
        let kept = dir.path().join("dodstudio_chain_03.dem");
        for demo in written.iter().chain([&kept]) {
            std::fs::write(demo, b"HLDEMO").unwrap();
        }
        (dir, written, kept)
    }

    /// A Cancel after two of three demos: both go, with the source copy, and
    /// the one this batch never got to is an earlier batch's, left alone.
    #[test]
    fn a_batch_that_ends_before_its_game_leaves_none_of_its_demos() {
        let (_dir, written, kept) = dod("prepared_demos_cancelled");
        let demos = PreparedDemos::new(vec![written[0].clone()]);
        demos.writing(&written[1]);
        demos.writing(&written[2]);
        // Interrupted before it was made: nothing to remove, nothing to say.
        demos.writing(&written[2].with_file_name("dodstudio_chain_09.dem"));
        drop(demos);
        for demo in &written {
            assert!(!demo.exists(), "{} was left behind", demo.display());
        }
        assert!(kept.exists());
    }

    /// A folder of a demo's name stands in for one another program holds
    /// open: neither can be deleted as a file.
    #[test]
    fn the_log_only_counts_demos_that_went() {
        let (dir, written, _) = dod("prepared_demos_held");
        let held = dir.path().join("dodstudio_chain_04.dem");
        std::fs::create_dir(&held).unwrap();
        assert_eq!(remove(vec![held.clone()]), None);
        assert_eq!(
            remove(vec![held, written[0].clone()]),
            Some(crate::messages::source_copies::unplayed_demos_removed(1))
        );
    }

    #[test]
    fn a_batch_handed_to_the_engine_keeps_its_demos() {
        let (_dir, written, _) = dod("prepared_demos_handed_over");
        let demos = PreparedDemos::new(vec![written[0].clone()]);
        demos.writing(&written[1]);
        demos.hand_over();
        assert!(written.iter().all(|demo| demo.exists()));
    }
}
