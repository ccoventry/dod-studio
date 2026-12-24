//! The export folders each render job goes to, and how a change to them
//! reaches it (#1430). A job is queued with the folders in effect then (the
//! open project's own, #1085, else Settings') and keeps them, as it keeps its
//! codec: a clip of one project never lands in another's folder because both
//! render in one batch. A change to the list the job was queued from still
//! reaches it until it starts: Render While Capturing keeps one render batch
//! going for a whole capture batch, which can run for days, so this is the
//! only way to steer renders off a drive mid-batch.
//! "Keep free on the Windows drive" needs nothing here: every render reads
//! it as it picks its folder (`native::sys::windows_drive`).

use crate::project_folders::{ProjectFolders, ProjectKey};
use lock_recover::{read_or_recover, write_or_recover};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// The list Settings saved last, with how many times it has changed.
#[derive(Clone, Default)]
pub(crate) struct LiveExportDirs(Arc<RwLock<(u64, Vec<PathBuf>)>>);

impl LiveExportDirs {
    /// Settings were loaded or saved with `dirs`. Counts a change only when
    /// the list differs once [`normalized`]. An emptied list is not taken: a
    /// running batch keeps the folders it has rather than renders failing
    /// for want of one (a new scan refuses without a folder anyway).
    pub fn saved(&self, dirs: &[String]) {
        let dirs = normalized(dirs.iter().map(String::as_str));
        if dirs.is_empty() {
            return;
        }
        let mut live = write_or_recover(&self.0);
        if live.1 != dirs {
            live.0 += 1;
            live.1 = dirs;
        }
    }

    fn snapshot(&self) -> (u64, Vec<PathBuf>) {
        read_or_recover(&self.0).clone()
    }
}

/// The list a job's export folders came from, and its change count then:
/// what [`JobExportDirs::refresh`] looks for a change in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ExportSource {
    Settings {
        seen: u64,
    },
    /// A project's own folders; `seen` is `ProjectFolders`' change stamp.
    Project {
        key: ProjectKey,
        seen: u64,
    },
}

impl ExportSource {
    /// The list in effect now: the open project's when it has its own.
    pub fn now(settings: &LiveExportDirs, projects: &ProjectFolders) -> Self {
        match projects.exporting_project() {
            Some((key, seen)) => Self::Project { key, seen },
            None => Self::Settings {
                seen: settings.snapshot().0,
            },
        }
    }
}

