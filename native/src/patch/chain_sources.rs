//! Which demo each patched copy of a batch was made from, listed beside the
//! copies ([`CHAIN_SOURCES_FILE`]). The game plays `dodstudio_chain_03`, which
//! says nothing to the player, so the hook names a problem's demo by this list
//! (`goldsrc-hooks/src/notice/said.rs`, #1602).

use super::PatchJob;
use crate::shared::paths::CHAIN_SOURCES_FILE;
use std::path::Path;

/// Lists the demos of `jobs`, about to be patched. Called only for a batch
/// that plays copies: one that seeks in the demos themselves makes none, and
/// its list would be of copies an earlier batch left. Best effort, since only
/// the names in problem lines need it, but never with an old list left.
pub fn write(jobs: &[PatchJob]) {
    let Some(dir) = jobs.first().and_then(|job| job.output_demo.parent()) else {
        return;
    };
    if let Err(e) = put(&dir.join(CHAIN_SOURCES_FILE), |file| {
        std::fs::write(file, lines(jobs))
    }) {
        crate::log_markdown(&crate::messages::game_problem::sources_not_written(e));
    }
}

/// Writes `file` with `write`, and removes it when that fails.
fn put(file: &Path, write: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    write(file).inspect_err(|_| {
        let _ = std::fs::remove_file(file);
    })
}

/// `<copy><tab><demo's path>`, a line for each job.
fn lines(jobs: &[PatchJob]) -> String {
    jobs.iter()
        .filter_map(|job| {
            let copy = job.output_demo.file_stem()?.to_string_lossy();
            Some(format!("{copy}\t{}\n", job.source_demo))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn job(copy: std::path::PathBuf, source: &str) -> PatchJob {
        PatchJob {
            source_demo: source.to_string(),
            output_demo: copy,
            streaks: Vec::new(),
            target_player: None,
            init_commands: Vec::new(),
            scheduled_commands: Vec::new(),
            director_events: Vec::new(),
            block_routes: Vec::new(),
            blocks: Vec::new(),
        }
    }

    #[test]
    fn each_patched_copys_own_demo_is_listed_beside_it() {
        let dir = Scratch::new("chain_sources");
        let jobs = [
            job(dir.join("dodstudio_chain_01.dem"), r"C:\demos\a.dem"),
            job(dir.join("dodstudio_chain_02.dem"), r"C:\demos\b c.dem"),
        ];
        write(&jobs);
        assert_eq!(
            std::fs::read_to_string(dir.join(CHAIN_SOURCES_FILE)).unwrap(),
            "dodstudio_chain_01\tC:\\demos\\a.dem\ndodstudio_chain_02\tC:\\demos\\b c.dem\n"
        );
        write(&[]);
    }

    /// An old one would put a problem on another batch's demo.
    #[test]
    fn a_list_that_cant_be_written_leaves_no_old_one() {
        let dir = Scratch::new("chain_sources_unwritten");
        let file = dir.join(CHAIN_SOURCES_FILE);
        std::fs::write(&file, "dodstudio_chain_01\told").unwrap();
        let full = |_: &Path| Err(std::io::ErrorKind::StorageFull.into());
        assert!(put(&file, full).is_err());
        assert!(!file.exists());
    }
}
