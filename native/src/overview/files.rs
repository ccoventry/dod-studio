//! Where overviews come from and go: the Half-Life installs on this PC,
//! their maps, the overview each already has, the page's saved edits, and
//! writing a finished overview without losing anyone's own.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::transform::Transform;
use crate::shared::paths::{addon_dir, downloads_dir, mod_dir};

/// What the first line of every `.txt` this app writes contains, so its own
/// files are told apart from a user's.
pub const OURS: &str = "made by DoD Studio";
/// Where a file of someone else's is copied before one of ours replaces or
/// removes it, inside the folder it was in.
pub const BACKUP_DIR: &str = "dodstudio_backup";
/// What this app last wrote in an install's overview folders, so a file still
/// exactly as it wrote it is told from one put there since (#783):
/// `dod_addon/overviews/dodstudio_written.json`.
const RECORD_FILE: &str = "dodstudio_written.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Install {
    /// The install's folder name ("Half-Life", "Half-Life - PRE-Anniversary
    /// for Movies").
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapEntry {
    pub name: String,
    pub bsp: String,
    /// `dod/overviews/<map>.txt` exists.
    pub has_overview: bool,
    /// An overview this app wrote, in `dod` or `dod_addon`.
    pub has_ours: bool,
    /// The page has saved edits for it.
    pub has_edits: bool,
}

/// Where to write the overview the game reads: `dod/overviews`, which every
/// launch reads, or `dod_addon/overviews`, read first but only when the
/// game runs with `-addons` (DoD Studio's launches add it). The
/// high-quality copy always goes to `dod_addon` ([`save_hd`]).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Addon,
    Game,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Tga,
    Bmp,
}

/// Every Half-Life install with Day of Defeat in it, in the Steam libraries
/// [`crate::sys::installs::common_dirs`] finds.
pub fn installs(hint: Option<&Path>) -> Vec<Install> {
    let mut out = Vec::new();
    for common in crate::sys::installs::common_dirs(hint) {
        let Ok(entries) = std::fs::read_dir(&common) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.join("hl.exe").is_file() && mod_dir(&path).join("maps").is_dir() {
                out.push(Install {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    path: path.to_string_lossy().into_owned(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn is_ours(txt: &Path) -> bool {
    std::fs::read_to_string(txt).is_ok_and(|t| t.contains(OURS))
}

/// The page's saved edits for `map`: `%APPDATA%/dod-studio/overviews/<map>.json`.
pub fn edits_path(map: &str) -> PathBuf {
    crate::shared::paths::get_appdata_dir()
        .join("overviews")
        .join(format!("{}.json", safe(map)))
}

/// A map name as a file name: no path separators or `..`.
fn safe(map: &str) -> String {
    map.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_-.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_start_matches('.')
        .to_string()
}

/// The folders the game reads maps from, highest priority first:
/// `dod_addon` (with `-addons`), `dod`, then `dod_downloads`, where the
/// 25th Anniversary game saves maps downloaded from a server. Named from the
/// Game folder setting, `dod` by default (#402).
fn map_dirs(install: &Path) -> [PathBuf; 3] {
    [addon_dir(install), mod_dir(install), downloads_dir(install)]
}

/// Where `map`'s `.bsp` is in `install`, looking where the game does
/// ([`map_dirs`]); `dod/maps` when it is nowhere, so the error names the
/// usual place.
pub fn bsp_path(install: &Path, map: &str) -> PathBuf {
    let file = format!("{}.bsp", safe(map));
    map_dirs(install)
        .iter()
        .map(|dir| dir.join("maps").join(&file))
        .find(|p| p.is_file())
        .unwrap_or_else(|| mod_dir(install).join("maps").join(&file))
}

/// Every map in an install's map folders ([`map_dirs`]), and what overview
/// each has. A map in more than one folder is listed once, from the folder
/// the game would load it from.
pub fn maps(install: &Path) -> Vec<MapEntry> {
    let dod = mod_dir(install);
    let addon = addon_dir(install);
    let mut out: Vec<MapEntry> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in map_dirs(install) {
        let Ok(entries) = std::fs::read_dir(dir.join("maps")) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("bsp"))
            {
                continue;
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !seen.insert(name.to_ascii_lowercase()) {
                continue;
            }
            let txt = format!("{name}.txt");
            let game_txt = dod.join("overviews").join(&txt);
            let addon_txt = addon.join("overviews").join(&txt);
            out.push(MapEntry {
                has_overview: game_txt.is_file(),
                has_ours: is_ours(&game_txt) || is_ours(&addon_txt),
                has_edits: edits_path(&name).is_file() || sidecar_path(install, &name).is_file(),
                bsp: path.to_string_lossy().into_owned(),
                name,
            });
        }
    }
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    out
}

/// What [`save`] and [`save_hd`] did.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Saved {
    pub written: Vec<String>,
    /// Copies made in `dodstudio_backup` first: every file replaced or
    /// removed that wasn't this app's last write.
    pub backed_up: Vec<String>,
    /// An older overview of ours for the map in the other folder, removed:
    /// left in `dod_addon` it would win over a new one in `dod` whenever
    /// the game runs with `-addons`.
    #[serde(default)]
    pub removed: Vec<String>,
}

/// Each file this app last wrote in an install's overview folders, with the
/// SHA-256 of what it wrote ([`RECORD_FILE`]). A file whose bytes still match
/// is ours to replace or remove; any other file there (the player's own, a
/// server's, one of ours edited since, or one an older version wrote before
/// the record existed) is backed up first ([`back_up`]). A missing or
/// unreadable record only makes more backups, never fewer.
struct Record {
    install: PathBuf,
    files: std::collections::BTreeMap<String, String>,
}

impl Record {
    fn path(install: &Path) -> PathBuf {
        addon_dir(install).join("overviews").join(RECORD_FILE)
    }

    fn load(install: &Path) -> Self {
        let files = std::fs::read_to_string(Self::path(install))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            install: install.to_path_buf(),
            files,
        }
    }

    /// `file`'s place in the install, the same however Windows cases it.
    fn key(&self, file: &Path) -> String {
        file.strip_prefix(&self.install)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase()
    }

    /// `file` is still exactly what this app last wrote there.
    fn wrote_last(&self, file: &Path) -> bool {
        self.files
            .get(&self.key(file))
            .is_some_and(|hash| std::fs::read(file).is_ok_and(|bytes| sha(&bytes) == *hash))
    }

    fn wrote(&mut self, file: &Path, bytes: &[u8]) {
        let key = self.key(file);
        self.files.insert(key, sha(bytes));
    }

    fn removed(&mut self, file: &Path) {
        let key = self.key(file);
        self.files.remove(&key);
    }

    fn save(&self) -> Result<(), BackupError> {
        let path = Self::path(&self.install);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|source| BackupError::CreateFolder {
                path: folder.to_path_buf(),
                source,
            })?;
        }
        let record = |source| BackupError::Record {
            path: path.clone(),
            source,
        };
        let text = serde_json::to_string_pretty(&self.files)
            .map_err(|e| record(std::io::Error::other(e)))?;
        std::fs::write(&path, text).map_err(record)
    }
}

/// Why a backup, or the record of what this app wrote, couldn't be made.
/// A backup's failure stops the save before the file it guards is touched.
#[derive(Debug)]
enum BackupError {
    CreateFolder {
        path: PathBuf,
        source: std::io::Error,
    },
    Copy {
        path: PathBuf,
        source: std::io::Error,
    },
    Record {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::CreateFolder { path, source }
        | Self::Copy { path, source }
        | Self::Record { path, source }) = self;
        f.write_str(&crate::messages::path_failed(path.display(), source))
    }
}

