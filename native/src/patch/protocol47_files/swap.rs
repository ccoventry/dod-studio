//! Converting one protocol-47 demo in place, and putting it back (#1553).
//!
//! Converting keeps the original under `<stem>_p47.dem` and puts the
//! converted demo under the original's name, so projects, the game and other
//! people's tools keep the same path. The order is what makes no failure lose
//! or half-write a demo:
//!
//! 1. the converted bytes go to a new part file beside the demo, and are read
//!    back and checked (same size, protocol 48, only the protocol bytes
//!    changed);
//! 2. the original is moved to its `_p47` name;
//! 3. the part file is moved to the original's name; when that fails, the
//!    original is moved back.
//!
//! Both moves refuse to replace a file (`sys::file_move`). A demo whose
//! converted twin already sits beside it (found by its contents, `find`;
//! `dod-studio-cli convert-47`'s `<stem>_p48.dem` is the usual one) is
//! adopted instead of written again, once its bytes are checked to be
//! exactly the conversion: the twin takes the original's name, and Undo
//! gives it its own name back. A twin in another folder is never moved.
//!
//! Undo moves the converted demo aside, moves the original back, then removes
//! the converted one (or renames it to its twin name), and only while its
//! size and hash are still what Studio placed.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::patch::protocol47::{ConvertError, convert_in_place, is_protocol_47, new_part_file};
use crate::sys::file_move::move_no_replace;

/// What a kept original's name adds to the demo's: `<stem>_p47.dem`.
pub const KEPT_SUFFIX: &str = "_p47";
/// Names tried for a kept original or a moved-aside demo.
const NAME_TRIES: usize = 1000;
/// How much later than the original the converted demo's modified time is.
/// It keeps the recording's date in folder views and lists sorted by date,
/// and still differs, so every cache that checks a file's size and modified
/// time (the analyzer's, the Duplicates audit's) sees a new file.
const MODIFIED_LATER_BY: std::time::Duration = std::time::Duration::from_secs(1);
/// The byte each protocol field's change touches: 47 and 48 differ only in
/// the low byte of their little-endian `i32`.
const P47_LOW_BYTE: u8 = dem::protocol::NETWORK_PROTOCOL_47.to_le_bytes()[0];
const P48_LOW_BYTE: u8 = dem::protocol::NETWORK_PROTOCOL_48.to_le_bytes()[0];
/// Windows' "the file is being used by another process".
#[cfg(windows)]
const ERROR_SHARING_VIOLATION: i32 = 32;

/// A demo converted in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swapped {
    /// The demo's name, which the converted demo now has.
    pub path: PathBuf,
    /// Where the original now is.
    pub kept: PathBuf,
    /// Map loads converted.
    pub server_infos: usize,
    /// The twin adopted in place of writing the conversion.
    pub adopted_twin: Option<PathBuf>,
    pub size_bytes: u64,
    /// FNV-1a over the converted demo, 16 hex digits.
    pub hash: String,
}

/// Why a demo was not converted. Nothing changed on disk in any case except
/// [`SwapError::PlaceConverted`] with `restored: false`, which says where the
/// original is.
#[derive(Debug)]
pub enum SwapError {
    /// The file can't be read.
    Read(std::io::Error),
    /// Not a protocol-47 demo, or one with nothing to convert.
    Convert(ConvertError),
    /// The file is marked read-only.
    ReadOnly,
    /// Another program has it open (the game playing it).
    InUse,
    /// The converted copy could not be written beside it.
    WriteCopy(std::io::Error),
    /// The copy read back differs from what was written.
    CopyNotAsWritten,
    /// Every `_p47` name is taken.
    NoFreeName,
    /// The original could not be moved to its `_p47` name; nothing changed.
    KeepOriginal(std::io::Error),
    /// The converted demo could not take the original's name.
    PlaceConverted {
        source: std::io::Error,
        /// The original was moved back to its name.
        restored: bool,
        kept: PathBuf,
    },
}

