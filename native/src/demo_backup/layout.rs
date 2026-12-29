//! Where a demo goes in a backup folder (#1331): under the name of the folder
//! it was found in, then its own folders. `D:\Demos\league\a.dem`, found in
//! `D:\Demos`, goes to `<backup>\Demos\league\a.dem`.
//!
//! Folders of one name (the `dod` of two game installs) take as many of the
//! folders above them as it needs to tell them apart, so neither lands in the
//! other's: `Half-Life\dod` and `Half-Life PRE\dod`.

use std::path::{Component, Path, PathBuf, Prefix};

use hl_demo_auditor::comparable_path;

use crate::sys::file_identity::FileIdentity;

/// A folder the user picked, as given and as its canonical path. Files are
/// walked under `given` and compared under `canonical`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Root {
    pub(super) given: PathBuf,
    pub(super) canonical: PathBuf,
    /// Which folder it is by any path: a mapped drive and its network name
    /// have canonical paths of their own.
    pub(super) identity: Option<FileIdentity>,
}

impl Root {
    pub(super) fn new(given: &Path) -> Self {
        Self {
            given: given.to_path_buf(),
            canonical: std::fs::canonicalize(given).unwrap_or_else(|_| given.to_path_buf()),
            identity: FileIdentity::of(given),
        }
    }

    /// `other`'s path below this folder, empty when they are one folder, and
    /// `None` when it is elsewhere. Some network servers give one folder
    /// another identity in each share; seen through two of those it counts as
    /// two folders.
    pub(super) fn place_of(&self, other: &Root) -> Option<PathBuf> {
        let own = comparable_path(&self.canonical);
        let is_this = |folder: &Path| {
            comparable_path(folder) == own
                || self
                    .identity
                    .is_some_and(|id| id.is_at(&self.canonical, folder))
        };
        let here = other.canonical.ancestors().find(|folder| is_this(folder))?;
        other
            .canonical
            .strip_prefix(here)
            .ok()
            .map(Path::to_path_buf)
    }
}

/// `folders` that are there, without repeats or a folder inside another of
/// them, whose walk finds its demos already.
pub(super) fn outermost_roots(folders: &[String]) -> Vec<Root> {
    outermost(folders, |folder| folder.is_dir())
}

/// [`outermost_roots`] with the folders that aren't there now too.
pub(super) fn outermost_listed(folders: &[String]) -> Vec<Root> {
    outermost(folders, |_| true)
}

fn outermost(folders: &[String], wanted: impl Fn(&Path) -> bool) -> Vec<Root> {
    let mut roots: Vec<Root> = Vec::new();
    for folder in folders.iter().map(|f| Path::new(f.trim())) {
        if folder.as_os_str().is_empty() || !wanted(folder) {
            continue;
        }
        let root = Root::new(folder);
        if roots.iter().any(|other| other.place_of(&root).is_some()) {
            continue;
        }
        roots.retain(|other| root.place_of(other).is_none());
        roots.push(root);
    }
    roots
}

/// The folders' places inside a backup folder.
#[derive(Debug)]
pub(super) struct Layout {
    /// Each folder and its name in the backup, one or more folders deep.
    named: Vec<(PathBuf, PathBuf)>,
}

impl Layout {
    /// `roots` are all the listed folders, there or not, so that a folder
    /// keeps its name while another one's drive is away.
    pub(super) fn new(roots: &[Root]) -> Self {
        let parts: Vec<Vec<String>> = roots.iter().map(|r| names_in(&r.given)).collect();
        let named = roots
            .iter()
            .zip(shortest_different_ends(&parts))
            .map(|(root, name)| (root.given.clone(), name))
            .collect();
        Self { named }
    }

    /// `demo`'s path inside a backup folder. `None` when it is in none of the
    /// folders, or its path climbs out of one with a `..`.
    pub(super) fn place_of(&self, demo: &Path) -> Option<PathBuf> {
        self.named.iter().find_map(|(folder, name)| {
            let rest = demo.strip_prefix(folder).ok()?;
            let plain = rest.components().all(|c| matches!(c, Component::Normal(_)));
            (plain && rest.file_name().is_some()).then(|| name.join(rest))
        })
    }

    /// The listed folder `demo` is in.
    pub(super) fn folder_of(&self, demo: &Path) -> Option<&Path> {
        let mut folders = self.named.iter().map(|(folder, _)| folder.as_path());
        folders.find(|folder| demo.starts_with(folder))
    }
}

