// maps/wad_fetch.rs
// Get a WAD file a map needs and the game lacks (#1592), into the game
// folder's `_addon`, never the game folder itself (CLAUDE.md: Studio writes
// only into dod_addon). The engine searches `_addon` first with `-addons`,
// which every Studio launch passes.
//
// Two places to get it, in this order: the map mirror, which lays out every
// file at its path under `dod/` (a WAD is `<mirror>/<name>.wad`), and failing
// that another folder of a Half-Life install on this PC that holds a file by
// that name (the movie copies often have a WAD the stock install's maps
// brought in). What arrives is checked for a WAD header before it lands:
// the engine stops on a file without one just as it does on a missing one.
// A file already in `_addon` is never overwritten.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::map_wads::wads_in;
use crate::log_markdown;
use crate::messages::map_wads as msg;
use crate::utils::download::{Control, DownloadError};

/// A WAD a map would name is far below this; the cap stops a mirror that
/// serves something else from being read into memory without end.
pub const MAX_WAD_BYTES: u64 = 128 * 1024 * 1024;
/// The two headers `TEX_InitFromWad` accepts.
const WAD_MAGICS: [&[u8; 4]; 2] = [b"WAD2", b"WAD3"];
/// The header: magic, lump count, directory offset.
const WAD_HEADER_BYTES: u64 = 12;
/// One entry of the lump directory.
const WAD_LUMP_BYTES: u64 = 32;
const PART_SUFFIX: &str = ".part";
const CHUNK_BYTES: usize = 64 * 1024;

/// Where getting one WAD is, for a progress line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WadStep {
    /// `chunk` more bytes arrived from the mirror; `total` is the size it stated.
    Downloaded { chunk: u64, total: Option<u64> },
    /// `chunk` more bytes copied from another install; `total` is the file's size.
    Copied { chunk: u64, total: Option<u64> },
}

/// Where a WAD came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WadSource {
    /// Downloaded from this URL.
    Mirror(String),
    /// Copied from this file.
    Copy(PathBuf),
    /// Already in the folder: nothing was done.
    AlreadyThere,
}

/// One WAD in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WadOutcome {
    pub name: String,
    pub installed: PathBuf,
    pub source: WadSource,
    pub bytes: u64,
}

/// Why a WAD could not be put in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchWadError {
    /// The name isn't a plain `<name>.wad`, so it can't go into a URL or a path.
    NotAWadName(String),
    /// Neither the mirror nor any install on this PC had it.
    NotFound { name: String, mirror: String },
    /// A file arrived but has no WAD header.
    NotAWad { from: String },
    /// Reading the copy from another install failed.
    Read { path: PathBuf, error: String },
    /// Writing it into the folder failed.
    Write { path: PathBuf, error: String },
    /// The cancel was pressed before it was in place (#1616).
    Cancelled,
    /// The mirror isn't https, so nothing is fetched from it (#2162).
    MirrorNotHttps,
}

impl std::fmt::Display for FetchWadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NotAWadName(name) => msg::not_a_wad_name(name),
            Self::NotFound { name, mirror } => msg::not_found(name, mirror),
            Self::NotAWad { from } => msg::not_a_wad(from),
            Self::Read { path, error } => msg::could_not_read(path.display(), error),
            Self::Write { path, error } => msg::could_not_write(path.display(), error),
            Self::Cancelled => DownloadError::Cancelled.to_string(),
            Self::MirrorNotHttps => crate::messages::MAP_MIRRORS_MUST_BE_HTTPS.to_string(),
        };
        f.write_str(&text)
    }
}

/// Where to look for WADs.
#[derive(Debug, Clone)]
pub struct WadSources {
    /// The map mirror's base URL (`map_fetch::DEFAULT_MIRROR`).
    pub mirror: String,
    /// The folders of the Half-Life installs on this PC (`sys::installs`).
    pub installs: Vec<PathBuf>,
}

/// A WAD file name worth putting into a URL and a path: letters, digits,
/// `_`, `-`, `+` and `.`, ending in `.wad`, no folders.
pub fn is_safe_wad_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.len() > 4
        && lower.len() <= 64
        && lower.ends_with(".wad")
        && !lower.starts_with('.')
        && lower
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.'))
}

/// Where the mirror keeps a WAD: beside the game folder's own files, in
/// lower case. The mirror's names are case-sensitive and lower case
/// (`Anjou2.wad` is a 404 where `anjou2.wad` is there), while a map may spell
/// the name either way (#1594 review). A mirror that isn't https is refused,
/// as `map_url` refuses one (#2162).
pub fn wad_url(mirror: &str, name: &str) -> Result<String, FetchWadError> {
    if !is_safe_wad_name(name) {
        return Err(FetchWadError::NotAWadName(name.to_string()));
    }
    if !super::map_fetch::is_https_mirror(mirror) {
        return Err(FetchWadError::MirrorNotHttps);
    }
    Ok(format!(
        "{}/{}",
        mirror.trim_end_matches('/'),
        name.to_ascii_lowercase()
    ))
}