impl std::error::Error for BackupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let (Self::CreateFolder { source, .. }
        | Self::Copy { source, .. }
        | Self::Record { source, .. }) = self;
        Some(source)
    }
}

fn sha(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The name of backup `n` of `file` (`dod_anzio.tga`): its own name for the
/// first, then `dod_anzio (2).tga`, `dod_anzio (3).tga`.
fn backup_name(file: &Path, n: u32) -> String {
    let name = file
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if n == 1 {
        return name;
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem} ({n}).{ext}"),
        None => format!("{name} ({n})"),
    }
}

/// A backup of `file` in `backups` already holds the same bytes.
fn already_kept(backups: &Path, file: &Path) -> bool {
    let Ok(bytes) = std::fs::read(file) else {
        return false;
    };
    let first = backup_name(file, 1);
    let (stem, ext) = first.rsplit_once('.').unwrap_or((&first, ""));
    let (prefix, suffix) = (format!("{stem} ("), format!(").{ext}"));
    let Ok(entries) = std::fs::read_dir(backups) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let numbered = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(&suffix))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        (name == first || numbered)
            && entry
                .metadata()
                .is_ok_and(|m| m.len() == bytes.len() as u64)
            && std::fs::read(entry.path()).is_ok_and(|kept| kept == bytes)
    })
}

/// The number `name` (a file in a backup folder) has as a backup of the
/// file named `file`: 1 for the same name, `n` for `stem (n).ext`, either
/// cased any way, as Windows matches names.
fn backup_number(file: &str, name: &str) -> Option<u32> {
    let (file, name) = (file.to_lowercase(), name.to_lowercase());
    if name == file {
        return Some(1);
    }
    let (stem, ext) = file.rsplit_once('.').unwrap_or((&file, ""));
    name.strip_prefix(&format!("{stem} ("))
        .and_then(|rest| rest.strip_suffix(&format!(").{ext}")))
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse().ok())
}

/// The highest number any of `family`'s names has taken in `backups`
/// (0 for none).
fn highest_taken(backups: &Path, family: &[String]) -> u32 {
    let Ok(entries) = std::fs::read_dir(backups) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            family
                .iter()
                .filter_map(|file| backup_number(file, &name))
                .max()
        })
        .max()
        .unwrap_or(0)
}

/// The file names that share backup numbers for `map`'s overview: its
/// `.txt` and both image formats, so a backup of one of them made at
/// another save never takes a number that reads as a pair with another's.
fn overview_family(map: &str) -> Vec<String> {
    ["txt", "bmp", "tga"]
        .iter()
        .map(|ext| format!("{map}.{ext}"))
        .collect()
}

