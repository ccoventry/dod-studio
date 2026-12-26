//! VEGAS's script menu folder against the scripts Studio ships: which are
//! there, which differ from this version's (VEGAS keeps running an old copy
//! after Studio updates, #1928), which sit there under an earlier name, and
//! putting in only the ones the user ticked (#2067). Nothing here touches a
//! file the catalogue doesn't name.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::catalogue::{Catalogue, icon_name};
use super::{VegasError, menu_folder};

/// How a script's copy in the menu folder compares with the one Studio ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Installed {
    /// No file of the script's name.
    Missing,
    /// The same bytes as the shipped script.
    Current,
    /// Different bytes: an older Studio's copy, or one edited by hand. A copy
    /// that is there but can't be read counts too, since it can't be shown
    /// to be current; installing it reports the real error.
    Different,
    /// There, but online-only on a cloud drive (a OneDrive-redirected
    /// Documents folder): left unread, since reading it would download it at
    /// every start-up, and offline the read fails and would show a false
    /// Out of date (`sys::cloud_file`, #992). Gets no mark and no tick.
    InCloud,
}

/// One script of the catalogue, as the menu folder has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScriptState {
    /// The catalogue's id.
    pub id: &'static str,
    /// Its file name now.
    pub file_name: String,
    /// Its copy under that name.
    pub installed: Installed,
    /// Files in the menu folder under one of its earlier names, which VEGAS
    /// lists as scripts of their own.
    pub old_copies: Vec<String>,
}

/// What [`install_scripts`] put in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    /// The menu folder.
    pub folder: PathBuf,
    /// The script files copied, in catalogue order.
    pub scripts: Vec<String>,
    /// How many icons went with them.
    pub icons: usize,
}

/// Each script of `catalogue` as `documents`' menu folder has it, compared
/// with the copies in `source_dir`. `is_online_only` says whether reading a
/// file would download it first (`sys::cloud_file::CloudCheck`); such a
/// copy is not read. Reads files only. Fails only when a shipped script
/// can't be read.
pub fn read_menu(
    catalogue: &Catalogue,
    source_dir: &Path,
    documents: &Path,
    is_online_only: &mut dyn FnMut(&Path) -> bool,
) -> Result<Vec<ScriptState>, VegasError> {
    let folder = menu_folder(documents);
    catalogue
        .scripts
        .iter()
        .map(|script| {
            let file_name = catalogue.file_name(script);
            let installed = compare(
                &source_dir.join(&file_name),
                &folder.join(&file_name),
                is_online_only,
            )?;
            let old_copies = catalogue
                .old_file_names(script)
                .into_iter()
                .filter(|name| is_plain_file(&folder.join(name)))
                .collect();
            Ok(ScriptState {
                id: script.id,
                file_name,
                installed,
                old_copies,
            })
        })
        .collect()
}

/// Whether `path` is a file, or a link, and not a folder: the only kind of
/// thing listed or removed as an old copy. Reads no file's data.
fn is_plain_file(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|meta| meta.is_file() || meta.file_type().is_symlink())
}

/// How the copy at `installed` compares with the shipped `shipped`. An
/// online-only copy is never read.
fn compare(
    shipped: &Path,
    installed: &Path,
    is_online_only: &mut dyn FnMut(&Path) -> bool,
) -> Result<Installed, VegasError> {
    let ours = std::fs::read(shipped).map_err(|source| VegasError::Read {
        path: shipped.to_path_buf(),
        source,
    })?;
    // A missing copy first: a streaming drive counts every path on it as
    // online-only, even one with no file.
    if std::fs::symlink_metadata(installed).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(Installed::Missing);
    }
    if is_online_only(installed) {
        return Ok(Installed::InCloud);
    }
    match std::fs::read(installed) {
        Ok(theirs) if theirs == ours => Ok(Installed::Current),
        Ok(_) => Ok(Installed::Different),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Installed::Missing),
        Err(_) => Ok(Installed::Different),
    }
}

