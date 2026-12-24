//! The capture and export folders the open project keeps for this PC (#1085),
//! as the page last said them (`project_folders.js`): settings.json holds
//! only Configuration's, and a project can capture to a drive Configuration
//! never names (#1529).
//!
//! Every reader takes these beside Configuration's folders, never instead of
//! its own checks: Delete Take and take cleanup only ever delete what
//! `native::hlcr::take_delete` accepts as a take strictly inside one of the
//! folders, so a wrong folder here can widen where a take is looked for,
//! never what counts as one.
//!
//! The folders of projects opened earlier in this run are kept too, one set
//! per project: a render queued from one project can finish after another was
//! opened, and its take is still that project's to delete and its export
//! folders still where it goes ([`crate::render_export_dirs`]).
//!
//! A project is named by its file, so a render queued from it finds it again
//! after New Session or a restart; one that has no file yet is named by an id
//! until its first save, when its folders and renders take the file's name
//! ([`rename_project`]).

use crate::render_manager::RenderManager;
use crate::settings_manager::SettingsManager;
use lock_recover::{lock_or_recover, read_or_recover, write_or_recover};
use native::hlcr::take_cleanup::folder_key;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};
use tauri::{AppHandle, Manager, State};

/// Names one project: its file, whatever case or slashes it is spelled with,
/// or an id of its own until it has a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ProjectKey(String);