/// A file named `name` (any case) in a top-level folder of one of
/// `installs`, the `dod` folders of each install first. `None` when no
/// install has one.
pub fn find_wad_on_pc(name: &str, installs: &[PathBuf]) -> Option<PathBuf> {
    let wanted = name.to_ascii_lowercase();
    installs
        .iter()
        .flat_map(|install| install_folders(install))
        .find_map(|dir| file_named(&dir, &wanted))
}

/// An install's top-level folders, the `dod*` ones first, each group by name.
fn install_folders(install: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(install) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort_by_key(|d| {
        let name = d
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        (!name.starts_with("dod"), name)
    });
    dirs
}

fn file_named(dir: &Path, lower_name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let is_file = e.file_type().is_ok_and(|t| t.is_file());
        let same = e.file_name().to_string_lossy().to_ascii_lowercase() == lower_name;
        (is_file && same).then(|| e.path())
    })
}

/// Puts the WAD `name` into `addon_dir`: from the mirror, else copied from
/// an install in `sources`. Writes `<addon_dir>\<name>` (through a `.part`
/// file beside it) and nothing else; a file by that name already there is
/// left as it is. Tells `on_step` about every chunk. A mirror that sends
/// nothing for `control.stall` counts as failing; a cancel stops it without
/// trying the other installs.
pub fn fetch_wad(
    name: &str,
    addon_dir: &Path,
    sources: &WadSources,
    control: Control<'_>,
    on_step: &mut dyn FnMut(WadStep),
) -> Result<WadOutcome, FetchWadError> {
    let url = wad_url(&sources.mirror, name)?;
    fetch_wad_from(url, name, addon_dir, &sources.installs, control, on_step)
}

/// [`fetch_wad`] once the mirror's `url` for `name` is known, so the tests
/// can point it at a local plain-http mirror that `wad_url` would refuse.
fn fetch_wad_from(
    url: String,
    name: &str,
    addon_dir: &Path,
    installs: &[PathBuf],
    control: Control<'_>,
    on_step: &mut dyn FnMut(WadStep),
) -> Result<WadOutcome, FetchWadError> {
    if wads_in(&[addon_dir.to_path_buf()]).contains(&name.to_ascii_lowercase()) {
        return Ok(WadOutcome {
            name: name.to_string(),
            installed: addon_dir.join(name),
            source: WadSource::AlreadyThere,
            bytes: 0,
        });
    }
    // A reply that isn't a WAD (a captive portal's or an ISP's page sent as
    // a 200) counts as the mirror failing, so another install's copy is
    // still tried (#1594 review).
    let from_mirror = download(&url, control, on_step).and_then(|body| {
        if is_wad(&body) {
            Ok(body)
        } else {
            Err(DownloadError::Failed(msg::mirror_not_a_wad(&url)))
        }
    });
    let (body, source) = match from_mirror {
        Ok(body) => (body, WadSource::Mirror(url)),
        Err(DownloadError::Cancelled) => return Err(FetchWadError::Cancelled),
        Err(mirror_error) => {
            let mirror_error = mirror_error.to_string();
            log_markdown(&msg::mirror_failed(name, &mirror_error));
            let Some(found) = find_wad_on_pc(name, installs) else {
                return Err(FetchWadError::NotFound {
                    name: name.to_string(),
                    mirror: mirror_error,
                });
            };
            (copy_counted(&found, on_step)?, WadSource::Copy(found))
        }
    };
    if !is_wad(&body) {
        return Err(FetchWadError::NotAWad {
            from: source_text(&source),
        });
    }
    if (control.is_cancelled)() {
        return Err(FetchWadError::Cancelled);
    }
    let installed = install(addon_dir, name, &body)?;
    Ok(WadOutcome {
        name: name.to_string(),
        installed,
        source,
        bytes: body.len() as u64,
    })
}

/// Whether `bytes` are a whole WAD as far as its header says: a header the
/// engine reads as a WAD, and the lump directory it points at inside the
/// bytes. A download cut short with no Content-Length to catch it ends
/// before its directory, which sits at the end of the file.
pub fn is_wad(bytes: &[u8]) -> bool {
    if !WAD_MAGICS.iter().any(|m| bytes.starts_with(*m)) {
        return false;
    }
    let field = |at: usize| dod::le::i32_at(bytes, at);
    let (Some(lumps), Some(directory)) = (field(4), field(8)) else {
        return false;
    };
    let (Ok(lumps), Ok(directory)) = (u64::try_from(lumps), u64::try_from(directory)) else {
        return false;
    };
    directory >= WAD_HEADER_BYTES && directory + lumps * WAD_LUMP_BYTES <= bytes.len() as u64
}

