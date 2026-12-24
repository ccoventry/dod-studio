//! What Consolidate (#872) must know about a listed demo besides its path:
//! whether it is one of Studio's own copies, whether reading it would
//! download it, and whether it is the original an in-place protocol-47
//! convert kept beside its converted demo (#1553).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use super::paths::{comparable, is_inside};
use crate::patch::protocol47_files::{kept, swap};
use crate::patch::source_copies::is_copy_file_name;
use crate::shared::paths;
use crate::sys::cloud_file::CloudCheck;

/// What a listed demo is, as far as moving it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    /// A demo like any other.
    Ordinary,
    /// Studio's own: a copy in its data folders (an All drives audit walks
    /// them too), or a batch's scratch demo in the game folder. Never moved,
    /// never recycled, never a reason to recycle a copy of it.
    StudioFile,
    /// Its data is in the cloud, not on this PC. Moving it would download it
    /// and take it off the cloud drive, so it stays (#992). For a `_p47`
    /// name, the demo that name belongs to: the two stay together.
    OnlineOnly(Option<PathBuf>),
    /// The kept original of this converted demo: it goes where that goes.
    KeptOriginalOf(PathBuf),
}

/// Tells what each demo is, from the disk. Asks each folder's drive once.
pub(super) struct Teller {
    cloud: RefCell<CloudCheck>,
    /// Studio's data folders, as [`comparable`] writes them.
    studio: Vec<String>,
}

impl Teller {
    pub(super) fn new() -> Self {
        let studio = [paths::get_appdata_dir(), paths::get_local_appdata_dir()];
        Self {
            cloud: RefCell::new(CloudCheck::new()),
            studio: studio
                .iter()
                .map(|d| comparable(&d.to_string_lossy()))
                .collect(),
        }
    }

    pub(super) fn about(&self, demo: &Path) -> About {
        if self.is_studio_file(demo) {
            return About::StudioFile;
        }
        // Before the kept-original check, which reads the file.
        if self.cloud.borrow_mut().is_online_only(demo) {
            return About::OnlineOnly(swap::partner_of_kept(demo));
        }
        match kept::converted_partner(demo) {
            Some(demo) => About::KeptOriginalOf(demo),
            None => About::Ordinary,
        }
    }

    fn is_studio_file(&self, demo: &Path) -> bool {
        let cmp = comparable(&demo.to_string_lossy());
        let name = cmp.rsplit('\\').next().unwrap_or_default();
        self.studio.iter().any(|folder| is_inside(&cmp, folder))
            || is_copy_file_name(name)
            || paths::is_chain_demo_filename(name)
            || name.strip_suffix(".dem") == Some(paths::PRIMER_DEMO_STEM)
            || paths::preview_sidecar(demo).is_some()
    }
}