/// A folder list as both sides compare it: each entry trimmed, blank ones
/// left out. The frontend's payload drops only empty strings, Settings' list
/// can hold a blank row, so the same list must not read as a change.
fn normalized<'a>(dirs: impl Iterator<Item = &'a str>) -> Vec<PathBuf> {
    dirs.map(str::trim)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// One render job's export folders, in priority order, and where they came
/// from.
#[derive(Debug, Clone)]
pub(crate) struct JobExportDirs {
    dirs: Vec<PathBuf>,
    source: ExportSource,
}

impl JobExportDirs {
    /// `dirs`, the scan's payload, taken from `source` (read before the scan
    /// walked, so a change while it ran is still news).
    pub fn new(dirs: &[String], source: ExportSource) -> Self {
        Self {
            dirs: normalized(dirs.iter().map(String::as_str)),
            source,
        }
    }

    /// The folders of a job from the recovery file. A `project`'s own are the
    /// `saved` ones, followed again once that project is open. A job that
    /// followed Settings goes to `configured`, Settings' list now; the saved
    /// ones stand in for an empty list.
    pub fn recovered(
        saved: Option<&[String]>,
        project: Option<&str>,
        configured: &[String],
        settings: &LiveExportDirs,
    ) -> Self {
        let saved = saved.unwrap_or_default();
        if let Some(key) = project {
            let source = ExportSource::Project {
                key: ProjectKey::of(key),
                seen: 0,
            };
            return Self::new(saved, source);
        }
        let source = ExportSource::Settings {
            seen: settings.snapshot().0,
        };
        let now = Self::new(configured, source.clone());
        if now.dirs.is_empty() {
            Self::new(saved, source)
        } else {
            now
        }
    }

    pub fn dirs(&self) -> &[PathBuf] {
        &self.dirs
    }

    /// The project whose own folders these are, for the recovery file.
    pub fn project(&self) -> Option<&str> {
        match &self.source {
            ExportSource::Settings { .. } => None,
            ExportSource::Project { key, .. } => Some(key.as_str()),
        }
    }

    /// Takes the name the project these folders are the own ones of has now,
    /// and says whether it was renamed in this run.
    pub fn follow_rename(&mut self, projects: &ProjectFolders) -> bool {
        let ExportSource::Project { key, .. } = &mut self.source else {
            return false;
        };
        let Some(now) = projects.renamed(key) else {
            return false;
        };
        *key = now;
        true
    }

    /// Takes a change to the list these folders came from, and says whether
    /// they differ from the ones before.
    pub fn refresh(&mut self, settings: &LiveExportDirs, projects: &ProjectFolders) -> bool {
        let (seen, news) = match &mut self.source {
            ExportSource::Settings { seen } => {
                let (count, dirs) = settings.snapshot();
                let news = (count != *seen).then_some((count, dirs));
                (seen, news)
            }
            ExportSource::Project { key, seen } => {
                let news = projects.exports_changed_since(key, *seen);
                (seen, news)
            }
        };
        let Some((count, dirs)) = news else {
            return false;
        };
        *seen = count;
        let changed = dirs != self.dirs;
        self.dirs = dirs;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    fn full(name: &str) -> String {
        let root = if cfg!(windows) { "E:\\" } else { "/" };
        format!("{root}{name}")
    }

    /// A job queued now with `dirs`.
    fn queued(dirs: &[&str], live: &LiveExportDirs, projects: &ProjectFolders) -> JobExportDirs {
        let dirs: Vec<String> = dirs.iter().map(|d| d.to_string()).collect();
        JobExportDirs::new(&dirs, ExportSource::now(live, projects))
    }

    /// #1430: removing a folder in Settings while a batch renders reaches
    /// the renders it starts next; before the change they keep their list.
    #[test]
    fn a_queued_job_takes_the_export_folders_saved_after_it() {
        let (live, projects) = (LiveExportDirs::default(), ProjectFolders::default());
        live.saved(&["C:/clips".into(), "D:/clips".into()]);
        let mut job = queued(&["C:/clips", "D:/clips"], &live, &projects);
        assert!(!job.refresh(&live, &projects));

        live.saved(&["D:/clips".into(), "".into()]);
        assert!(job.refresh(&live, &projects));
        assert_eq!(job.dirs(), paths(&["D:/clips"]));
        // News once: the same list later is quiet.
        assert!(!job.refresh(&live, &projects));
    }

    /// Studio seeds the list from settings.json at start: the first save of
    /// some other setting, with the same folders, is no change, even when the
    /// payload carried a blank or padded entry Settings has trimmed.
    #[test]
    fn a_save_with_the_same_folders_is_no_change_however_they_are_padded() {
        let (live, projects) = (LiveExportDirs::default(), ProjectFolders::default());
        live.saved(&["D:/clips".into(), "  ".into()]);
        let mut job = queued(&["D:/clips ", "  "], &live, &projects);
        live.saved(&["D:/clips".into()]);
        live.saved(&[" D:/clips".into(), "".into()]);
        assert!(!job.refresh(&live, &projects));
        assert_eq!(job.dirs(), paths(&["D:/clips"]));
    }

    #[test]
    fn an_emptied_list_keeps_the_folders_a_job_has() {
        let (live, projects) = (LiveExportDirs::default(), ProjectFolders::default());
        live.saved(&["D:/clips".into()]);
        let mut job = queued(&["D:/clips"], &live, &projects);
        live.saved(&[]);
        live.saved(&["  ".into()]);
        assert!(!job.refresh(&live, &projects));
        assert_eq!(job.dirs(), paths(&["D:/clips"]));
    }

    /// A change back to the list the job already has moves nothing.
    #[test]
    fn a_change_back_to_the_same_list_is_not_news() {
        let (live, projects) = (LiveExportDirs::default(), ProjectFolders::default());
        live.saved(&["D:/clips".into()]);
        let mut job = queued(&["D:/clips"], &live, &projects);
        live.saved(&["E:/clips".into()]);
        live.saved(&["D:/clips".into()]);
        assert!(!job.refresh(&live, &projects));
        assert_eq!(job.dirs(), paths(&["D:/clips"]));
    }

    /// Two projects' clips in one batch each go to their own folders: opening
    /// the second, or changing Settings' list with it open, moves none of the
    /// first's; an edit to the first's own list still does (#1430).
    #[test]
    fn a_projects_job_follows_that_projects_folders_only() {
        let (live, projects) = (LiveExportDirs::default(), ProjectFolders::default());
        let (a_clips, b_clips, moved) = (full("a"), full("b"), full("moved"));
        live.saved(&["D:/clips".into()]);
        projects.open("a", &[], std::slice::from_ref(&a_clips));
        let mut a = queued(&[&a_clips], &live, &projects);
        projects.open("b", &[], std::slice::from_ref(&b_clips));
        let mut b = queued(&[&b_clips], &live, &projects);
        live.saved(&["F:/clips".into()]);
        assert!(!a.refresh(&live, &projects));
        assert!(!b.refresh(&live, &projects));
        assert_eq!(a.dirs(), paths(&[&a_clips]));
        assert_eq!(b.dirs(), paths(&[&b_clips]));

        projects.open("a", &[], std::slice::from_ref(&moved));
        assert!(a.refresh(&live, &projects));
        assert!(!b.refresh(&live, &projects));
        assert_eq!(a.dirs(), paths(&[&moved]));
    }

    /// A recovered job of a project keeps the folders the file saved, not
    /// Settings', and follows the project again once it is open.
    #[test]
    fn a_recovered_projects_job_keeps_its_saved_folders() {
        let (live, projects) = (LiveExportDirs::default(), ProjectFolders::default());
        live.saved(&["D:/clips".into()]);
        let own = full("own");
        let mut job = JobExportDirs::recovered(
            Some(std::slice::from_ref(&own)),
            Some("a"),
            &["D:/clips".into()],
            &live,
        );
        live.saved(&["F:/clips".into()]);
        assert!(!job.refresh(&live, &projects));
        assert_eq!(job.dirs(), paths(&[&own]));
        projects.open("a", &[], &[full("new")]);
        assert!(job.refresh(&live, &projects));
        assert_eq!(job.dirs(), paths(&[&full("new")]));
    }

    /// A job that followed Settings, or one from a file from before the
    /// folders were saved, goes to Settings' list as it is now.
    #[test]
    fn a_recovered_job_of_settings_takes_settings_list() {
        let live = LiveExportDirs::default();
        let configured = ["D:/clips".to_string()];
        let saved = ["E:/old".to_string()];
        let dirs_of = |saved: Option<&[String]>, configured: &[String]| {
            JobExportDirs::recovered(saved, None, configured, &live)
                .dirs()
                .to_vec()
        };
        assert_eq!(dirs_of(Some(&saved), &configured), paths(&["D:/clips"]));
        assert_eq!(dirs_of(None, &configured), paths(&["D:/clips"]));
        assert_eq!(dirs_of(Some(&saved), &[]), paths(&["E:/old"]));
    }
}