impl fmt::Display for SwapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::messages::protocol47 as m;
        match self {
            Self::Read(e) => f.write_str(&m::swap_cannot_read(e)),
            Self::Convert(e) => e.fmt(f),
            Self::ReadOnly => f.write_str(m::SWAP_READ_ONLY),
            Self::InUse => f.write_str(m::SWAP_IN_USE),
            Self::WriteCopy(e) => f.write_str(&m::swap_cannot_write(e)),
            Self::CopyNotAsWritten => f.write_str(m::SWAP_COPY_NOT_AS_WRITTEN),
            Self::NoFreeName => f.write_str(m::SWAP_NO_FREE_NAME),
            Self::KeepOriginal(e) => f.write_str(&m::swap_cannot_keep(e)),
            Self::PlaceConverted {
                source,
                restored,
                kept,
            } => f.write_str(&m::swap_cannot_place(source, *restored, kept.display())),
        }
    }
}

impl std::error::Error for SwapError {}

/// Converts the protocol-47 demo at `path` in place (see the module doc),
/// adopting `twin` when it is beside it and holds exactly the conversion.
///
/// # Errors
/// [`SwapError`]: the demo was skipped and, but for an unrestored
/// [`SwapError::PlaceConverted`], is as it was.
pub fn convert_and_swap(path: &Path, twin: Option<&Path>) -> Result<Swapped, SwapError> {
    let meta = std::fs::metadata(path).map_err(SwapError::Read)?;
    if meta.permissions().readonly() {
        return Err(SwapError::ReadOnly);
    }
    check_not_in_use(path)?;
    let original = std::fs::read(path).map_err(SwapError::Read)?;
    let mut converted = original.clone();
    let server_infos = convert_in_place(&mut converted)
        .map_err(SwapError::Convert)?
        .server_infos;
    let twin = twin
        .filter(|t| t.parent() == path.parent() && *t != path)
        .and_then(|t| adoptable(t, &converted));
    let source = match &twin {
        Some(twin) => twin.clone(),
        None => write_checked_copy(path, &original, &converted, server_infos, &meta)?,
    };
    let kept = match keep_original(path) {
        Ok(kept) => kept,
        Err(e) => {
            discard_copy(&source, twin.is_some());
            return Err(e);
        }
    };
    place_converted(&source, path, &kept, twin.is_some())?;
    Ok(Swapped {
        path: path.to_path_buf(),
        kept,
        server_infos,
        adopted_twin: twin,
        size_bytes: converted.len() as u64,
        hash: hash_text(&converted),
    })
}

/// Step 3: moves the converted demo at `source` to `path`, the original's
/// name; when that fails, moves the original back from `kept` and removes
/// the part file (an adopted twin stays where it is).
fn place_converted(
    source: &Path,
    path: &Path,
    kept: &Path,
    is_twin: bool,
) -> Result<(), SwapError> {
    let Err(source_err) = move_no_replace(source, path) else {
        return Ok(());
    };
    let restored = move_no_replace(kept, path).is_ok();
    if restored {
        discard_copy(source, is_twin);
    }
    Err(SwapError::PlaceConverted {
        source: source_err,
        restored,
        kept: kept.to_path_buf(),
    })
}

/// Removes the part file a failed conversion wrote; an adopted twin is the
/// user's and stays.
fn discard_copy(source: &Path, is_twin: bool) {
    if !is_twin {
        // Our own part file, made a moment ago.
        let _ = std::fs::remove_file(source);
    }
}

/// `twin` when it holds exactly `converted` and may be moved (not read-only,
/// not open elsewhere).
fn adoptable(twin: &Path, converted: &[u8]) -> Option<PathBuf> {
    let meta = std::fs::metadata(twin).ok()?;
    if !meta.is_file() || meta.len() != converted.len() as u64 || meta.permissions().readonly() {
        return None;
    }
    if check_not_in_use(twin).is_err() {
        return None;
    }
    (std::fs::read(twin).ok()? == converted).then(|| twin.to_path_buf())
}

