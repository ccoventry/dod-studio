//! Reading a file back from the drive itself (#1331). Windows keeps what was
//! just written in memory, and a file opened the usual way is read from there:
//! a 1 GB copy on a SATA SSD that writes 385 MB/s read back at 2,650 MB/s
//! (2026-12-29), so a drive that wrote it badly would never show. Opened past
//! that memory it read at 460 MB/s, the drive's own speed.
//!
//! It proves what the drive gives back now. The drive has a memory of its own,
//! a network folder can answer from its server's, in a compressed folder
//! Windows may use its own all the same, and a synced cloud folder says
//! nothing of what was uploaded.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// What a read past Windows' memory must be a multiple of, in length and in
/// memory address: Windows addresses drives by 512 or 4096 bytes. One that
/// needs more is read the usual way.
const SECTOR: usize = 4096;

/// A buffer such a read accepts.
pub(crate) struct AlignedBuffer {
    bytes: Vec<u8>,
    start: usize,
    len: usize,
}

impl AlignedBuffer {
    /// `len` is rounded up to whole sectors.
    pub(crate) fn new(len: usize) -> Self {
        let len = len.next_multiple_of(SECTOR);
        let bytes = vec![0; len + SECTOR];
        // The heap block of a Vec that never grows stays where it is.
        let start = bytes.as_ptr().align_offset(SECTOR);
        Self { bytes, start, len }
    }

    pub(crate) fn as_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[self.start..self.start + self.len]
    }

    pub(crate) fn filled(&self, len: usize) -> &[u8] {
        &self.bytes[self.start..self.start + len]
    }
}

/// A file read from its drive, not from Windows' memory, into an
/// [`AlignedBuffer`]. A drive that can't be read so (some network and virtual
/// ones) is read the usual way.
pub(crate) struct DriveFile {
    file: File,
    is_past_memory: bool,
    /// The end came inside a sector: a read from there isn't a whole one.
    ended: bool,
}

impl DriveFile {
    /// `chunk` is the length of the reads to come.
    pub(crate) fn open(path: &Path, chunk: usize) -> io::Result<Self> {
        let direct = past_memory(path, chunk)?;
        Ok(Self {
            is_past_memory: direct.is_some(),
            file: direct.map_or_else(|| File::open(path), Ok)?,
            ended: false,
        })
    }

    /// Whether it is read from the drive, not from Windows' memory.
    pub(crate) fn is_past_memory(&self) -> bool {
        self.is_past_memory
    }

    pub(crate) fn len(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }
}

impl Read for DriveFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.ended {
            return Ok(0);
        }
        let read = self.file.read(buffer)?;
        self.ended = !read.is_multiple_of(SECTOR);
        Ok(read)
    }
}

/// `path` opened past Windows' memory; `None` when its drive can't be read so.
/// Any other failure of the read is the drive's, and what this looks for.
#[cfg(windows)]
fn past_memory(path: &Path, chunk: usize) -> io::Result<Option<File>> {
    use std::io::{Seek, SeekFrom};
    use std::os::windows::fs::OpenOptionsExt;

    use crate::sys::file_in_use::is_in_use;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(path);
    let mut file = match opened {
        Ok(file) => file,
        // Another program holds it for a moment: no word on the drive.
        Err(e) if is_in_use(&e) => return Err(e),
        Err(_) => return Ok(None),
    };
    // Some drives open it and then refuse the read, or refuse a long one.
    if let Err(e) = file.read(AlignedBuffer::new(chunk).as_mut()) {
        return if is_refused_way(&e) { Ok(None) } else { Err(e) };
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(Some(file))
}

/// Whether `error` says that a file can't be read this way, rather than that
/// reading it failed.
#[cfg(windows)]
fn is_refused_way(error: &io::Error) -> bool {
    const INVALID_FUNCTION: i32 = 1;
    const NOT_SUPPORTED: i32 = 50;
    const INVALID_PARAMETER: i32 = 87;
    matches!(
        error.raw_os_error(),
        Some(INVALID_FUNCTION | NOT_SUPPORTED | INVALID_PARAMETER)
    )
}

#[cfg(not(windows))]
fn past_memory(_: &Path, _: usize) -> io::Result<Option<File>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_file_of_any_length_reads_whole_from_the_drive() {
        let dir = Scratch::new("drive_read");
        for len in [0, 1, SECTOR - 1, SECTOR, SECTOR + 1, 3 * SECTOR + 7] {
            let path = dir.join(format!("{len}.dem"));
            let bytes: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            std::fs::write(&path, &bytes).unwrap();
            let mut file = DriveFile::open(&path, 2 * SECTOR).unwrap();
            assert_eq!(file.len().unwrap(), len as u64);
            let mut buffer = AlignedBuffer::new(2 * SECTOR);
            let mut read = Vec::new();
            loop {
                let n = file.read(buffer.as_mut()).unwrap();
                if n == 0 {
                    break;
                }
                read.extend_from_slice(buffer.filled(n));
            }
            assert_eq!(read, bytes, "{len} bytes");
        }
    }

    /// Not the fallback: on a Windows disk the read really goes past memory.
    #[cfg(windows)]
    #[test]
    fn a_disk_of_this_pc_is_read_past_memory() {
        let dir = Scratch::new("drive_read_past");
        let path = dir.join("a.dem");
        std::fs::write(&path, vec![7; SECTOR + 1]).unwrap();
        let mut file = DriveFile::open(&path, 2 * SECTOR).unwrap();
        assert!(file.is_past_memory());
        // Such a file refuses a length that is no whole sector.
        let mut buffer = AlignedBuffer::new(2 * SECTOR);
        assert!(file.read(&mut buffer.as_mut()[..SECTOR - 1]).is_err());
        assert_eq!(file.read(buffer.as_mut()).unwrap(), SECTOR + 1);
    }

    /// A drive that fails must fail the copy, not have it read from memory.
    #[cfg(windows)]
    #[test]
    fn only_a_refusal_of_the_way_falls_back_to_memory() {
        let refused = |code| is_refused_way(&io::Error::from_raw_os_error(code));
        assert!([1, 50, 87].into_iter().all(refused));
        // A CRC error, an I/O error, a drive not ready, a network that is gone.
        assert!(![23, 1117, 21, 55].into_iter().any(refused));
    }

    #[test]
    fn the_buffer_starts_on_a_sector_and_holds_whole_ones() {
        let mut buffer = AlignedBuffer::new(SECTOR + 1);
        assert_eq!(buffer.as_mut().len(), 2 * SECTOR);
        assert_eq!(buffer.as_mut().as_ptr() as usize % SECTOR, 0);
    }
}