impl ProjectKey {
    pub fn of(project: &str) -> Self {
        Self(folder_key(project))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One project's own folders on this PC. Empty: it has none, so
/// Configuration's are in effect.
#[derive(Debug, Default, Clone, PartialEq)]
struct Folders {
    capture: Vec<PathBuf>,
    export: Vec<PathBuf>,
    /// `Named::changes` when `export` last changed, 0 for a list never set.
    /// No two lists share one, so a render that moves to another project's
    /// name still sees that project's list as news.
    export_changed_at: u64,
}

#[derive(Debug, Default)]
struct Named {
    /// The open project's key, `None` with none open.
    open: Option<ProjectKey>,
    projects: BTreeMap<ProjectKey, Folders>,
    /// How many times any project's export folders have changed.
    changes: u64,
    /// The names projects had before they were renamed or first saved, for a
    /// render queued under one by a scan that was running then.
    renamed: BTreeMap<ProjectKey, ProjectKey>,
    /// The capture folders that takes of a recovered render batch are in,
    /// until this run ends: their projects may not have been opened in it.
    recovered_captures: Vec<PathBuf>,
}

/// The folders named by the projects opened in this run. A clone shares them.
#[derive(Clone, Default)]
pub(crate) struct ProjectFolders(Arc<RwLock<Named>>);

/// What [`ProjectFolders::open`] did, for the activity log.
#[derive(Debug, PartialEq)]
pub(crate) struct Opened {
    /// The folders differ from the ones the project had here before.
    pub changed: bool,
    /// The folders kept, for captures and for clips.
    pub captures: usize,
    pub exports: usize,
    /// Entries left out for not being a full folder path.
    pub refused: usize,
}

/// `folders` as paths, blank entries dropped, and how many others are left
/// out: only a full path with no `..` can be checked against, or searched.
fn usable(folders: &[String]) -> (Vec<PathBuf>, usize) {
    let named: Vec<&Path> = folders
        .iter()
        .map(|f| f.trim())
        .filter(|f| !f.is_empty())
        .map(Path::new)
        .collect();
    let kept: Vec<PathBuf> = named
        .iter()
        .filter(|p| p.is_absolute() && !p.components().any(|c| c == Component::ParentDir))
        .map(|p| p.to_path_buf())
        .collect();
    let refused = named.len() - kept.len();
    (kept, refused)
}

impl ProjectFolders {
    /// The project named `project` is open with these folders of its own;
    /// empty lists for one that has none here.
    pub fn open(&self, project: &str, capture: &[String], export: &[String]) -> Opened {
        let (capture, refused_capture) = usable(capture);
        let (export, refused_export) = usable(export);
        let key = ProjectKey::of(project);
        let mut guard = write_or_recover(&self.0);
        let named = &mut *guard;
        // A file of a name another project gave up is a project of its own.
        named.renamed.remove(&key);
        named.open = Some(key.clone());
        let project = named.projects.entry(key).or_default();
        let changed = project.capture != capture || project.export != export;
        if project.export != export {
            named.changes += 1;
            project.export_changed_at = named.changes;
            project.export = export;
        }
        project.capture = capture;
        Opened {
            changed,
            captures: project.capture.len(),
            exports: project.export.len(),
            refused: refused_capture + refused_export,
        }
    }

    /// No project is open.
    pub fn close(&self) {
        write_or_recover(&self.0).open = None;
    }

    /// The project named `from` is named `to` now. Folders already known for
    /// `to` stand: the page gives them with the new name.
    pub fn rename(&self, from: &ProjectKey, to: &ProjectKey) {
        if from == to {
            return;
        }
        let mut named = write_or_recover(&self.0);
        if named.open.as_ref() == Some(from) {
            named.open = Some(to.clone());
        }
        if let Some(folders) = named.projects.remove(from) {
            named.projects.entry(to.clone()).or_insert(folders);
        }
        named.renamed.insert(from.clone(), to.clone());
    }

    /// The name the project `key` has now, when it was renamed in this run.
    pub fn renamed(&self, key: &ProjectKey) -> Option<ProjectKey> {
        read_or_recover(&self.0).renamed.get(key).cloned()
    }

    /// The takes of a recovered render batch are in `folders`, capture
    /// folders the recovery file kept with them.
    pub fn remember_recovered_captures(&self, folders: &[String]) {
        let (folders, _) = usable(folders);
        let mut named = write_or_recover(&self.0);
        for folder in folders {
            if !named.recovered_captures.contains(&folder) {
                named.recovered_captures.push(folder);
            }
        }
    }

    /// Every capture folder a project of this run, or a recovered render,
    /// names.
    pub fn known_captures(&self) -> Vec<PathBuf> {
        let mut all = self.of_all(|f| &f.capture);
        all.extend(read_or_recover(&self.0).recovered_captures.iter().cloned());
        all
    }

    /// The one of [`Self::known_captures`] that `take_folder` is in.
    pub fn capture_folder_of(&self, take_folder: &str) -> Option<PathBuf> {
        let take = folder_key(take_folder);
        self.known_captures()
            .into_iter()
            .find(|dir| take.starts_with(&format!("{}\\", folder_key(&dir.to_string_lossy()))))
    }

    fn of_open(&self, pick: impl Fn(&Folders) -> &Vec<PathBuf>) -> Vec<PathBuf> {
        let named = read_or_recover(&self.0);
        let open = named.open.as_ref().and_then(|key| named.projects.get(key));
        open.map(|f| pick(f).clone()).unwrap_or_default()
    }

    fn of_all(&self, pick: impl Fn(&Folders) -> &Vec<PathBuf>) -> Vec<PathBuf> {
        let named = read_or_recover(&self.0);
        named
            .projects
            .values()
            .flat_map(|f| pick(f).clone())
            .collect()
    }

    /// The open project when it has export folders of its own: its key, and
    /// the change stamp [`Self::exports_changed_since`] takes.
    pub fn exporting_project(&self) -> Option<(ProjectKey, u64)> {
        let named = read_or_recover(&self.0);
        let key = named.open.as_ref()?;
        let folders = named.projects.get(key)?;
        (!folders.export.is_empty()).then(|| (key.clone(), folders.export_changed_at))
    }

    /// The export folders of the project `key`, with their change stamp, when
    /// they changed after `seen` was read. An emptied list is no news, as in
    /// `LiveExportDirs::saved`: a render keeps the folders it has.
    pub fn exports_changed_since(
        &self,
        key: &ProjectKey,
        seen: u64,
    ) -> Option<(u64, Vec<PathBuf>)> {
        let named = read_or_recover(&self.0);
        let folders = named.projects.get(key)?;
        (folders.export_changed_at != seen && !folders.export.is_empty())
            .then(|| (folders.export_changed_at, folders.export.clone()))
    }
}

/// `configured` (a settings.json list), blank entries dropped, then those of
/// `projects` it doesn't have.
fn joined(configured: &[String], projects: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = configured
        .iter()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    for dir in projects {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn configured_capture_dirs(app: &AppHandle) -> Vec<String> {
    lock_or_recover(&app.state::<SettingsManager>().inner)
        .target_drives
        .clone()
}

fn configured_export_dirs(app: &AppHandle) -> Vec<String> {
    lock_or_recover(&app.state::<SettingsManager>().inner)
        .render_export_dirs
        .clone()
}

/// The Destinations folders in effect now, Configuration's and the open
/// project's: where finished takes may be deleted to make room for a job.
pub(crate) fn capture_dirs(app: &AppHandle) -> Vec<PathBuf> {
    let own = app.state::<ProjectFolders>().of_open(|f| &f.capture);
    joined(&configured_capture_dirs(app), own)
}

/// [`capture_dirs`], those of every project opened in this run and those the
/// takes of a recovered render batch are in: the places
/// a take the Render tab lists, or one whose clip just finished, is deleted
/// from.
pub(crate) fn known_capture_dirs(app: &AppHandle) -> Vec<PathBuf> {
    let all = app.state::<ProjectFolders>().known_captures();
    joined(&configured_capture_dirs(app), all)
}

/// Where the renders of a batch started now go: the open project's own export
/// folders, else Configuration's, as the page resolves them.
pub(crate) fn export_dirs_in_effect(app: &AppHandle) -> Vec<PathBuf> {
    let own = app.state::<ProjectFolders>().of_open(|f| &f.export);
    if own.is_empty() {
        joined(&configured_export_dirs(app), Vec::new())
    } else {
        own
    }
}

/// Every export folder a rendered video may be in: Configuration's, and those
/// of the projects opened in this run.
pub(crate) fn export_dirs_to_search(app: &AppHandle) -> Vec<String> {
    let all = app.state::<ProjectFolders>().of_all(|f| &f.export);
    joined(&configured_export_dirs(app), all)
        .into_iter()
        .map(|dir| dir.to_string_lossy().into_owned())
        .collect()
}

/// The page's one call, whenever the open project or its folders on this PC
/// change: `project` names it ([`ProjectKey`]; `null`: none is open). Not
/// async, so calls take effect in the order they were made.
#[tauri::command]
pub fn set_project_folders(
    folders: State<'_, ProjectFolders>,
    project: Option<String>,
    capture_folders: Vec<String>,
    export_folders: Vec<String>,
) {
    let Some(project) = project else {
        folders.close();
        return;
    };
    let opened = folders.open(&project, &capture_folders, &export_folders);
    if opened.changed || opened.refused > 0 {
        native::log_markdown(&crate::messages::settings::project_folders_taken(
            opened.captures,
            opened.exports,
            opened.refused,
        ));
    }
}

/// The page's call once a project's first save gave it a file, or its file
/// was renamed: its render rows and the recovery file name it `to` instead of
/// `from`, so they still follow its folders when it is opened again. Not for
/// a copy saved elsewhere, whose original keeps the rows queued from it.
/// Safe before or after the [`set_project_folders`] that names it `to`.
#[tauri::command]
pub async fn rename_project(
    render: State<'_, RenderManager>,
    from: String,
    to: String,
) -> Result<(), String> {
    let rows = render.rename_project(&ProjectKey::of(&from), &ProjectKey::of(&to));
    if rows > 0 {
        native::log_markdown(&crate::messages::settings::project_renders_follow(
            rows, &to,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::hlcr::take_delete::plan_take_deletion;

    /// A full path on the machine the test runs on.
    fn full(name: &str) -> String {
        let root = if cfg!(windows) { "E:\\" } else { "/" };
        format!("{root}{name}")
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|n| PathBuf::from(full(n))).collect()
    }

    /// #1529: a take captured into a folder only the project names is
    /// deletable while the project's folders are known, and refused from
    /// Configuration's alone; anything that isn't a take stays refused.
    #[test]
    fn a_take_in_the_projects_own_folder_can_be_deleted_and_nothing_else_there() {
        let configured = Scratch::new("project_folders_configured");
        let own = Scratch::new("project_folders_own");
        let take = own.path().join("session_1").join("block_1");
        std::fs::create_dir_all(take.join("all")).expect("make take");
        std::fs::write(take.join("all").join("00000.bmp"), b"BM").expect("frame");
        std::fs::write(take.join("sound.wav"), b"RIFF").expect("sound");
        let notes = own.path().join("session_1").join("notes");
        std::fs::create_dir_all(&notes).expect("make folder");

        let configuration = vec![configured.path().display().to_string()];
        let folders = ProjectFolders::default();
        let known = |f: &ProjectFolders| joined(&configuration, f.of_all(|p| &p.capture));
        assert!(plan_take_deletion(&take, &known(&folders)).is_err());

        folders.open("a", &[own.path().display().to_string()], &[]);
        let plan = plan_take_deletion(&take, &known(&folders)).expect("a take of the project's");
        assert_eq!(plan.take_folder, take);
        assert!(plan_take_deletion(&notes, &known(&folders)).is_err());
        assert!(plan_take_deletion(own.path(), &known(&folders)).is_err());
    }

    /// Room is made only where the open project or Configuration captures;
    /// a take of a project opened earlier can still be deleted by its row.
    #[test]
    fn an_earlier_projects_folders_are_known_but_not_in_effect() {
        let folders = ProjectFolders::default();
        folders.open("a", &[full("a")], &[full("a-clips")]);
        folders.open("b", &[full("b")], &[]);
        assert_eq!(folders.of_open(|f| &f.capture), paths(&["b"]));
        assert_eq!(folders.of_all(|f| &f.capture), paths(&["a", "b"]));
        assert_eq!(folders.exporting_project(), None, "b has none of its own");
        folders.close();
        assert!(folders.of_open(|f| &f.capture).is_empty());
        assert_eq!(folders.of_all(|f| &f.capture), paths(&["a", "b"]));
    }

    /// A folder taken out of the project's list is no longer its folder.
    #[test]
    fn an_edited_list_replaces_the_projects_earlier_one() {
        let folders = ProjectFolders::default();
        assert!(folders.open("a", &[full("one"), full("two")], &[]).changed);
        assert!(!folders.open("a", &[full("one"), full("two")], &[]).changed);
        assert!(folders.open("a", &[full("two")], &[]).changed);
        assert_eq!(folders.of_all(|f| &f.capture), paths(&["two"]));
    }

    /// Only a full path is taken: a relative one would mean another folder
    /// each time, and one with `..` names a folder nobody picked.
    #[test]
    fn only_full_folder_paths_are_taken() {
        let folders = ProjectFolders::default();
        let climbing = format!("{}/../elsewhere", full("captures"));
        let opened = folders.open(
            "a",
            &["captures".into(), "  ".into(), climbing, full("ok")],
            &["..".into()],
        );
        assert_eq!(opened.refused, 3);
        assert_eq!((opened.captures, opened.exports), (1, 0), "the kept ones");
        assert_eq!(folders.of_open(|f| &f.capture), paths(&["ok"]));
        assert!(folders.of_open(|f| &f.export).is_empty());
    }

    /// A first save, or a switch to `.dodstudio`: the folders go with the new
    /// name, whichever of the page's two calls lands first, and nothing keeps
    /// the old one's.
    #[test]
    fn a_renamed_project_keeps_its_folders_under_its_new_name_only() {
        let (id, file) = (ProjectKey::of("an-id"), ProjectKey::of("D:/p/a.dodstudio"));
        let known = |f: &ProjectFolders| f.of_all(|p| &p.capture);
        for told_first in [true, false] {
            let folders = ProjectFolders::default();
            folders.open("an-id", &[full("one")], &[full("clips")]);
            if told_first {
                folders.open("D:/p/a.dodstudio", &[full("one")], &[full("clips")]);
            }
            folders.rename(&id, &file);
            assert_eq!(folders.renamed(&id), Some(file.clone()));
            assert_eq!(
                folders.exporting_project().map(|(key, _)| key),
                Some(file.clone())
            );
            folders.open("d:\\P\\A.dodstudio", &[full("two")], &[full("clips")]);
            assert_eq!(known(&folders), paths(&["two"]));
        }
    }

    /// The old name is free again: a project saved there later is its own.
    #[test]
    fn a_project_opened_under_a_given_up_name_is_not_the_renamed_one() {
        let folders = ProjectFolders::default();
        let (old, new) = (ProjectKey::of("a.json"), ProjectKey::of("a.dodstudio"));
        folders.rename(&old, &new);
        folders.open("a.json", &[], &[]);
        assert_eq!(folders.renamed(&old), None);
    }

    /// A recovered take's folder is known for deleting that take, but it is
    /// no folder in effect.
    #[test]
    fn a_recovered_takes_capture_folder_is_known_but_not_in_effect() {
        let folders = ProjectFolders::default();
        folders.remember_recovered_captures(&[full("own"), "relative".into(), full("own")]);
        assert_eq!(folders.known_captures(), paths(&["own"]));
        assert!(folders.of_open(|f| &f.capture).is_empty());
        let take = full("own/session_1/block_1");
        assert_eq!(
            folders.capture_folder_of(&take.to_uppercase()),
            Some(PathBuf::from(full("own")))
        );
        assert_eq!(folders.capture_folder_of(&full("own-too/s/b")), None);
    }

    #[test]
    fn configurations_folders_come_first_and_none_is_listed_twice() {
        let configured = vec![full("d"), "  ".into()];
        assert_eq!(joined(&configured, paths(&["d", "e"])), paths(&["d", "e"]));
    }
}