/// Writes `converted` to a new part file beside `path`, dated
/// [`MODIFIED_LATER_BY`] after the original, and checks it reads back as
/// [`is_converted_from`] `original`. Returns the part file; removes it on any
/// failure.
fn write_checked_copy(
    path: &Path,
    original: &[u8],
    converted: &[u8],
    server_infos: usize,
    meta: &std::fs::Metadata,
) -> Result<PathBuf, SwapError> {
    use std::io::Write;
    let (part, mut file) = new_part_file(path).map_err(SwapError::WriteCopy)?;
    let written = file
        .write_all(converted)
        .and_then(|()| match meta.modified() {
            Ok(t) => file.set_modified(t + MODIFIED_LATER_BY),
            // No modified time to follow: the file keeps today's.
            Err(_) => Ok(()),
        })
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        discard_copy(&part, false);
        return Err(SwapError::WriteCopy(e));
    }
    let read_back = std::fs::read(&part).map_err(|e| {
        discard_copy(&part, false);
        SwapError::WriteCopy(e)
    })?;
    if read_back != converted || !is_converted_from(original, &read_back, server_infos) {
        discard_copy(&part, false);
        return Err(SwapError::CopyNotAsWritten);
    }
    Ok(part)
}

/// Whether `converted` is `original` with exactly the protocol bytes changed:
/// the same length, protocol 48 in the header, and `1 + server_infos` bytes
/// that differ, each a 47 turned 48.
pub fn is_converted_from(original: &[u8], converted: &[u8], server_infos: usize) -> bool {
    if original.len() != converted.len() || is_protocol_47(converted) {
        return false;
    }
    let mut differ = 0;
    for (a, b) in original.iter().zip(converted) {
        if a != b {
            if (*a, *b) != (P47_LOW_BYTE, P48_LOW_BYTE) {
                return false;
            }
            differ += 1;
        }
    }
    crate::demo_split::header_protocol(converted) == Some(dem::protocol::NETWORK_PROTOCOL_48)
        && differ == 1 + server_infos
}

/// Moves the original at `path` to the first free [`kept_path`] name.
fn keep_original(path: &Path) -> Result<PathBuf, SwapError> {
    for n in 1..=NAME_TRIES {
        let Some(kept) = kept_name(path, n) else {
            break;
        };
        if kept.exists() {
            continue;
        }
        match move_no_replace(path, &kept) {
            Ok(()) => return Ok(kept),
            // Taken between the check and the move: the next name.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(SwapError::KeepOriginal(e)),
        }
    }
    Err(SwapError::NoFreeName)
}

/// The `n`th name an original of `path` can be kept under:
/// `<stem>_p47.dem`, then `<stem>_p47-2.dem` and so on.
pub fn kept_name(path: &Path, n: usize) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_string_lossy();
    let name = if n == 1 {
        format!("{stem}{KEPT_SUFFIX}.dem")
    } else {
        format!("{stem}{KEPT_SUFFIX}-{n}.dem")
    };
    Some(path.with_file_name(name))
}

/// The demo name a kept original's name was made from: `match_p47-2.dem`
/// gives `match.dem`. `None` for any other name.
pub fn partner_of_kept(kept: &Path) -> Option<PathBuf> {
    let stem = kept.file_stem()?.to_string_lossy().to_string();
    let base = match stem.rsplit_once(KEPT_SUFFIX) {
        Some((base, "")) => base,
        Some((base, n)) => {
            let digits = n.strip_prefix('-')?;
            if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            base
        }
        None => return None,
    };
    (!base.is_empty()).then(|| kept.with_file_name(format!("{base}.dem")))
}

/// Fails with [`SwapError::InUse`] while another program holds `path` open.
/// Opens it with no sharing for a moment: the game opens a demo it plays
/// without letting it be renamed, and a move half done is what this spares.
fn check_not_in_use(path: &Path) -> Result<(), SwapError> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
        {
            Ok(_) => Ok(()),
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Err(SwapError::InUse),
            Err(e) => Err(SwapError::Read(e)),
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::File::open(path).map(drop).map_err(SwapError::Read)
    }
}

/// FNV-1a over `bytes`, as 16 hex digits.
pub fn hash_text(bytes: &[u8]) -> String {
    format!("{:016x}", crate::utils::demo_hasher::fnv1a_hash(bytes))
}

/// What one Undo needs from the record.
#[derive(Debug, Clone, Copy)]
pub struct UndoTarget<'a> {
    pub path: &'a Path,
    pub kept: &'a Path,
    pub size_bytes: u64,
    pub hash: &'a str,
    pub twin: Option<&'a Path>,
}

