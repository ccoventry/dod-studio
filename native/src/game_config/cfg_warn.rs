//! Reporting what the game's own configs set that the pipeline depends on.

use super::{cfg_scan, game_dir_for};
use crate::patch::types::PatcherConfig;
use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Report anything the game's configs set that the pipeline depends on.
///
/// Read-only, and advisory: the user's configs are theirs to change. This only
/// makes sure a value the app never hears about does not stay invisible.
pub(crate) fn warn_about_game_cfgs(config: &PatcherConfig) {
    let Some(dir) = game_dir_for(config) else {
        return;
    };
    if let Some(line) = warning_once(&dir, &cfg_scan::scan_cached(&dir)) {
        crate::log_markdown(&line);
    }
}

/// The warning for what `scan` of `dir` sets, unless the same values were
/// already warned about for that folder. This is called per demo, and a
/// batch of forty would otherwise write the same paragraph into the activity
/// log forty times, which is how a warning worth reading becomes one nobody
/// reads. Keyed by the values as well as the folder: each batch reads the
/// configs afresh (#2300), so a value changed between batches is warned
/// about in the next one, and a folder that sets none clears its mark.
fn warning_once(dir: &Path, scan: &cfg_scan::CfgScan) -> Option<String> {
    static WARNED: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    let mut warned = lock_or_recover(WARNED.get_or_init(Default::default));
    let found = scan.effective_settings();
    if found.is_empty() {
        warned.remove(dir);
        return None;
    }
    let lines: Vec<String> = found
        .iter()
        .map(|s| {
            format!(
                "`{} {}` in `{}` line {}",
                s.cvar,
                s.value,
                s.file_name(),
                s.line
            )
        })
        .collect();
    let text = lines.join(", ");
    if warned.get(dir) == Some(&text) {
        return None;
    }
    warned.insert(dir.to_path_buf(), text.clone());
    Some(crate::messages::decal_flush_game_cfgs_set_values(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_game;

    #[test]
    fn a_value_changed_between_batches_is_warned_about_again() {
        let (root, _exe) = fake_game(
            "cfg_warn_changed",
            "exec movie.cfg\n",
            Some("r_decals 512\n"),
        );
        let dir = root.join("dod");
        let first = warning_once(&dir, &cfg_scan::scan(&dir)).unwrap();
        assert!(
            first.contains("`r_decals 512` in `movie.cfg` line 1"),
            "{first}"
        );
        assert_eq!(
            warning_once(&dir, &cfg_scan::scan(&dir)),
            None,
            "once per batch's demos"
        );

        std::fs::write(dir.join("movie.cfg"), "r_decals 0\n").unwrap();
        let second = warning_once(&dir, &cfg_scan::scan(&dir)).unwrap();
        assert!(
            second.contains("`r_decals 0` in `movie.cfg` line 1"),
            "{second}"
        );
    }

    #[test]
    fn a_value_removed_and_set_again_is_warned_about_again() {
        let (root, _exe) = fake_game("cfg_warn_back", "exec movie.cfg\n", Some("r_decals 512\n"));
        let dir = root.join("dod");
        assert!(warning_once(&dir, &cfg_scan::scan(&dir)).is_some());
        std::fs::write(dir.join("movie.cfg"), "echo hi\n").unwrap();
        assert_eq!(warning_once(&dir, &cfg_scan::scan(&dir)), None);
        std::fs::write(dir.join("movie.cfg"), "r_decals 512\n").unwrap();
        assert!(warning_once(&dir, &cfg_scan::scan(&dir)).is_some());
    }
}