/// Copies `files`, all in `folder`, into `folder/dodstudio_backup` as one
/// set: every file gets the same number, one above the highest any name in
/// `family` has taken there ([`backup_name`]), so a `.txt` and the image it
/// names stay together and a later backup never pairs with an older one.
/// A backup is never replaced, and a file already kept there byte for byte
/// is not copied again. Each copy keeps its file's date and is on disk
/// before this returns. Returns the backups made.
fn back_up(
    folder: &Path,
    files: &[PathBuf],
    family: &[String],
) -> Result<Vec<String>, BackupError> {
    let backups = folder.join(BACKUP_DIR);
    let files: Vec<&PathBuf> = files
        .iter()
        .filter(|file| !already_kept(&backups, file))
        .collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(&backups).map_err(|source| BackupError::CreateFolder {
        path: backups.clone(),
        source,
    })?;
    let n = (highest_taken(&backups, family).saturating_add(1)..)
        .find(|&n| {
            files
                .iter()
                .all(|file| !backups.join(backup_name(file, n)).exists())
        })
        .unwrap_or(u32::MAX);
    let mut made = Vec::new();
    for file in files {
        let to = backups.join(backup_name(file, n));
        let mut from = std::fs::File::open(file).map_err(|source| BackupError::Copy {
            path: file.to_path_buf(),
            source,
        })?;
        let copy = |source| BackupError::Copy {
            path: to.clone(),
            source,
        };
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&to)
            .map_err(copy)?;
        std::io::copy(&mut from, &mut out).map_err(copy)?;
        let modified = from
            .metadata()
            .and_then(|m| m.modified())
            .map_err(|source| BackupError::Copy {
                path: file.to_path_buf(),
                source,
            })?;
        out.set_modified(modified).map_err(copy)?;
        // On disk before the original is overwritten or removed.
        out.sync_all().map_err(copy)?;
        made.push(to.to_string_lossy().into_owned());
    }
    Ok(made)
}

/// Writes `image` (already encoded) and its `.txt` for `map`. Each file there
/// that isn't exactly what this app last wrote ([`Record`]) is backed up into
/// `overviews/dodstudio_backup` first, every save, so a second overview of
/// the player's own put there later is kept too; when the `.txt` is theirs,
/// their image in the other format goes with it. Backups are never replaced.
pub fn save(
    install: &Path,
    target: Target,
    map: &str,
    format: Format,
    image: &[u8],
    transform: &Transform,
) -> Result<Saved, String> {
    let map = safe(map);
    let folder = match target {
        Target::Addon => addon_dir(install).join("overviews"),
        Target::Game => mod_dir(install).join("overviews"),
    };
    std::fs::create_dir_all(&folder)
        .map_err(|e| crate::messages::path_failed(folder.display(), e))?;
    let txt = folder.join(format!("{map}.txt"));
    let mut saved = Saved::default();
    let mut record = Record::load(install);

    let (ext, other_ext) = match format {
        Format::Tga => ("tga", "bmp"),
        Format::Bmp => ("bmp", "tga"),
    };
    let image_path = folder.join(format!("{map}.{ext}"));
    let theirs = |file: &PathBuf| file.is_file() && !record.wrote_last(file);
    let mut keep: Vec<PathBuf> = [txt.clone(), image_path.clone()]
        .into_iter()
        .filter(theirs)
        .collect();
    let other_image = folder.join(format!("{map}.{other_ext}"));
    if theirs(&txt) && theirs(&other_image) {
        keep.push(other_image);
    }
    let other = match target {
        Target::Addon => mod_dir(install).join("overviews"),
        Target::Game => addon_dir(install).join("overviews"),
    };
    let stale: Vec<PathBuf> = if is_ours(&other.join(format!("{map}.txt"))) {
        ["txt", "bmp", "tga"]
            .iter()
            .map(|ext| other.join(format!("{map}.{ext}")))
            .filter(|file| file.is_file())
            .collect()
    } else {
        Vec::new()
    };
    let other_keep: Vec<PathBuf> = stale
        .iter()
        .filter(|file| !record.wrote_last(file))
        .cloned()
        .collect();
    // Every backup, in both folders, before anything is written or
    // removed: a failed one leaves both folders as they were.
    let family = overview_family(&map);
    saved.backed_up = back_up(&folder, &keep, &family).map_err(|e| e.to_string())?;
    saved
        .backed_up
        .extend(back_up(&other, &other_keep, &family).map_err(|e| e.to_string())?);

    std::fs::write(&image_path, image)
        .map_err(|e| crate::messages::path_failed(image_path.display(), e))?;
    record.wrote(&image_path, image);
    saved
        .written
        .push(image_path.to_string_lossy().into_owned());
    let text = transform.text(&map, &format!("overviews/{map}.{ext}"));
    std::fs::write(&txt, &text).map_err(|e| crate::messages::path_failed(txt.display(), e))?;
    record.wrote(&txt, text.as_bytes());
    saved.written.push(txt.to_string_lossy().into_owned());

    for file in stale {
        if std::fs::remove_file(&file).is_ok() {
            record.removed(&file);
            saved.removed.push(file.to_string_lossy().into_owned());
        }
    }
    record.save().map_err(|e| e.to_string())?;
    Ok(saved)
}