/// Copies the scripts `ids` names (and each one's `.cs.png` icon, when
/// `source_dir` has one) from `source_dir` into `documents`' menu folder,
/// making the folder, and replaces the copies of those names already there.
/// Nothing else in the folder is touched, old copies under earlier names
/// included. An unknown id fails before anything is copied.
pub fn install_scripts(
    catalogue: &Catalogue,
    source_dir: &Path,
    documents: &Path,
    ids: &[String],
) -> Result<InstallReport, VegasError> {
    // In catalogue order, each once, whatever order the ticks came in.
    for id in ids {
        catalogue
            .find(id)
            .ok_or_else(|| VegasError::UnknownScript(id.clone()))?;
    }
    let picked: Vec<_> = catalogue
        .scripts
        .iter()
        .filter(|script| ids.iter().any(|id| id == script.id))
        .collect();
    let folder = menu_folder(documents);
    std::fs::create_dir_all(&folder).map_err(|source| VegasError::CreateMenuFolder {
        folder: folder.clone(),
        source,
    })?;
    let mut report = InstallReport {
        folder: folder.clone(),
        scripts: Vec::new(),
        icons: 0,
    };
    for script in picked {
        let file_name = catalogue.file_name(script);
        copy_into(&source_dir.join(&file_name), &folder.join(&file_name))?;
        let icon = icon_name(&file_name);
        if source_dir.join(&icon).is_file() {
            copy_into(&source_dir.join(&icon), &folder.join(&icon))?;
            report.icons += 1;
        }
        report.scripts.push(file_name);
    }
    Ok(report)
}

/// Copies `from` over `to`.
fn copy_into(from: &Path, to: &Path) -> Result<(), VegasError> {
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|source| VegasError::Copy {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            source,
        })
}

/// The files that make up the old copy `file_name` in `documents`' menu
/// folder: the script and its icon, those of them that are there. Refuses
/// any name that isn't an earlier file name of a catalogue script, so only
/// Studio's own old copies can ever be removed.
pub fn old_copy_files(
    catalogue: &Catalogue,
    documents: &Path,
    file_name: &str,
) -> Result<Vec<PathBuf>, VegasError> {
    if catalogue.owner_of_old_name(file_name).is_none() {
        return Err(VegasError::NotAnOldCopy(file_name.to_string()));
    }
    let folder = menu_folder(documents);
    Ok([file_name.to_string(), icon_name(file_name)]
        .into_iter()
        .map(|name| folder.join(name))
        .filter(|path| is_plain_file(path))
        .collect())
}

/// Sends the old copy `file_name` (and its icon) from `documents`' menu
/// folder to the Recycle Bin, so the user can get it back. Returns how many
/// files went; an old copy already gone is no error.
pub fn recycle_old_copy(
    catalogue: &Catalogue,
    documents: &Path,
    file_name: &str,
) -> Result<usize, VegasError> {
    let files = old_copy_files(catalogue, documents, file_name)?;
    recycle_icon_first(&files, |paths| {
        crate::sys::recycle_bin::recycle(paths, |_| {})
    })
}

