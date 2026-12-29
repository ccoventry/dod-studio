//! The Demo Auditor's memory of the demos it read (`hl_demo_auditor::KeyCache`),
//! opened so that it tells drives apart.

use std::path::Path;

use hl_demo_auditor::KeyCache;

/// The cache saved at `file`, which knows another stick at the same letter from
/// the one it read.
pub fn load(file: &Path) -> KeyCache {
    KeyCache::load(file).by_drive(crate::sys::volume::serial_of)
}
