//! Replaces a file whole, so a full disk or a crash mid-write can't leave a
//! damaged one: the text goes to a temp file beside it, reaches the disk, and
//! is then renamed over the target.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Tells temp files apart: two saves of one path can run at once.
static NEXT_TEMP: AtomicU32 = AtomicU32::new(0);

/// A temp name beside `path`, on its drive, so the rename can't turn into a copy.
fn temp_path(path: &Path) -> PathBuf {
    let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{number}.tmp", std::process::id()));
    path.with_file_name(name)
}

/// A read-only target refuses here, as a plain write does: the attribute is
/// the user's (#478), and a rename could otherwise go straight over it.
fn refuse_read_only(path: &Path) -> std::io::Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.permissions().readonly() => {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        }
        _ => Ok(()),
    }
}

fn write_temp(temp: &Path, contents: &str) -> std::io::Result<()> {
    let mut file = std::fs::File::create(temp)?;
    file.write_all(contents.as_bytes())?;
    // On the disk before the rename, or a crash could swap in an empty file.
    file.sync_all()
}

/// Writes `contents` to `path`, creating it or replacing it whole. On any
/// failure the file at `path` is as it was and the temp file is gone. A
/// read-only target is refused. Blocks on the disk, so call it off the main
/// thread.
pub fn replace(path: &Path, contents: &str) -> std::io::Result<()> {
    refuse_read_only(path)?;
    let temp = temp_path(path);
    let result = write_temp(&temp, contents).and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() {
        // Nothing more to say if this fails too: a stray .tmp harms nothing,
        // and the write's own error is the one to show.
        let _ = std::fs::remove_file(&temp);
    }
    result
}