/// What the page hands over to write: its drawing as base64 RGBA, and where.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Export {
    pub install: String,
    pub map: String,
    pub target: Target,
    pub format: Format,
    pub width: u32,
    pub height: u32,
    /// Base64 of `width * height * 4` bytes, rows top first.
    pub rgba: String,
    pub transform: Transform,
    /// The page's edits, written beside the high-quality copy so the
    /// overview can be picked up again on another PC ([`sidecar_path`]).
    #[serde(default)]
    pub edits: Option<serde_json::Value>,
}

/// Encodes the page's drawing and writes it with [`save`].
pub fn export(request: &Export) -> Result<Saved, String> {
    use base64::Engine as _;
    let rgba = base64::engine::general_purpose::STANDARD
        .decode(request.rgba.as_bytes())
        .map_err(crate::messages::overview_drawing_incomplete)?;
    let image = match request.format {
        Format::Tga => super::image::tga(request.width, request.height, &rgba)?,
        Format::Bmp => super::image::bmp(request.width, request.height, &rgba)?,
    };
    let install = Path::new(&request.install);
    let mut saved = save(
        install,
        request.target,
        &request.map,
        request.format,
        &image,
        &request.transform,
    )?;
    if let Some(edits) = &request.edits {
        saved
            .written
            .push(save_sidecar(install, &request.map, edits)?);
    }
    Ok(saved)
}

/// The page's edits that travel with an overview:
/// `dod_addon/overviews/<map>.dodstudio.json`, with DoD Studio's other
/// files, not in the game's `.txt` (which the game reads on joining a map).
/// Copied with the overview to another PC, it lets the page pick the edits
/// up there.
pub fn sidecar_path(install: &Path, map: &str) -> PathBuf {
    addon_dir(install)
        .join("overviews")
        .join(format!("{}.dodstudio.json", safe(map)))
}

fn save_sidecar(install: &Path, map: &str, edits: &serde_json::Value) -> Result<String, String> {
    let path = sidecar_path(install, map);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|e| crate::messages::path_failed(folder.display(), e))?;
    }
    let text = serde_json::to_string_pretty(edits).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| crate::messages::path_failed(path.display(), e))?;
    Ok(path.to_string_lossy().into_owned())
}

/// The page's edits for `map`: this PC's own, else the ones saved beside
/// the install's overview ([`sidecar_path`]).
pub fn load_edits_for(install: Option<&Path>, map: &str) -> Option<serde_json::Value> {
    load_edits(map).or_else(|| {
        let text = std::fs::read_to_string(sidecar_path(install?, map)).ok()?;
        serde_json::from_str(&text).ok()
    })
}