fn source_text(source: &WadSource) -> String {
    match source {
        WadSource::Mirror(url) => url.clone(),
        WadSource::Copy(path) => path.display().to_string(),
        WadSource::AlreadyThere => String::new(),
    }
}

fn download(
    url: &str,
    control: Control<'_>,
    on_step: &mut dyn FnMut(WadStep),
) -> Result<Vec<u8>, DownloadError> {
    crate::utils::download::download(url, MAX_WAD_BYTES, control, &mut |chunk, total| {
        on_step(WadStep::Downloaded { chunk, total })
    })
}

fn copy_counted(from: &Path, on_step: &mut dyn FnMut(WadStep)) -> Result<Vec<u8>, FetchWadError> {
    let read_error = |e: std::io::Error| FetchWadError::Read {
        path: from.to_path_buf(),
        error: e.to_string(),
    };
    let file = std::fs::File::open(from).map_err(read_error)?;
    let total = file.metadata().ok().map(|m| m.len());
    read_counted(file.take(MAX_WAD_BYTES), total, &mut |chunk| {
        on_step(WadStep::Copied { chunk, total })
    })
    .map_err(read_error)
}

/// Reads `reader` to the end, telling `on_chunk` each chunk's size.
fn read_counted(
    mut reader: impl Read,
    total: Option<u64>,
    on_chunk: &mut dyn FnMut(u64),
) -> std::io::Result<Vec<u8>> {
    let mut body = Vec::with_capacity(total.unwrap_or(0).min(MAX_WAD_BYTES) as usize);
    let mut buf = vec![0u8; CHUNK_BYTES];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => return Ok(body),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        body.extend_from_slice(&buf[..n]);
        on_chunk(n as u64);
    }
}

/// Writes `body` to `<addon_dir>\<name>` through a `.part` file beside it,
/// so a crash midway never leaves a half WAD the engine would stop on.
fn install(addon_dir: &Path, name: &str, body: &[u8]) -> Result<PathBuf, FetchWadError> {
    let target = addon_dir.join(name);
    let part = addon_dir.join(format!("{name}{PART_SUFFIX}"));
    let failed = |path: &Path, e: std::io::Error| FetchWadError::Write {
        path: path.to_path_buf(),
        error: e.to_string(),
    };
    std::fs::create_dir_all(addon_dir).map_err(|e| failed(addon_dir, e))?;
    let written = std::fs::File::create(&part)
        .and_then(|mut file| file.write_all(body).and_then(|_| file.sync_all()));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(failed(&part, e));
    }
    std::fs::rename(&part, &target).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        failed(&target, e)
    })?;
    Ok(target)
}

/// [`fetch_wad`] for each of `names` in turn, into `addon_dir`, logging the
/// start, each WAD's outcome and the end with how long it took.
/// `on_step(index, step)` hears each WAD's chunks (`index` from 0). Once
/// `control` is cancelled, the WAD in hand and every later one answer
/// [`FetchWadError::Cancelled`].
pub fn fetch_wads(
    names: &[String],
    addon_dir: &Path,
    sources: &WadSources,
    control: Control<'_>,
    on_step: &mut dyn FnMut(usize, WadStep),
) -> Vec<Result<WadOutcome, FetchWadError>> {
    let started = Instant::now();
    log_markdown(&msg::getting(names.len(), addon_dir.display()));
    let results: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let result = if (control.is_cancelled)() {
                Err(FetchWadError::Cancelled)
            } else {
                fetch_wad(name, addon_dir, sources, control, &mut |step| {
                    on_step(index, step)
                })
            };
            match &result {
                Ok(outcome) => log_markdown(&msg::got(
                    name,
                    &source_text(&outcome.source),
                    outcome.installed.display(),
                    outcome.bytes,
                )),
                Err(e) => log_markdown(&msg::failed(name, e)),
            }
            result
        })
        .collect();
    let ok = results.iter().filter(|r| r.is_ok()).count();
    if results
        .iter()
        .any(|r| matches!(r, Err(FetchWadError::Cancelled)))
    {
        log_markdown(msg::CANCELLED);
    }
    log_markdown(&msg::got_all(
        ok,
        names.len(),
        started.elapsed().as_millis(),
    ));
    results
}

#[cfg(test)]
#[path = "wad_fetch_tests.rs"]
mod tests;