/// The folder names in `path`, a drive as its letter and a share as its two
/// names: `D:\Demos` is `D`, `Demos`.
fn names_in(path: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => names.push(name.to_string_lossy().into_owned()),
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                    names.push(char::from(letter).to_ascii_uppercase().to_string());
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    names.push(server.to_string_lossy().into_owned());
                    names.push(share.to_string_lossy().into_owned());
                }
                Prefix::Verbatim(name) | Prefix::DeviceNS(name) => {
                    names.push(name.to_string_lossy().into_owned());
                }
            },
            Component::RootDir | Component::CurDir | Component::ParentDir => {}
        }
    }
    names
}

/// For each list, as few of its last names as make it different from every
/// other's, in any case. All of them for one that can't be told apart.
fn shortest_different_ends(lists: &[Vec<String>]) -> Vec<PathBuf> {
    let end = |list: &[String], count: usize| -> Vec<String> {
        let from = list.len().saturating_sub(count);
        list[from..]
            .iter()
            .map(|name| name.to_lowercase())
            .collect()
    };
    lists
        .iter()
        .enumerate()
        .map(|(i, list)| {
            let mut count = 1;
            while count < list.len()
                && lists
                    .iter()
                    .enumerate()
                    .any(|(j, other)| i != j && end(other, count) == end(list, count))
            {
                count += 1;
            }
            list[list.len().saturating_sub(count)..].iter().collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists(paths: &[&[&str]]) -> Vec<Vec<String>> {
        paths
            .iter()
            .map(|names| names.iter().map(|n| n.to_string()).collect())
            .collect()
    }

    fn joined(names: &[&str]) -> PathBuf {
        names.iter().collect()
    }

    #[test]
    fn a_folder_keeps_its_own_name() {
        let ends = shortest_different_ends(&lists(&[&["D", "Demos"], &["C", "dod"]]));
        assert_eq!(ends, [joined(&["Demos"]), joined(&["dod"])]);
    }

    #[test]
    fn folders_of_one_name_take_the_folders_above_them() {
        let ends = shortest_different_ends(&lists(&[
            &["C", "Half-Life", "dod"],
            &["C", "Half-Life PRE", "DOD"],
            &["D", "Demos"],
        ]));
        assert_eq!(
            ends,
            [
                joined(&["Half-Life", "dod"]),
                joined(&["Half-Life PRE", "DOD"]),
                joined(&["Demos"])
            ]
        );
    }

    #[test]
    fn one_that_runs_out_of_folders_is_still_told_apart() {
        let ends = shortest_different_ends(&lists(&[&["D", "dod"], &["C", "D", "dod"]]));
        assert_eq!(ends, [joined(&["D", "dod"]), joined(&["C", "D", "dod"])]);
    }

    #[test]
    fn a_demo_goes_under_its_folders_name_with_its_own_folders() {
        let root = |path: &str| Root {
            given: PathBuf::from(path),
            canonical: PathBuf::from(path),
            identity: None,
        };
        let layout = Layout::new(&[root("/games/demos"), root("/old/pov")]);
        let place = |demo: &str| layout.place_of(Path::new(demo));
        assert_eq!(
            place("/games/demos/league/a.dem"),
            Some(joined(&["demos", "league", "a.dem"]))
        );
        assert_eq!(place("/old/pov/a.dem"), Some(joined(&["pov", "a.dem"])));
        assert_eq!(place("/elsewhere/a.dem"), None);
        assert_eq!(place("/games/demos/../../a.dem"), None);
        assert_eq!(place("/games/demos"), None);
    }

    /// The drive of a share can keep its folders' identities to itself.
    #[cfg(windows)]
    #[test]
    fn a_share_is_the_same_in_any_spelling() {
        let root = |path: &str| Root {
            given: PathBuf::from(path),
            canonical: PathBuf::from(path),
            identity: None,
        };
        let share = root(r"\\?\UNC\NAS\media");
        assert_eq!(
            share.place_of(&root(r"\\nas\media\demos")),
            Some(PathBuf::from("demos"))
        );
        assert_eq!(share.place_of(&root(r"\\nas\other\demos")), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_and_a_share_are_folders_by_name() {
        assert_eq!(names_in(Path::new(r"d:\Demos")), ["D", "Demos"]);
        assert_eq!(names_in(Path::new(r"E:\")), ["E"]);
        assert_eq!(
            names_in(Path::new(r"\\nas\media\demos")),
            ["nas", "media", "demos"]
        );
    }
}
