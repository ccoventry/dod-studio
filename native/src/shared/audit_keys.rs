//! The Demo Auditor's memory of the demos it read (`hl_demo_auditor::KeyCache`,
//! `audit_keys.json`), opened so that it tells drives apart. Losing it costs a
//! scan time, but for a backup that is only in the cloud by now also the proof
//! that it is one (#1331), so what goes wrong with the file is in the activity
//! log.

use std::path::Path;

use hl_demo_auditor::KeyCache;

use crate::log_markdown;
use crate::messages::audit_keys as messages;
use crate::sys::file_in_use::{retry_replace_in_use, retry_while_in_use};

/// The cache saved at `file`, which knows another stick at the same letter from
/// the one it read; empty when there is none, or none that can be read.
pub fn load(file: &Path) -> KeyCache {
    retry_while_in_use(|| KeyCache::read(file))
        .unwrap_or_else(|e| {
            log_markdown(&messages::not_read(file.display(), e));
            KeyCache::default()
        })
        .by_drive(crate::sys::volume::serial_of)
}

/// Saves what `cache` learned to `file`. What a failed save leaves out is saved
/// by the next one.
pub fn save(cache: &mut KeyCache, file: &Path) {
    match retry_replace_in_use(|| cache.save(file)) {
        Ok(None) => {}
        Ok(Some(aside)) => log_markdown(&messages::set_aside(file.display(), aside.display())),
        Err(e) => log_markdown(&messages::not_saved(file.display(), e)),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use hl_demo_auditor::Stamp;

    use super::*;

    #[test]
    fn what_is_saved_names_its_drive() {
        let dir = crate::test_support::Scratch::new("audit_keys");
        let (file, demo) = (dir.join("audit_keys.json"), dir.join("a.dem"));
        let stamp = Stamp {
            size: 10,
            modified_ns: 1_000,
        };
        let mut cache = load(&file);
        cache.put(&demo, stamp, 7);
        save(&mut cache, &file);
        let volume = load(&file).entry(&demo, stamp).map(|e| e.volume);
        assert_eq!(volume, Some(crate::sys::volume::serial_of(dir.path())));
        // A cut-off one costs no error, and is kept.
        std::fs::write(&file, b"{\"version\":1,").unwrap();
        let mut cache = load(&file);
        cache.put(&demo, stamp, 7);
        save(&mut cache, &file);
        let kept: Vec<PathBuf> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().contains("broken"))
            .collect();
        assert_eq!(kept.len(), 1);
    }
}
