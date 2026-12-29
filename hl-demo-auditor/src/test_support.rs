//! What this crate's tests share.

use std::path::{Path, PathBuf};

/// An empty folder under the system's temp folder, removed when dropped, so a
/// failed test leaves nothing behind either (`native::test_support::Scratch`,
/// which this crate can't use: `native` depends on it).
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// `tag` names the test: two tests that share one share the folder.
    pub(crate) fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("auditor_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("could not create the scratch folder");
        Self(dir)
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // A panic here would replace a failed assertion's message.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