/// Why an Undo of one demo was refused. Nothing changed in any case.
#[derive(Debug)]
pub enum UndoError {
    /// The kept original is no longer at its `_p47` name.
    KeptGone,
    /// The file at the `_p47` name is not a protocol-47 demo any more.
    KeptChanged,
    /// The converted demo is not what Studio placed: someone changed it.
    ConvertedChanged,
    /// Another program has one of them open.
    InUse,
    /// The adopted twin's old name is taken by another file.
    TwinNameTaken,
    /// A file could not be read or moved.
    Io(std::io::Error),
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::messages::protocol47 as m;
        match self {
            Self::KeptGone => f.write_str(m::UNDO_KEPT_GONE),
            Self::KeptChanged => f.write_str(m::UNDO_KEPT_CHANGED),
            Self::ConvertedChanged => f.write_str(m::UNDO_CONVERTED_CHANGED),
            Self::InUse => f.write_str(m::SWAP_IN_USE),
            Self::TwinNameTaken => f.write_str(m::UNDO_TWIN_NAME_TAKEN),
            Self::Io(e) => f.write_str(&m::undo_io(e)),
        }
    }
}

impl std::error::Error for UndoError {}

impl From<SwapError> for UndoError {
    fn from(e: SwapError) -> Self {
        match e {
            SwapError::InUse => Self::InUse,
            SwapError::Read(e) => Self::Io(e),
            other => Self::Io(std::io::Error::other(other.to_string())),
        }
    }
}

/// What an Undo left behind: a moved-aside converted demo it could not
/// remove (Studio's own bytes; safe to delete).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Undone {
    pub leftover: Option<PathBuf>,
}

/// Puts the original back under its name (see the module doc).
///
/// # Errors
/// [`UndoError`]: refused, nothing changed.
pub fn undo_swap(target: UndoTarget<'_>) -> Result<Undone, UndoError> {
    let mut head = [0u8; 16];
    match std::fs::File::open(target.kept) {
        Ok(mut f) => {
            use std::io::Read;
            f.read_exact(&mut head).map_err(UndoError::Io)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(UndoError::KeptGone),
        Err(e) => return Err(UndoError::Io(e)),
    }
    if !is_protocol_47(&head) {
        return Err(UndoError::KeptChanged);
    }
    check_not_in_use(target.kept)?;
    if !target.path.exists() {
        // The converted demo was moved or deleted: only the original returns.
        move_no_replace(target.kept, target.path).map_err(UndoError::Io)?;
        return Ok(Undone::default());
    }
    check_not_in_use(target.path)?;
    let bytes = std::fs::read(target.path).map_err(UndoError::Io)?;
    if bytes.len() as u64 != target.size_bytes || hash_text(&bytes) != target.hash {
        return Err(UndoError::ConvertedChanged);
    }
    drop(bytes);
    let aside = match target.twin {
        Some(twin) => {
            if twin.exists() {
                return Err(UndoError::TwinNameTaken);
            }
            move_no_replace(target.path, twin).map_err(UndoError::Io)?;
            twin.to_path_buf()
        }
        None => move_aside(target.path)?,
    };
    if let Err(e) = move_no_replace(target.kept, target.path) {
        // Put the converted demo back where it was: nothing changed then.
        if let Err(back) = move_no_replace(&aside, target.path) {
            crate::log_markdown(&crate::messages::protocol47::undo_put_back_failed(
                aside.display(),
                target.path.display(),
                back,
            ));
        }
        return Err(UndoError::Io(e));
    }
    if target.twin.is_some() {
        return Ok(Undone::default());
    }
    // The bytes Studio wrote, checked above: removing them is cleanup.
    Ok(Undone {
        leftover: std::fs::remove_file(&aside).err().map(|_| aside),
    })
}

/// Moves `path` to a new name beside it, `<path>.<pid>-<n>.undo.part`.
fn move_aside(path: &Path) -> Result<PathBuf, UndoError> {
    for n in 0..NAME_TRIES {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{}-{n}.undo.part", std::process::id()));
        let aside = PathBuf::from(name);
        match move_no_replace(path, &aside) {
            Ok(()) => return Ok(aside),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(UndoError::Io(e)),
        }
    }
    Err(UndoError::Io(std::io::ErrorKind::AlreadyExists.into()))
}

#[cfg(test)]
#[path = "swap_tests.rs"]
mod tests;
