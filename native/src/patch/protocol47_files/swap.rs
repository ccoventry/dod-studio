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
//! 2. the caller records what is about to move (`record`), so a step cut
//!    short is always on record for `recover`;
//! 3. the original is moved to its `_p47` name;
//! 4. the part file is moved to the original's name; when that fails, the
//!    original is moved back.
//!
//! Both moves refuse to replace a file (`sys::file_move`). A demo whose
//! converted twin already sits beside it (found by its contents, `find`;
//! `dod-studio-cli convert-47`'s `<stem>_p48.dem` is the usual one) is
//! adopted instead of written again, once its bytes are checked to be
//! exactly the conversion: the twin takes the original's name, and Undo
//! gives it its own name back. A twin in another folder is never moved.
//!
//! Undo checks both files first: the converted demo must still be what
//! Studio placed (size and hash), and the kept file must be the original
//! (converting it gives exactly those bytes). It records the move, moves the
//! converted demo aside, moves the original back, then removes the converted
//! one (or renames it to its twin name).

use std::fmt;
use std::path::{Path, PathBuf};

use hl_demo_auditor::ContentHashes;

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

/// Where the converted demo comes from: a part file Studio wrote, or a twin
/// that was already there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Studio's own part file, removed when the conversion fails.
    Part(PathBuf),
    /// The user's file holding exactly the conversion; never removed.
    Twin(PathBuf),
}

impl Source {
    fn path(&self) -> &Path {
        match self {
            Self::Part(p) | Self::Twin(p) => p,
        }
    }
}