/// Sends `files` (an old copy's script, then its icon, as [`old_copy_files`]
/// lists them) to the Recycle Bin through `recycle`, one at a time, the icon
/// first. When the icon can't go the script is left too, so the error,
/// which names the file that stayed, is true of the old copy: it is still in
/// VEGAS's menu. Returns how many files went.
fn recycle_icon_first(
    files: &[PathBuf],
    mut recycle: impl FnMut(Vec<PathBuf>) -> Vec<Option<String>>,
) -> Result<usize, VegasError> {
    for path in files.iter().rev() {
        if let Some(Some(reason)) = recycle(vec![path.clone()]).into_iter().next() {
            return Err(VegasError::Recycle {
                path: path.clone(),
                reason,
            });
        }
    }
    Ok(files.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use crate::vegas::catalogue::VegasScript;

    /// Two scripts named the way the owner's may be (#2067), one with an
    /// earlier name and one after a change of prefix.
    const BRACKETED: Catalogue = Catalogue {
        prefix: "[DoD Studio] ",
        past_prefixes: &["DoD Studio "],
        scripts: &[
            VegasScript {
                id: "fill_nameplates",
                stem: "Fill Nameplates",
                old_names: &["Fill Nameplates.cs"],
            },
            VegasScript {
                id: "fix_phone_clips",
                stem: "Fix Phone Clips",
                old_names: &[],
            },
        ],
    };
    const FILL: &str = "[DoD Studio] Fill Nameplates.cs";
    const PHONE: &str = "[DoD Studio] Fix Phone Clips.cs";

    /// A source folder with every script of `BRACKETED`, each holding
    /// `text` and its name, and an icon for the first.
    fn shipped(scratch: &Scratch, text: &str) -> PathBuf {
        let folder = scratch.path().join("src");
        std::fs::create_dir_all(&folder).unwrap();
        for name in [FILL, PHONE] {
            std::fs::write(folder.join(name), format!("{text} {name}")).unwrap();
        }
        std::fs::write(folder.join(icon_name(FILL)), "icon").unwrap();
        folder
    }

    fn menu(scratch: &Scratch) -> PathBuf {
        let folder = menu_folder(&scratch.path().join("Documents"));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| (*id).to_string()).collect()
    }

    /// Every file is on this PC.
    fn on_this_pc(_: &Path) -> bool {
        false
    }

    #[test]
    fn install_copies_only_the_ticked_scripts_with_their_icons() {
        let scratch = Scratch::new("vegas_menu_subset");
        let source = shipped(&scratch, "v1");
        let docs = scratch.path().join("Documents");
        let report =
            install_scripts(&BRACKETED, &source, &docs, &ids(&["fill_nameplates"])).unwrap();
        let folder = menu_folder(&docs);
        assert_eq!(report.folder, folder);
        assert_eq!(report.scripts, [FILL]);
        assert_eq!(report.icons, 1);
        assert_eq!(
            std::fs::read_to_string(folder.join(FILL)).unwrap(),
            format!("v1 {FILL}")
        );
        assert_eq!(
            std::fs::read_to_string(folder.join(icon_name(FILL))).unwrap(),
            "icon"
        );
        assert!(!folder.join(PHONE).exists());
    }

    #[test]
    fn install_makes_the_menu_folder_and_takes_ids_in_any_order() {
        let scratch = Scratch::new("vegas_menu_new");
        let source = shipped(&scratch, "v1");
        let docs = scratch.path().join("Documents");
        let report = install_scripts(
            &BRACKETED,
            &source,
            &docs,
            &ids(&["fix_phone_clips", "fill_nameplates"]),
        )
        .unwrap();
        assert_eq!(report.scripts, [FILL, PHONE]);
        assert!(menu_folder(&docs).join(PHONE).is_file());
    }

    #[test]
    fn install_replaces_its_own_copies_and_leaves_every_other_file_alone() {
        let scratch = Scratch::new("vegas_menu_overwrite");
        let folder = menu(&scratch);
        std::fs::write(folder.join(FILL), "old").unwrap();
        std::fs::write(folder.join("Fill Nameplates.cs"), "an old copy").unwrap();
        std::fs::write(folder.join("Other.cs"), "theirs").unwrap();
        std::fs::write(folder.join(PHONE), "not ticked").unwrap();
        let source = shipped(&scratch, "new");
        install_scripts(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &ids(&["fill_nameplates"]),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join(FILL)).unwrap(),
            format!("new {FILL}")
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("Other.cs")).unwrap(),
            "theirs"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("Fill Nameplates.cs")).unwrap(),
            "an old copy"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join(PHONE)).unwrap(),
            "not ticked"
        );
    }

    #[test]
    fn an_unknown_id_copies_nothing() {
        let scratch = Scratch::new("vegas_menu_unknown");
        let source = shipped(&scratch, "v1");
        let docs = scratch.path().join("Documents");
        let err = install_scripts(
            &BRACKETED,
            &source,
            &docs,
            &ids(&["fill_nameplates", "nope"]),
        )
        .unwrap_err();
        assert!(
            matches!(err, VegasError::UnknownScript(ref id) if id == "nope"),
            "{err}"
        );
        assert!(!menu_folder(&docs).join(FILL).exists());
    }

    #[test]
    fn nothing_ticked_copies_nothing() {
        let scratch = Scratch::new("vegas_menu_none");
        let source = shipped(&scratch, "v1");
        let report =
            install_scripts(&BRACKETED, &source, &scratch.path().join("Documents"), &[]).unwrap();
        assert!(report.scripts.is_empty());
        assert_eq!(report.icons, 0);
    }

    #[test]
    fn a_missing_source_error_names_both_paths() {
        let scratch = Scratch::new("vegas_menu_missing");
        let docs = scratch.path().join("Documents");
        let source = scratch.path().join("nope");
        let err =
            install_scripts(&BRACKETED, &source, &docs, &ids(&["fill_nameplates"])).unwrap_err();
        let text = err.to_string();
        assert!(
            text.contains(&source.join(FILL).display().to_string()),
            "{text}"
        );
        assert!(text.contains("Vegas Script Menu"), "{text}");
    }

    #[test]
    fn an_uncreatable_menu_folder_error_names_the_folder() {
        let scratch = Scratch::new("vegas_menu_blocked");
        let source = shipped(&scratch, "x");
        // A file where the Documents folder should be.
        let docs = scratch.path().join("Documents");
        std::fs::write(&docs, "file").unwrap();
        let err =
            install_scripts(&BRACKETED, &source, &docs, &ids(&["fill_nameplates"])).unwrap_err();
        assert!(
            err.to_string()
                .contains(&menu_folder(&docs).display().to_string()),
            "{err}"
        );
    }

    #[test]
    fn the_menu_reads_missing_current_and_different_copies() {
        let scratch = Scratch::new("vegas_menu_state");
        let source = shipped(&scratch, "v2");
        let folder = menu(&scratch);
        std::fs::copy(source.join(FILL), folder.join(FILL)).unwrap();
        let states = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut on_this_pc,
        )
        .unwrap();
        assert_eq!(states[0].installed, Installed::Current);
        assert_eq!(states[1].installed, Installed::Missing);
        std::fs::write(folder.join(FILL), format!("v1 {FILL}")).unwrap();
        let states = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut on_this_pc,
        )
        .unwrap();
        assert_eq!(states[0].installed, Installed::Different);
        assert_eq!(states[0].file_name, FILL);
        assert_eq!(states[0].id, "fill_nameplates");
    }

    #[test]
    fn an_unreadable_copy_counts_as_different() {
        let scratch = Scratch::new("vegas_menu_unreadable");
        let source = shipped(&scratch, "v1");
        // A folder of the script's name can't be read as a file.
        std::fs::create_dir_all(menu(&scratch).join(FILL)).unwrap();
        let states = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut on_this_pc,
        )
        .unwrap();
        assert_eq!(states[0].installed, Installed::Different);
    }

    #[test]
    fn an_online_only_copy_is_not_read_and_reads_as_in_the_cloud() {
        let scratch = Scratch::new("vegas_menu_cloud");
        let source = shipped(&scratch, "v1");
        let folder = menu(&scratch);
        // A folder of the script's name fails any read: had it been read,
        // the copy would be Different.
        std::fs::create_dir_all(folder.join(FILL)).unwrap();
        std::fs::copy(source.join(PHONE), folder.join(PHONE)).unwrap();
        let mut asked = Vec::new();
        let states = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut |path: &Path| {
                asked.push(path.to_path_buf());
                path.ends_with(FILL)
            },
        )
        .unwrap();
        assert_eq!(states[0].installed, Installed::InCloud);
        assert_eq!(states[1].installed, Installed::Current);
        assert_eq!(asked, [folder.join(FILL), folder.join(PHONE)]);
    }

    #[test]
    fn a_missing_copy_is_missing_even_where_every_path_counts_as_in_the_cloud() {
        let scratch = Scratch::new("vegas_menu_cloud_missing");
        let source = shipped(&scratch, "v1");
        let states = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut |_: &Path| true,
        )
        .unwrap();
        assert!(states.iter().all(|s| s.installed == Installed::Missing));
    }

    #[test]
    fn no_menu_folder_reads_as_nothing_installed() {
        let scratch = Scratch::new("vegas_menu_no_folder");
        let source = shipped(&scratch, "v1");
        let states = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut on_this_pc,
        )
        .unwrap();
        assert!(
            states
                .iter()
                .all(|s| s.installed == Installed::Missing && s.old_copies.is_empty())
        );
    }

    #[test]
    fn old_copies_are_found_under_earlier_names_and_prefixes() {
        let scratch = Scratch::new("vegas_menu_old");
        let source = shipped(&scratch, "v1");
        let folder = menu(&scratch);
        std::fs::write(folder.join("Fill Nameplates.cs"), "old name").unwrap();
        std::fs::write(folder.join("DoD Studio Fix Phone Clips.cs"), "old prefix").unwrap();
        std::fs::write(folder.join("Fill Nameplates Mine.cs"), "theirs").unwrap();
        let states = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut on_this_pc,
        )
        .unwrap();
        assert_eq!(states[0].old_copies, ["Fill Nameplates.cs"]);
        assert_eq!(states[1].old_copies, ["DoD Studio Fix Phone Clips.cs"]);
    }

    #[test]
    fn a_shipped_script_that_cannot_be_read_fails_naming_it() {
        let scratch = Scratch::new("vegas_menu_no_source");
        let source = scratch.path().join("gone");
        let err = read_menu(
            &BRACKETED,
            &source,
            &scratch.path().join("Documents"),
            &mut on_this_pc,
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains(&source.join(FILL).display().to_string()),
            "{err}"
        );
    }

    #[test]
    fn an_old_copy_is_its_script_and_icon_when_they_are_there() {
        let scratch = Scratch::new("vegas_menu_old_files");
        let folder = menu(&scratch);
        std::fs::write(folder.join("Fill Nameplates.cs"), "old").unwrap();
        std::fs::write(folder.join("Fill Nameplates.cs.png"), "icon").unwrap();
        let docs = scratch.path().join("Documents");
        let files = old_copy_files(&BRACKETED, &docs, "Fill Nameplates.cs").unwrap();
        assert_eq!(
            files,
            [
                folder.join("Fill Nameplates.cs"),
                folder.join("Fill Nameplates.cs.png")
            ]
        );
        std::fs::remove_file(folder.join("Fill Nameplates.cs.png")).unwrap();
        let files = old_copy_files(&BRACKETED, &docs, "Fill Nameplates.cs").unwrap();
        assert_eq!(files, [folder.join("Fill Nameplates.cs")]);
    }

    #[test]
    fn a_folder_under_an_old_name_is_neither_listed_nor_removed() {
        let scratch = Scratch::new("vegas_menu_old_folder");
        let source = shipped(&scratch, "v1");
        let folder = menu(&scratch);
        std::fs::create_dir_all(folder.join("Fill Nameplates.cs")).unwrap();
        std::fs::create_dir_all(folder.join("Fill Nameplates.cs.png")).unwrap();
        let docs = scratch.path().join("Documents");
        let states = read_menu(&BRACKETED, &source, &docs, &mut on_this_pc).unwrap();
        assert!(states[0].old_copies.is_empty());
        let files = old_copy_files(&BRACKETED, &docs, "Fill Nameplates.cs").unwrap();
        assert!(files.is_empty(), "{files:?}");
    }

    #[test]
    fn the_icon_goes_first_and_a_failure_names_the_file_that_stayed() {
        let script = PathBuf::from("menu/Fill Nameplates.cs");
        let icon = PathBuf::from("menu/Fill Nameplates.cs.png");
        let files = [script.clone(), icon.clone()];

        // The icon can't go: the script is never handed over, and the
        // error names the icon.
        let mut handed = Vec::new();
        let err = recycle_icon_first(&files, |paths| {
            handed.extend(paths);
            vec![Some("in use".to_string())]
        })
        .unwrap_err();
        assert_eq!(handed, std::slice::from_ref(&icon));
        assert!(
            matches!(&err, VegasError::Recycle { path, .. } if *path == icon),
            "{err}"
        );
        assert!(err.to_string().contains("Fill Nameplates.cs.png"), "{err}");

        // The icon went and the script didn't: the error names the script.
        let err = recycle_icon_first(&files, |paths| {
            let failed = paths[0] == script;
            vec![failed.then(|| "in use".to_string())]
        })
        .unwrap_err();
        assert!(
            matches!(&err, VegasError::Recycle { path, .. } if *path == script),
            "{err}"
        );

        let mut handed = Vec::new();
        let went = recycle_icon_first(&files, |paths| {
            handed.extend(paths);
            vec![None]
        })
        .unwrap();
        assert_eq!(went, 2);
        assert_eq!(handed, [icon, script]);
    }

    #[test]
    fn only_an_earlier_name_of_a_catalogue_script_can_be_removed() {
        let scratch = Scratch::new("vegas_menu_refuse");
        let docs = scratch.path().join("Documents");
        for name in [
            FILL,
            "Other.cs",
            "..\\Fill Nameplates.cs",
            "sub/Fill Nameplates.cs",
            "",
        ] {
            let err = old_copy_files(&BRACKETED, &docs, name).unwrap_err();
            assert!(matches!(err, VegasError::NotAnOldCopy(_)), "{name}: {err}");
        }
    }

    #[test]
    fn an_old_copy_already_gone_recycles_nothing_and_is_no_error() {
        let scratch = Scratch::new("vegas_menu_gone");
        menu(&scratch);
        let docs = scratch.path().join("Documents");
        assert_eq!(
            recycle_old_copy(&BRACKETED, &docs, "Fill Nameplates.cs").unwrap(),
            0
        );
    }

    #[test]
    fn states_serialize_for_the_frontend() {
        let state = ScriptState {
            id: "fill_nameplates",
            file_name: FILL.to_string(),
            installed: Installed::Different,
            old_copies: vec!["Fill Nameplates.cs".to_string()],
        };
        assert_eq!(
            serde_json::to_value(Installed::InCloud).unwrap(),
            serde_json::json!("in_cloud")
        );
        assert_eq!(
            serde_json::to_value(&state).unwrap(),
            serde_json::json!({
                "id": "fill_nameplates",
                "file_name": FILL,
                "installed": "different",
                "old_copies": ["Fill Nameplates.cs"],
            })
        );
    }
}
