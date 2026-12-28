//! A MOV's or MP4's frame count and picture size, read from its index
//! (`moov/trak/mdia/minf/stbl`: `stsz` and `stsd` of the track whose `hdlr`
//! says `vide`). Only headers are read: the walk seeks past `mdat`.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::hlcr::clip_id::mov_tags::{Atom, atom_at, find_child};

/// Tracks looked at in one `moov` before giving up.
const MAX_TRACKS: usize = 64;

/// What a MOV or MP4 says about its first video track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct VideoTrack {
    pub(super) frames: usize,
    /// `(0, 0)` when the track doesn't say.
    pub(super) size: (u32, u32),
}

/// The first video track of the MOV or MP4 at `path`, or `None` when its
/// header can't be read: no such track, or a file nothing finished writing
/// (FFmpeg writes the index last).
pub(super) fn video_track(path: &Path) -> Option<VideoTrack> {
    let mut reader = BufReader::new(File::open(path).ok()?);
    first_video_track(&mut reader).ok().flatten()
}

fn first_video_track<R: Read + Seek>(reader: &mut R) -> io::Result<Option<VideoTrack>> {
    let file_end = reader.seek(SeekFrom::End(0))?;
    let Some(moov) = find_child(reader, 0, file_end, b"moov")? else {
        return Ok(None);
    };
    let mut pos = moov.body;
    for _ in 0..MAX_TRACKS {
        let Some(atom) = atom_at(reader, pos, moov.end)? else {
            return Ok(None);
        };
        pos = atom.end;
        if &atom.kind != b"trak" {
            continue;
        }
        if let Some(track) = read_video_track(reader, atom)? {
            return Ok(Some(track));
        }
    }
    Ok(None)
}

/// A `trak`'s sample count and picture size when it is a video track.
fn read_video_track<R: Read + Seek>(reader: &mut R, trak: Atom) -> io::Result<Option<VideoTrack>> {
    let Some(mdia) = find_child(reader, trak.body, trak.end, b"mdia")? else {
        return Ok(None);
    };
    let Some(hdlr) = find_child(reader, mdia.body, mdia.end, b"hdlr")? else {
        return Ok(None);
    };
    // Version and flags, then pre_defined, then the handler type.
    if read_u32_at(reader, hdlr, 8)?.map(u32::to_be_bytes) != Some(*b"vide") {
        return Ok(None);
    }
    let mut stbl = mdia;
    for kind in [b"minf", b"stbl"] {
        match find_child(reader, stbl.body, stbl.end, kind)? {
            Some(child) => stbl = child,
            None => return Ok(None),
        }
    }
    let Some(stsz) = find_child(reader, stbl.body, stbl.end, b"stsz")? else {
        return Ok(None);
    };
    // Version and flags, then sample_size, then sample_count.
    let Some(frames) = read_u32_at(reader, stsz, 8)? else {
        return Ok(None);
    };
    let size = match find_child(reader, stbl.body, stbl.end, b"stsd")? {
        Some(stsd) => read_u32_at(reader, stsd, SIZE_IN_STSD)?,
        None => None,
    };
    Ok(Some(VideoTrack {
        frames: frames as usize,
        size: size.map_or((0, 0), |both| (both >> 16, both & 0xffff)),
    }))
}

/// Where the first sample entry's width and height, two bytes each, sit in an
/// `stsd`'s body: past its version, flags and entry count (8), the entry's own
/// size and format (8), its reserved bytes and data reference index (8), and
/// the visual entry's 16 bytes before them.
const SIZE_IN_STSD: u64 = 40;

/// The big-endian `u32` at `offset` into `atom`'s body, if it has one there.
fn read_u32_at<R: Read + Seek>(reader: &mut R, atom: Atom, offset: u64) -> io::Result<Option<u32>> {
    if atom.body + offset + 4 > atom.end {
        return Ok(None);
    }
    reader.seek(SeekFrom::Start(atom.body + offset))?;
    let mut bytes = [0u8; 4];
    reader.read_exact(&mut bytes)?;
    Ok(Some(u32::from_be_bytes(bytes)))
}

/// A finished recording of `frames` frames at 2560x1440, as an MP4's atoms.
#[cfg(test)]
pub(crate) fn test_video(frames: u32) -> Vec<u8> {
    tests::mov(&[tests::track(b"vide", frames)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    /// A track of handler `handler` with `samples` samples.
    pub(super) fn track(handler: &[u8; 4], samples: u32) -> Vec<u8> {
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(handler);
        hdlr.extend_from_slice(&[0u8; 12]);
        let mut stsz = vec![0u8; 8];
        stsz.extend_from_slice(&samples.to_be_bytes());
        let mut stsd = vec![0u8; SIZE_IN_STSD as usize];
        stsd.extend_from_slice(&2560u16.to_be_bytes());
        stsd.extend_from_slice(&1440u16.to_be_bytes());
        let mut tables = atom(b"stsd", &stsd);
        tables.extend(atom(b"stsz", &stsz));
        let stbl = atom(b"stbl", &tables);
        let minf = atom(b"minf", &stbl);
        let mut mdia = atom(b"mdhd", &[0u8; 24]);
        mdia.extend(atom(b"hdlr", &hdlr));
        mdia.extend(minf);
        atom(b"trak", &atom(b"mdia", &mdia))
    }

    /// Laid out as FFmpeg writes a MOV: ftyp, mdat, then moov, its sound
    /// track first here so the walk has to pass it.
    pub(super) fn mov(tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut file = atom(b"ftyp", b"qt  ");
        file.extend(atom(b"mdat", &[7u8; 64]));
        let mut moov = atom(b"mvhd", &[0u8; 100]);
        for t in tracks {
            moov.extend_from_slice(t);
        }
        file.extend(atom(b"moov", &moov));
        file
    }

    fn frames_of(file: Vec<u8>) -> Option<usize> {
        first_video_track(&mut Cursor::new(file))
            .ok()
            .flatten()
            .map(|track| track.frames)
    }

    #[test]
    fn a_movs_frames_are_its_video_tracks_sample_count() {
        let file = mov(&[track(b"soun", 22050), track(b"vide", 1000)]);
        assert_eq!(frames_of(file), Some(1000));
    }

    #[test]
    fn its_size_is_the_video_tracks_own() {
        let file = mov(&[track(b"soun", 22050), track(b"vide", 1000)]);
        let track = first_video_track(&mut Cursor::new(file)).unwrap().unwrap();
        assert_eq!(track.size, (2560, 1440));
    }

    #[test]
    fn a_mov_without_a_video_track_or_moov_has_no_count() {
        assert_eq!(frames_of(mov(&[track(b"soun", 5)])), None);
        assert_eq!(frames_of(atom(b"mdat", &[0u8; 32])), None);
        // A zero-filled file, like a damaged segment.
        assert_eq!(frames_of(vec![0u8; 4096]), None);
    }

    #[test]
    fn a_truncated_mov_reads_as_no_count_without_panicking() {
        let file = mov(&[track(b"vide", 1000)]);
        for cut in [file.len() - 1, file.len() / 2, 9] {
            assert_eq!(frames_of(file[..cut].to_vec()), None, "cut at {cut}");
        }
    }
}