/// What a conversion is about to move, handed to the caller to record
/// before the first rename.
#[derive(Debug, Clone, Copy)]
pub struct Intent<'a> {
    pub kept: &'a Path,
    pub source: &'a Source,
    pub size_bytes: u64,
    pub hash: &'a str,
}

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
    /// The Duplicates audit's hashes of both files, from the bytes already
    /// read, so nothing is read again to remember them.
    pub original_hashes: ContentHashes,
    pub converted_hashes: ContentHashes,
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
    /// What was about to move could not be recorded, so nothing moved: a
    /// conversion with no record could not be undone.
    Record(std::io::Error),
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
            Self::Record(e) => f.write_str(&m::swap_not_recorded(e)),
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
/// `record` is called with what is about to move before each attempt at the
/// first rename (again with the next `_p47` name when one is taken in
/// between); when it fails nothing moves.
///
/// # Errors
/// [`SwapError`]: the demo was skipped and, but for an unrestored
/// [`SwapError::PlaceConverted`], is as it was.
pub fn convert_and_swap(
    path: &Path,
    twin: Option<&Path>,
    record: &mut dyn FnMut(Intent<'_>) -> std::io::Result<()>,
) -> Result<Swapped, SwapError> {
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
    let source = match twin
        .filter(|t| t.parent() == path.parent() && *t != path)
        .and_then(|t| adoptable(t, &converted))
    {
        Some(twin) => Source::Twin(twin),
        None => Source::Part(write_checked_copy(
            path,
            &original,
            &converted,
            server_infos,
            &meta,
        )?),
    };
    let hash = hash_text(&converted);
    let size_bytes = converted.len() as u64;
    let kept = keep_and_place(path, &source, size_bytes, &hash, record)?;
    Ok(Swapped {
        path: path.to_path_buf(),
        kept,
        server_infos,
        adopted_twin: match source {
            Source::Twin(t) => Some(t),
            Source::Part(_) => None,
        },
        size_bytes,
        hash,
        original_hashes: hashes_of(&original),
        converted_hashes: hashes_of(&converted),
    })
}

/// Steps 2 to 4: records the move, keeps the original under the first free
/// `_p47` name, and puts the converted demo at `source` under `path`. The
/// part file is removed on every failure that leaves the original in place.
fn keep_and_place(
    path: &Path,
    source: &Source,
    size_bytes: u64,
    hash: &str,
    record: &mut dyn FnMut(Intent<'_>) -> std::io::Result<()>,
) -> Result<PathBuf, SwapError> {
    for n in 1..=NAME_TRIES {
        let Some(kept) = kept_name(path, n) else {
            break;
        };
        if kept.exists() {
            continue;
        }
        if let Err(e) = record(Intent {
            kept: &kept,
            source,
            size_bytes,
            hash,
        }) {
            discard_copy(source);
            return Err(SwapError::Record(e));
        }
        match move_no_replace(path, &kept) {
            Ok(()) => {
                place_converted(source, path, &kept)?;
                return Ok(kept);
            }
            // Taken between the check and the move: the next name.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                discard_copy(source);
                return Err(SwapError::KeepOriginal(e));
            }
        }
    }
    discard_copy(source);
    Err(SwapError::NoFreeName)
}

/// Step 4: moves the converted demo at `source` to `path`, the original's
/// name; when that fails, moves the original back from `kept` and removes
/// the part file (an adopted twin stays where it is).
fn place_converted(source: &Source, path: &Path, kept: &Path) -> Result<(), SwapError> {
    let Err(source_err) = move_no_replace(source.path(), path) else {
        return Ok(());
    };
    let restored = move_no_replace(kept, path).is_ok();
    if restored {
        discard_copy(source);
    }
    Err(SwapError::PlaceConverted {
        source: source_err,
        restored,
        kept: kept.to_path_buf(),
    })
}

/// Removes the part file a failed conversion wrote; an adopted twin is the
/// user's and stays.
fn discard_copy(source: &Source) {
    if let Source::Part(part) = source {
        // Our own part file, made a moment ago.
        let _ = std::fs::remove_file(part);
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
    let part = Source::Part(part);
    if let Err(e) = written {
        discard_copy(&part);
        return Err(SwapError::WriteCopy(e));
    }
    let read_back = std::fs::read(part.path()).map_err(|e| {
        discard_copy(&part);
        SwapError::WriteCopy(e)
    })?;
    if !read_back_matches(original, converted, &read_back, server_infos) {
        discard_copy(&part);
        return Err(SwapError::CopyNotAsWritten);
    }
    Ok(part.path().to_path_buf())
}

/// Whether the part file's bytes `read_back` are what was written,
/// `converted`, and that is `original` with only the protocol changed.
fn read_back_matches(
    original: &[u8],
    converted: &[u8],
    read_back: &[u8],
    server_infos: usize,
) -> bool {
    read_back == converted && is_converted_from(original, read_back, server_infos)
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
pub(super) fn check_not_in_use(path: &Path) -> Result<(), SwapError> {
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

/// The Duplicates audit's hashes of `bytes`, as it finds them in a file.
fn hashes_of(bytes: &[u8]) -> ContentHashes {
    let mut reader = bytes;
    hl_demo_auditor::archive::hashes_from_reader(&mut reader, bytes.len() as u64)
        // Reading from memory never fails.
        .unwrap_or(ContentHashes {
            size: bytes.len() as u64,
            head: 0,
            tail: 0,
            full: 0,
        })
}

/// Whether `bytes` are the converted demo Studio placed: `size_bytes` long
/// with FNV-1a `hash`.
pub fn is_placed(bytes: &[u8], size_bytes: u64, hash: &str) -> bool {
    bytes.len() as u64 == size_bytes && hash_text(bytes) == hash
}

/// Whether `bytes` are the original of the converted demo Studio placed:
/// a protocol-47 demo that converting gives exactly those bytes. A file put
/// at the `_p47` name since (another recording, an edited copy) is not.
pub fn is_original_of(bytes: &[u8], size_bytes: u64, hash: &str) -> bool {
    if !is_protocol_47(bytes) {
        return false;
    }
    let mut converted = bytes.to_vec();
    convert_in_place(&mut converted).is_ok() && is_placed(&converted, size_bytes, hash)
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

/// Why an Undo of one demo was refused.
#[derive(Debug)]
pub enum UndoError {
    /// The demo's files are away (`record::is_away`: the folder or drive not
    /// there, another volume at its letter): nothing can be told about them,
    /// so it is tried again later. The caller checks this before
    /// [`undo_swap`], which needs the files there.
    Away(super::record::Away),
    /// The kept original is no longer at its `_p47` name.
    KeptGone,
    /// The file at the `_p47` name is not the original any more.
    KeptChanged,
    /// The converted demo is not what Studio placed: someone changed it.
    ConvertedChanged,
    /// Another program has one of them open.
    InUse,
    /// The adopted twin's old name is taken by another file.
    TwinNameTaken,
    /// What was about to move could not be recorded, so nothing moved.
    Record(std::io::Error),
    /// A file could not be read or moved; nothing changed.
    Io(std::io::Error),
    /// The original could not come back and the converted demo could not
    /// return to its name either: it is at its moved-aside name, on record,
    /// for `recover` to finish.
    HalfDone(std::io::Error),
}

impl UndoError {
    /// Whether the files are no longer what the record says, so it can
    /// never apply again. The rest (a file in use, a folder away) may pass
    /// later.
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Self::ConvertedChanged | Self::KeptGone | Self::KeptChanged
        )
    }
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use crate::messages::protocol47 as m;
        match self {
            Self::Away(why) => f.write_str(&m::undo_away(why)),
            Self::KeptGone => f.write_str(m::UNDO_KEPT_GONE),
            Self::KeptChanged => f.write_str(m::UNDO_KEPT_CHANGED),
            Self::ConvertedChanged => f.write_str(m::UNDO_CONVERTED_CHANGED),
            Self::InUse => f.write_str(m::SWAP_IN_USE),
            Self::TwinNameTaken => f.write_str(m::UNDO_TWIN_NAME_TAKEN),
            Self::Record(e) => f.write_str(&m::swap_not_recorded(e)),
            Self::Io(e) => f.write_str(&m::undo_io(e)),
            Self::HalfDone(e) => f.write_str(&m::undo_half_done(e)),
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

/// What an Undo did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Undone {
    /// A moved-aside converted demo it could not remove (Studio's own
    /// bytes; safe to delete).
    pub leftover: Option<PathBuf>,
    /// The Duplicates audit's hashes of each file now under a demo name
    /// (the original, and an adopted twin back under its own), from the
    /// bytes already read.
    pub hashes: Vec<(PathBuf, ContentHashes)>,
}

/// Puts the original back under its name (see the module doc). `record` is
/// called with where the converted demo is moved aside (`None` when nothing
/// is) before the first rename; when it fails nothing moves. The caller has
/// checked the files are not away ([`UndoError::Away`]): a missing kept
/// original here means it is gone.
///
/// # Errors
/// [`UndoError`]: refused; nothing changed but for [`UndoError::HalfDone`].
pub fn undo_swap(
    target: UndoTarget<'_>,
    record: &mut dyn FnMut(Option<&Path>) -> std::io::Result<()>,
) -> Result<Undone, UndoError> {
    let kept = match std::fs::read(target.kept) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(UndoError::KeptGone),
        Err(e) => return Err(UndoError::Io(e)),
    };
    if !is_original_of(&kept, target.size_bytes, target.hash) {
        return Err(UndoError::KeptChanged);
    }
    check_not_in_use(target.kept)?;
    let original_hashes = (target.path.to_path_buf(), hashes_of(&kept));
    drop(kept);
    if !target.path.exists() {
        // The converted demo was moved or deleted: only the original returns.
        record(None).map_err(UndoError::Record)?;
        move_no_replace(target.kept, target.path).map_err(UndoError::Io)?;
        return Ok(Undone {
            leftover: None,
            hashes: vec![original_hashes],
        });
    }
    check_not_in_use(target.path)?;
    let bytes = std::fs::read(target.path).map_err(UndoError::Io)?;
    if !is_placed(&bytes, target.size_bytes, target.hash) {
        return Err(UndoError::ConvertedChanged);
    }
    let converted_hashes = hashes_of(&bytes);
    drop(bytes);
    let aside = match target.twin {
        Some(twin) if twin.exists() => return Err(UndoError::TwinNameTaken),
        Some(twin) => twin.to_path_buf(),
        None => free_aside_name(target.path)?,
    };
    record(target.twin.is_none().then_some(aside.as_path())).map_err(UndoError::Record)?;
    move_no_replace(target.path, &aside).map_err(UndoError::Io)?;
    if let Err(e) = move_no_replace(target.kept, target.path) {
        // Put the converted demo back where it was: nothing changed then.
        if let Err(back) = move_no_replace(&aside, target.path) {
            crate::log_markdown(&crate::messages::protocol47::undo_put_back_failed(
                aside.display(),
                target.path.display(),
                back,
            ));
            return Err(UndoError::HalfDone(e));
        }
        return Err(UndoError::Io(e));
    }
    if target.twin.is_some() {
        return Ok(Undone {
            leftover: None,
            hashes: vec![original_hashes, (aside, converted_hashes)],
        });
    }
    // The bytes Studio wrote, checked above: removing them is cleanup.
    Ok(Undone {
        leftover: std::fs::remove_file(&aside).err().map(|_| aside),
        hashes: vec![original_hashes],
    })
}

/// The suffix of the name a converted demo is moved aside to during Undo:
/// `<path>.<pid>-<n>.undo.part`.
pub const ASIDE_SUFFIX: &str = ".undo.part";

/// The first free `<path>.<pid>-<n>.undo.part` name beside `path`.
fn free_aside_name(path: &Path) -> Result<PathBuf, UndoError> {
    (0..NAME_TRIES)
        .map(|n| {
            let mut name = path.as_os_str().to_owned();
            name.push(format!(".{}-{n}{ASIDE_SUFFIX}", std::process::id()));
            PathBuf::from(name)
        })
        .find(|aside| !aside.exists())
        .ok_or_else(|| UndoError::Io(std::io::ErrorKind::AlreadyExists.into()))
}

#[cfg(test)]
#[path = "swap_tests.rs"]
mod tests;