/// Writes the high-quality copy, `dod_addon/overviews/<map>_hd.tga`: only
/// DoD Studio's hook reads it (cutting the game's tiles from it), so it
/// stays out of the game's own folder. One an older version left in
/// `dod/overviews` is removed. Either file, when it isn't exactly what this
/// app last wrote ([`Record`]), is backed up in its own folder first.
pub fn save_hd(
    install: &Path,
    map: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Saved, String> {
    let map = safe(map);
    let folder = addon_dir(install).join("overviews");
    std::fs::create_dir_all(&folder)
        .map_err(|e| crate::messages::path_failed(folder.display(), e))?;
    let bytes = super::image::tga_hd(width, height, rgba)?;
    let mut record = Record::load(install);
    let mut saved = Saved::default();
    let path = folder.join(format!("{map}_hd.tga"));
    let game = mod_dir(install).join("overviews");
    let old = game.join(format!("{map}_hd.tga"));
    // Both backups before anything is written or removed, as in [`save`].
    // The high-quality copy's numbers are its own.
    let family = [format!("{map}_hd.tga")];
    if path.is_file() && !record.wrote_last(&path) {
        saved.backed_up =
            back_up(&folder, std::slice::from_ref(&path), &family).map_err(|e| e.to_string())?;
    }
    if old.is_file() && !record.wrote_last(&old) {
        saved.backed_up.extend(
            back_up(&game, std::slice::from_ref(&old), &family).map_err(|e| e.to_string())?,
        );
    }
    std::fs::write(&path, &bytes).map_err(|e| crate::messages::path_failed(path.display(), e))?;
    record.wrote(&path, &bytes);
    saved.written.push(path.to_string_lossy().into_owned());
    if old.is_file() && std::fs::remove_file(&old).is_ok() {
        record.removed(&old);
        saved.removed.push(old.to_string_lossy().into_owned());
    }
    record.save().map_err(|e| e.to_string())?;
    Ok(saved)
}

/// The page's saved edits for `map`, as it wrote them.
pub fn load_edits(map: &str) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(edits_path(map)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Forgets the page's edits for `map`. Nothing saved is not an error.
pub fn remove_edits(map: &str) -> Result<(), String> {
    match std::fs::remove_file(edits_path(map)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

pub fn save_edits(map: &str, edits: &serde_json::Value) -> Result<(), String> {
    let path = edits_path(map);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| crate::messages::path_failed(dir.display(), e))?;
    }
    let text = serde_json::to_string_pretty(edits).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| crate::messages::path_failed(path.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn transform() -> Transform {
        Transform {
            zoom: 1.5,
            origin: [1.0, 2.0, 0.0],
            rotated: false,
            height: 0.0,
        }
    }

    #[test]
    fn a_users_overview_is_backed_up_once_and_ours_replace_it() {
        let dir = Scratch::new("overview_save");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        std::fs::create_dir_all(&overviews).unwrap();
        std::fs::write(overviews.join("dod_x.txt"), "the user's own").unwrap();
        std::fs::write(overviews.join("dod_x.bmp"), "their image").unwrap();

        let saved = save(
            install,
            Target::Game,
            "dod_x",
            Format::Tga,
            b"tga",
            &transform(),
        )
        .unwrap();
        assert_eq!(saved.backed_up.len(), 2);
        let backups = overviews.join(BACKUP_DIR);
        assert_eq!(
            std::fs::read(backups.join("dod_x.bmp")).unwrap(),
            b"their image"
        );
        assert!(
            std::fs::read_to_string(overviews.join("dod_x.txt"))
                .unwrap()
                .contains(OURS)
        );
        assert!(
            std::fs::read_to_string(overviews.join("dod_x.txt"))
                .unwrap()
                .contains("overviews/dod_x.tga")
        );

        // A second save: the txt is ours now, nothing more is backed up, and
        // the original backup is untouched.
        let again = save(
            install,
            Target::Game,
            "dod_x",
            Format::Bmp,
            b"bmp",
            &transform(),
        )
        .unwrap();
        assert!(again.backed_up.is_empty());
        assert_eq!(
            std::fs::read(backups.join("dod_x.txt")).unwrap(),
            b"the user's own"
        );
    }

    #[test]
    fn the_addon_target_writes_under_dod_addon() {
        let dir = Scratch::new("overview_addon");
        let saved = save(
            dir.path(),
            Target::Addon,
            "dod_y",
            Format::Bmp,
            b"bmp",
            &transform(),
        )
        .unwrap();
        assert!(
            dir.path()
                .join("dod_addon")
                .join("overviews")
                .join("dod_y.bmp")
                .is_file()
        );
        assert_eq!(saved.written.len(), 2);
    }

    #[test]
    fn saving_to_dod_removes_our_older_copy_in_dod_addon() {
        let dir = Scratch::new("overview_move");
        save(
            dir.path(),
            Target::Addon,
            "dod_z",
            Format::Tga,
            b"tga",
            &transform(),
        )
        .unwrap();
        let saved = save(
            dir.path(),
            Target::Game,
            "dod_z",
            Format::Tga,
            b"tga",
            &transform(),
        )
        .unwrap();
        let addon = dir.path().join("dod_addon").join("overviews");
        assert!(!addon.join("dod_z.txt").exists());
        assert!(!addon.join("dod_z.tga").exists());
        assert_eq!(saved.removed.len(), 2);
        assert!(
            dir.path()
                .join("dod")
                .join("overviews")
                .join("dod_z.tga")
                .is_file()
        );
    }

    #[test]
    fn someone_elses_overview_in_the_other_folder_is_left_alone() {
        let dir = Scratch::new("overview_keep");
        let addon = dir.path().join("dod_addon").join("overviews");
        std::fs::create_dir_all(&addon).unwrap();
        std::fs::write(addon.join("dod_w.txt"), "a server's own").unwrap();
        let saved = save(
            dir.path(),
            Target::Game,
            "dod_w",
            Format::Tga,
            b"tga",
            &transform(),
        )
        .unwrap();
        assert!(saved.removed.is_empty());
        assert!(addon.join("dod_w.txt").is_file());
    }

    #[test]
    fn the_high_quality_copy_goes_to_dod_addon() {
        let dir = Scratch::new("overview_hd");
        let game = dir.path().join("dod").join("overviews");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("dod_v_hd.tga"), "older").unwrap();
        let rgba = vec![0u8; 4 * 1024 * 768];
        let saved = save_hd(dir.path(), "dod_v", 1024, 768, &rgba).unwrap();
        assert!(
            saved.written[0]
                .replace('\\', "/")
                .ends_with("dod_addon/overviews/dod_v_hd.tga")
        );
        assert!(!game.join("dod_v_hd.tga").exists());
        // Nothing says the old copy is ours, so it is kept before it goes.
        assert_eq!(
            std::fs::read(game.join(BACKUP_DIR).join("dod_v_hd.tga")).unwrap(),
            b"older"
        );
    }

    fn save_tga(install: &Path, map: &str, image: &[u8]) -> Saved {
        save(install, Target::Game, map, Format::Tga, image, &transform()).unwrap()
    }

    #[test]
    fn a_later_overview_of_their_own_is_backed_up_too_and_the_first_backup_kept() {
        let dir = Scratch::new("overview_second_own");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        std::fs::create_dir_all(&overviews).unwrap();
        std::fs::write(overviews.join("dod_x.txt"), "their first").unwrap();
        std::fs::write(overviews.join("dod_x.tga"), "first image").unwrap();
        save_tga(install, "dod_x", b"ours");

        // They put another overview of their own there later.
        std::fs::write(overviews.join("dod_x.txt"), "their second").unwrap();
        std::fs::write(overviews.join("dod_x.tga"), "second image").unwrap();
        let saved = save_tga(install, "dod_x", b"ours again");

        let backups = overviews.join(BACKUP_DIR);
        assert_eq!(saved.backed_up.len(), 2);
        assert_eq!(
            std::fs::read(backups.join("dod_x (2).txt")).unwrap(),
            b"their second"
        );
        assert_eq!(
            std::fs::read(backups.join("dod_x (2).tga")).unwrap(),
            b"second image"
        );
        assert_eq!(
            std::fs::read(backups.join("dod_x.txt")).unwrap(),
            b"their first"
        );
        assert_eq!(
            std::fs::read(backups.join("dod_x.tga")).unwrap(),
            b"first image"
        );
    }

    #[test]
    fn an_image_of_theirs_with_no_txt_beside_it_is_backed_up() {
        let dir = Scratch::new("overview_image_only");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        std::fs::create_dir_all(&overviews).unwrap();
        std::fs::write(overviews.join("dod_x.tga"), "their image").unwrap();

        let saved = save_tga(install, "dod_x", b"ours");
        assert_eq!(saved.backed_up.len(), 1);
        assert_eq!(
            std::fs::read(overviews.join(BACKUP_DIR).join("dod_x.tga")).unwrap(),
            b"their image"
        );
    }

    #[test]
    fn a_file_of_ours_changed_since_is_backed_up_and_one_left_as_written_is_not() {
        let dir = Scratch::new("overview_edited");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        save_tga(install, "dod_x", b"ours");
        // Still marked ours, but edited by hand.
        let edited = format!(
            "{}// moved a little\n",
            std::fs::read_to_string(overviews.join("dod_x.txt")).unwrap()
        );
        std::fs::write(overviews.join("dod_x.txt"), &edited).unwrap();

        let saved = save_tga(install, "dod_x", b"ours");
        assert_eq!(saved.backed_up.len(), 1);
        assert_eq!(
            std::fs::read_to_string(overviews.join(BACKUP_DIR).join("dod_x.txt")).unwrap(),
            edited
        );
        // The image was left as written, and nothing changed since that save.
        assert!(save_tga(install, "dod_x", b"ours").backed_up.is_empty());
    }

    #[test]
    fn the_same_file_of_theirs_is_not_backed_up_twice() {
        let dir = Scratch::new("overview_same_twice");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        std::fs::create_dir_all(&overviews).unwrap();
        std::fs::write(overviews.join("dod_x.tga"), "their image").unwrap();
        save_tga(install, "dod_x", b"ours");
        // They copy the same file back from the backup.
        std::fs::write(overviews.join("dod_x.tga"), "their image").unwrap();

        assert!(save_tga(install, "dod_x", b"ours").backed_up.is_empty());
        let kept = std::fs::read_dir(overviews.join(BACKUP_DIR))
            .unwrap()
            .count();
        assert_eq!(kept, 1);
    }

    #[test]
    fn an_older_copy_in_the_other_folder_not_recorded_as_ours_is_backed_up_before_it_goes() {
        let dir = Scratch::new("overview_other_unrecorded");
        let install = dir.path();
        let addon = install.join("dod_addon").join("overviews");
        std::fs::create_dir_all(&addon).unwrap();
        // An older version's copy: marked ours, but written before the record.
        std::fs::write(addon.join("dod_z.txt"), format!("// {OURS}\n")).unwrap();
        std::fs::write(addon.join("dod_z.tga"), "older image").unwrap();

        let saved = save_tga(install, "dod_z", b"ours");
        assert_eq!(saved.removed.len(), 2);
        assert!(!addon.join("dod_z.tga").exists());
        assert_eq!(
            std::fs::read(addon.join(BACKUP_DIR).join("dod_z.tga")).unwrap(),
            b"older image"
        );
        assert_eq!(saved.backed_up.len(), 2);
    }

    #[test]
    fn a_high_quality_copy_not_ours_in_dod_addon_is_backed_up_and_ours_is_simply_replaced() {
        let dir = Scratch::new("overview_hd_addon");
        let addon = dir.path().join("dod_addon").join("overviews");
        std::fs::create_dir_all(&addon).unwrap();
        std::fs::write(addon.join("dod_v_hd.tga"), "someone's").unwrap();
        let rgba = vec![0u8; 4 * 1024 * 768];

        let saved = save_hd(dir.path(), "dod_v", 1024, 768, &rgba).unwrap();
        assert_eq!(saved.backed_up.len(), 1);
        assert_eq!(
            std::fs::read(addon.join(BACKUP_DIR).join("dod_v_hd.tga")).unwrap(),
            b"someone's"
        );
        let again = save_hd(dir.path(), "dod_v", 1024, 768, &rgba).unwrap();
        assert!(again.backed_up.is_empty());
    }

    #[test]
    fn an_old_high_quality_copy_recorded_as_ours_is_removed_with_no_backup() {
        let dir = Scratch::new("overview_hd_ours");
        let game = dir.path().join("dod").join("overviews");
        std::fs::create_dir_all(&game).unwrap();
        let old = game.join("dod_v_hd.tga");
        std::fs::write(&old, "ours, from before").unwrap();
        let mut record = Record::load(dir.path());
        record.wrote(&old, b"ours, from before");
        record.save().unwrap();

        let rgba = vec![0u8; 4 * 1024 * 768];
        let saved = save_hd(dir.path(), "dod_v", 1024, 768, &rgba).unwrap();
        assert!(!old.exists());
        assert!(saved.backed_up.is_empty());
        assert!(!game.join(BACKUP_DIR).exists());
    }

    #[test]
    fn backups_are_numbered_from_the_second() {
        assert_eq!(
            backup_name(Path::new("o/dod_anzio.tga"), 1),
            "dod_anzio.tga"
        );
        assert_eq!(
            backup_name(Path::new("o/dod_anzio.tga"), 3),
            "dod_anzio (3).tga"
        );
        assert_eq!(
            backup_name(Path::new("o/dod_v_hd.tga"), 2),
            "dod_v_hd (2).tga"
        );
    }

    #[test]
    fn a_backup_that_fails_in_the_other_folder_leaves_the_game_folder_untouched() {
        let dir = Scratch::new("overview_other_backup_fails");
        let install = dir.path();
        let addon = install.join("dod_addon").join("overviews");
        std::fs::create_dir_all(&addon).unwrap();
        // An older version's copy, marked ours but not in the record, whose
        // backup can't be made: a file stands where the folder would go.
        std::fs::write(addon.join("dod_z.txt"), format!("// {OURS}\n")).unwrap();
        std::fs::write(addon.join(BACKUP_DIR), "in the way").unwrap();

        let result = save(
            install,
            Target::Game,
            "dod_z",
            Format::Tga,
            b"ours",
            &transform(),
        );
        assert!(result.is_err());
        let game = install.join("dod").join("overviews");
        assert!(!game.join("dod_z.tga").exists());
        assert!(!game.join("dod_z.txt").exists());
        assert!(addon.join("dod_z.txt").exists());
        assert!(!Record::path(install).exists());
    }

    #[test]
    fn a_backup_that_fails_for_the_old_high_quality_copy_leaves_dod_addon_untouched() {
        let dir = Scratch::new("overview_hd_backup_fails");
        let install = dir.path();
        let game = install.join("dod").join("overviews");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("dod_v_hd.tga"), "someone's").unwrap();
        std::fs::write(game.join(BACKUP_DIR), "in the way").unwrap();

        let rgba = vec![0u8; 4 * 1024 * 768];
        assert!(save_hd(install, "dod_v", 1024, 768, &rgba).is_err());
        let addon = install.join("dod_addon").join("overviews");
        assert!(!addon.join("dod_v_hd.tga").exists());
        assert!(game.join("dod_v_hd.tga").exists());
        assert!(!Record::path(install).exists());
    }

    #[test]
    fn a_backup_keeps_the_players_file_date() {
        let dir = Scratch::new("overview_backup_date");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        std::fs::create_dir_all(&overviews).unwrap();
        let theirs = overviews.join("dod_x.txt");
        std::fs::write(&theirs, "the user's own").unwrap();
        let then =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_546_300_800);
        std::fs::File::options()
            .write(true)
            .open(&theirs)
            .unwrap()
            .set_modified(then)
            .unwrap();

        save_tga(install, "dod_x", b"ours");
        let kept = std::fs::metadata(overviews.join(BACKUP_DIR).join("dod_x.txt")).unwrap();
        assert_eq!(kept.modified().unwrap(), then);
    }

    #[test]
    fn the_record_key_is_the_same_however_windows_cases_it() {
        let dir = Scratch::new("overview_record_key");
        let record = Record::load(dir.path());
        assert_eq!(
            record.key(&dir.path().join("DOD\\Overviews\\Dod_X.TXT")),
            "dod/overviews/dod_x.txt"
        );
        assert_eq!(
            record.key(&dir.path().join("dod").join("overviews").join("dod_x.txt")),
            "dod/overviews/dod_x.txt"
        );
    }

    #[test]
    fn a_set_takes_a_number_none_of_its_names_has() {
        let dir = Scratch::new("overview_set_number");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        let backups = overviews.join(BACKUP_DIR);
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("dod_x.txt"), "an older backup").unwrap();
        std::fs::write(overviews.join("dod_x.txt"), "their own").unwrap();
        std::fs::write(overviews.join("dod_x.tga"), "their image").unwrap();

        let saved = save_tga(install, "dod_x", b"ours");
        assert_eq!(saved.backed_up.len(), 2);
        assert_eq!(
            std::fs::read(backups.join("dod_x (2).txt")).unwrap(),
            b"their own"
        );
        assert_eq!(
            std::fs::read(backups.join("dod_x (2).tga")).unwrap(),
            b"their image"
        );
        assert!(!backups.join("dod_x.tga").exists());
    }

    #[test]
    fn a_later_backup_of_one_file_never_pairs_with_an_older_one() {
        let dir = Scratch::new("overview_later_single");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        std::fs::create_dir_all(&overviews).unwrap();
        // The first save keeps their .txt; they had no image.
        std::fs::write(overviews.join("dod_x.txt"), "their own").unwrap();
        save_tga(install, "dod_x", b"ours");
        // Later they put an image of their own beside our .txt.
        std::fs::write(overviews.join("dod_x.tga"), "their image").unwrap();

        let saved = save_tga(install, "dod_x", b"ours");
        let backups = overviews.join(BACKUP_DIR);
        assert_eq!(saved.backed_up.len(), 1);
        assert_eq!(
            std::fs::read(backups.join("dod_x (2).tga")).unwrap(),
            b"their image"
        );
        assert!(!backups.join("dod_x.tga").exists());
    }

    #[test]
    fn a_backup_named_in_other_case_still_counts() {
        let dir = Scratch::new("overview_backup_case");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        let backups = overviews.join(BACKUP_DIR);
        std::fs::create_dir_all(&backups).unwrap();
        // A backup copied in by hand, cased as Windows lets it be.
        std::fs::write(backups.join("DOD_X (3).TXT"), "an older backup").unwrap();
        std::fs::write(overviews.join("dod_x.txt"), "their own").unwrap();
        std::fs::write(overviews.join("dod_x.tga"), "their image").unwrap();

        let saved = save_tga(install, "dod_x", b"ours");
        assert_eq!(saved.backed_up.len(), 2);
        assert_eq!(
            std::fs::read(backups.join("dod_x (4).txt")).unwrap(),
            b"their own"
        );
        assert_eq!(
            std::fs::read(backups.join("dod_x (4).tga")).unwrap(),
            b"their image"
        );
    }

    #[test]
    fn a_damaged_record_only_means_more_backups() {
        let dir = Scratch::new("overview_damaged_record");
        let install = dir.path();
        let overviews = install.join("dod").join("overviews");
        save_tga(install, "dod_x", b"ours");
        std::fs::write(Record::path(install), "{ not json").unwrap();

        let saved = save_tga(install, "dod_x", b"ours");
        assert_eq!(saved.backed_up.len(), 2);
        let backups = overviews.join(BACKUP_DIR);
        assert_eq!(std::fs::read(backups.join("dod_x.tga")).unwrap(), b"ours");
        assert!(backups.join("dod_x.txt").is_file());
        let text = std::fs::read_to_string(Record::path(install)).unwrap();
        let files: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&text).unwrap();
        assert!(files.contains_key("dod/overviews/dod_x.tga"));
    }

    #[test]
    fn the_edits_travel_with_the_overview() {
        use base64::Engine as _;
        let dir = Scratch::new("overview_sidecar");
        let edits = serde_json::json!({ "version": 1, "labels": [{ "text": "Church" }] });
        let request = Export {
            install: dir.path().to_string_lossy().into_owned(),
            map: "dod_u".to_string(),
            target: Target::Game,
            format: Format::Tga,
            width: 128,
            height: 128,
            rgba: base64::engine::general_purpose::STANDARD.encode(vec![0u8; 128 * 128 * 4]),
            transform: transform(),
            edits: Some(edits.clone()),
        };
        let saved = export(&request).unwrap();
        let sidecar = sidecar_path(dir.path(), "dod_u");
        assert!(sidecar.ends_with("dod_addon/overviews/dod_u.dodstudio.json"));
        assert!(
            saved
                .written
                .contains(&sidecar.to_string_lossy().into_owned())
        );
        let text = std::fs::read_to_string(&sidecar).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            edits
        );
        // Nothing of ours in the game's .txt beyond its one comment line.
        let txt = std::fs::read_to_string(dir.path().join("dod/overviews/dod_u.txt")).unwrap();
        assert!(!txt.contains("Church"));
    }

    #[test]
    fn maps_are_listed_from_addon_dod_and_downloads_once_each() {
        let dir = Scratch::new("overview_map_dirs");
        let install = dir.path();
        for (folder, map) in [
            ("dod", "dod_anzio"),
            ("dod", "dod_both"),
            ("dod_addon", "dod_both"),
            ("dod_downloads", "dod_saints2_b5e"),
        ] {
            let maps = install.join(folder).join("maps");
            std::fs::create_dir_all(&maps).unwrap();
            std::fs::write(maps.join(format!("{map}.bsp")), folder).unwrap();
        }

        let listed = maps(install);
        let names: Vec<&str> = listed.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["dod_anzio", "dod_both", "dod_saints2_b5e"]);
        // A map in two folders comes from the one the game loads first.
        let both = listed.iter().find(|m| m.name == "dod_both").unwrap();
        assert!(both.bsp.contains("dod_addon"));

        assert_eq!(
            std::fs::read_to_string(bsp_path(install, "dod_saints2_b5e")).unwrap(),
            "dod_downloads"
        );
        assert_eq!(
            std::fs::read_to_string(bsp_path(install, "dod_both")).unwrap(),
            "dod_addon"
        );
        assert!(bsp_path(install, "dod_missing").ends_with("dod/maps/dod_missing.bsp"));
    }

    #[test]
    fn map_names_cannot_leave_the_folder() {
        assert_eq!(safe("../../evil"), "_.._evil");
        assert_eq!(safe("dod_anzio"), "dod_anzio");
    }
}
