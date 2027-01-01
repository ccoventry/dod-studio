//! How many video frames a rendered file holds, read from its container's
//! own index rather than from FFmpeg's `-progress` output (#1451): FFmpeg
//! 6.1 and 7.0 print `frame=` only for filtered streams, so a stream-copy
//! join reports none there. A segmented render checks each segment and the
//! joined clip by it.
//!
//! A MOV's count is its video track's sample count (`moov/trak/mdia/minf/
//! stbl/stsz`, the track whose `hdlr` says `vide`); an AVI's is its video
//! stream header's length (`scanner::avi_video_frames`). Only headers are
//! read: the walk seeks past `mdat`.
//!
//! An OBS take's render is compared with it in seconds ([`TrackLengths`],
//! `mdia/mdhd`): FFmpeg repeats the frames OBS dropped, so the two hold
//! different numbers of frames.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::hlcr::clip_id::mov_tags::{Atom, atom_at, find_child};

/// Tracks looked at in one `moov` before giving up.
const MAX_TRACKS: usize = 64;

/// The video frames in `file`, written as `file_ext`'s container (`.avi`,
/// else a MOV), or `None` when its header can't be read.
pub(super) fn count_frames(file: &Path, file_ext: &str) -> Option<usize> {
    if file_ext.eq_ignore_ascii_case(".avi") {
        return crate::hlcr::scanner::avi_video_frames(file);
    }
    let mut reader = BufReader::new(File::open(file).ok()?);
    mov_video_frames(&mut reader).ok().flatten()
}

/// How long the tracks of a MOV or MP4 are, as its header says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TrackLengths {
    /// The first video track's frames.
    pub(super) frames: usize,
    pub(super) picture_secs: f64,
    /// The shortest sound track's length; `None` for a file with no sound.
    pub(super) sound_secs: Option<f64>,
}

/// The [`TrackLengths`] of the MOV or MP4 `file`, or `None` when its header
/// can't be read or doesn't say: a fragmented one keeps its lengths in its
/// fragments, and its header has zeros.
pub(super) fn track_lengths(file: &Path) -> Option<TrackLengths> {
    let mut reader = BufReader::new(File::open(file).ok()?);
    mov_track_lengths(&mut reader).ok().flatten()
}

/// How long the picture in `file` is, in seconds, by an AVI's or a MOV's or
/// MP4's header; `None` when it doesn't say.
pub(super) fn picture_secs(file: &Path) -> Option<f64> {
    if file
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("avi"))
    {
        let frames = crate::hlcr::scanner::avi_video_frames(file)?;
        let (rate, scale) = crate::hlcr::scanner::avi_frame_rate(file)?;
        return Some(frames as f64 * f64::from(scale) / f64::from(rate));
    }
    track_lengths(file).map(|lengths| lengths.picture_secs)
}

/// The sample count of the first video track in a MOV.
fn mov_video_frames<R: Read + Seek>(reader: &mut R) -> io::Result<Option<usize>> {
    for trak in tracks(reader)? {
        if let Some(frames) = video_track_frames(reader, trak)? {
            return Ok(Some(frames));
        }
    }
    Ok(None)
}

/// The `trak` atoms of a MOV, in its order; none for a file with no `moov`.
fn tracks<R: Read + Seek>(reader: &mut R) -> io::Result<Vec<Atom>> {
    let file_end = reader.seek(SeekFrom::End(0))?;
    let Some(moov) = find_child(reader, 0, file_end, b"moov")? else {
        return Ok(Vec::new());
    };
    let mut tracks = Vec::new();
    let mut pos = moov.body;
    for _ in 0..MAX_TRACKS {
        let Some(atom) = atom_at(reader, pos, moov.end)? else {
            break;
        };
        pos = atom.end;
        if &atom.kind == b"trak" {
            tracks.push(atom);
        }
    }
    Ok(tracks)
}

fn mov_track_lengths<R: Read + Seek>(reader: &mut R) -> io::Result<Option<TrackLengths>> {
    let mut picture = None;
    let mut sound_secs: Option<f64> = None;
    for trak in tracks(reader)? {
        let Some(secs) = track_secs(reader, trak)? else {
            continue;
        };
        if let Some(frames) = video_track_frames(reader, trak)? {
            picture = picture.or(Some((frames, secs)));
        } else if track_handler(reader, trak)? == Some(*b"soun") {
            sound_secs = Some(sound_secs.map_or(secs, |shortest| shortest.min(secs)));
        }
    }
    Ok(picture
        .filter(|&(frames, secs)| frames > 0 && secs > 0.0)
        .map(|(frames, picture_secs)| TrackLengths {
            frames,
            picture_secs,
            sound_secs,
        }))
}

/// What a `trak` holds, by its `hdlr`: `vide`, `soun`, ...
fn track_handler<R: Read + Seek>(reader: &mut R, trak: Atom) -> io::Result<Option<[u8; 4]>> {
    let Some(mdia) = find_child(reader, trak.body, trak.end, b"mdia")? else {
        return Ok(None);
    };
    let Some(hdlr) = find_child(reader, mdia.body, mdia.end, b"hdlr")? else {
        return Ok(None);
    };
    // Version and flags, then pre_defined, then the handler type.
    Ok(read_u32_at(reader, hdlr, 8)?.map(u32::to_be_bytes))
}

/// A `trak`'s length in seconds by its `mdhd`: its duration over its time
/// scale, in 8 bytes instead of 4 in a version 1 atom, as are the two dates
/// before them.
fn track_secs<R: Read + Seek>(reader: &mut R, trak: Atom) -> io::Result<Option<f64>> {
    let Some(mdia) = find_child(reader, trak.body, trak.end, b"mdia")? else {
        return Ok(None);
    };
    let Some(mdhd) = find_child(reader, mdia.body, mdia.end, b"mdhd")? else {
        return Ok(None);
    };
    let is_long = read_u32_at(reader, mdhd, 0)?.is_some_and(|flags| flags >> 24 == 1);
    let scale_at = if is_long { 20 } else { 12 };
    let scale = read_u32_at(reader, mdhd, scale_at)?.filter(|&scale| scale > 0);
    let first = read_u32_at(reader, mdhd, scale_at + 4)?;
    let duration = match (is_long, first) {
        (true, Some(high)) => read_u32_at(reader, mdhd, scale_at + 8)?
            .map(|low| (u64::from(high) << 32) | u64::from(low)),
        (_, first) => first.map(u64::from),
    };
    Ok(scale
        .zip(duration)
        .map(|(scale, duration)| duration as f64 / f64::from(scale)))
}

/// A `trak`'s sample count when it is a video track.
fn video_track_frames<R: Read + Seek>(reader: &mut R, trak: Atom) -> io::Result<Option<usize>> {
    let Some(mdia) = find_child(reader, trak.body, trak.end, b"mdia")? else {
        return Ok(None);
    };
    if track_handler(reader, trak)? != Some(*b"vide") {
        return Ok(None);
    }
    let mut parent = mdia;
    for kind in [b"minf", b"stbl", b"stsz"] {
        match find_child(reader, parent.body, parent.end, kind)? {
            Some(child) => parent = child,
            None => return Ok(None),
        }
    }
    // Version and flags, then sample_size, then sample_count.
    Ok(read_u32_at(reader, parent, 8)?.map(|count| count as usize))
}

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

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Cursor;

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    /// A track of handler `handler` with `samples` samples.
    fn track(handler: &[u8; 4], samples: u32) -> Vec<u8> {
        track_lasting(handler, samples, &[0u8; 24])
    }

    /// [`track`] with its `mdhd` atom's body.
    fn track_lasting(handler: &[u8; 4], samples: u32, mdhd: &[u8]) -> Vec<u8> {
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(handler);
        hdlr.extend_from_slice(&[0u8; 12]);
        let mut stsz = vec![0u8; 8];
        stsz.extend_from_slice(&samples.to_be_bytes());
        let stbl = atom(b"stbl", &atom(b"stsz", &stsz));
        let minf = atom(b"minf", &stbl);
        let mut mdia = atom(b"mdhd", mdhd);
        mdia.extend(atom(b"hdlr", &hdlr));
        mdia.extend(minf);
        atom(b"trak", &atom(b"mdia", &mdia))
    }

    /// An `mdhd` body: `duration` over `scale`, as a version 0 or 1 atom.
    fn mdhd(version: u8, scale: u32, duration: u32) -> Vec<u8> {
        let dates = if version == 1 { 16 } else { 8 };
        let mut body = vec![version, 0, 0, 0];
        body.resize(4 + dates, 9);
        body.extend_from_slice(&scale.to_be_bytes());
        if version == 1 {
            body.extend_from_slice(&[0u8; 4]);
        }
        body.extend_from_slice(&duration.to_be_bytes());
        body.extend_from_slice(&[0u8; 4]);
        body
    }

    /// An MP4 as OBS writes one: `frames` pictures at 60 fps with `sound_secs`
    /// of sound. For `stops_short`'s tests too.
    pub(in crate::hlcr::renderer) fn obs_mp4(frames: u32, sound_secs: u32) -> Vec<u8> {
        mov(&[
            track_lasting(b"vide", frames, &mdhd(0, 60, frames)),
            track_lasting(b"soun", 7, &mdhd(1, 48000, sound_secs * 48000)),
        ])
    }

    /// Laid out as FFmpeg writes a MOV: ftyp, mdat, then moov, its sound
    /// track first here so the walk has to pass it.
    fn mov(tracks: &[Vec<u8>]) -> Vec<u8> {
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
        mov_video_frames(&mut Cursor::new(file)).ok().flatten()
    }

    #[test]
    fn a_movs_frames_are_its_video_tracks_sample_count() {
        let file = mov(&[track(b"soun", 22050), track(b"vide", 1000)]);
        assert_eq!(frames_of(file), Some(1000));
    }

    #[test]
    fn a_mov_without_a_video_track_or_moov_has_no_count() {
        assert_eq!(frames_of(mov(&[track(b"soun", 5)])), None);
        assert_eq!(frames_of(atom(b"mdat", &[0u8; 32])), None);
        // A zero-filled file, like a damaged segment.
        assert_eq!(frames_of(vec![0u8; 4096]), None);
    }

    fn lengths_of(file: Vec<u8>) -> Option<TrackLengths> {
        mov_track_lengths(&mut Cursor::new(file)).ok().flatten()
    }

    #[test]
    fn a_movs_length_is_its_tracks_own_durations() {
        assert_eq!(
            lengths_of(obs_mp4(600, 9)),
            Some(TrackLengths {
                frames: 600,
                picture_secs: 10.0,
                sound_secs: Some(9.0),
            })
        );
        // The shortest of several sound tracks; none at all.
        let video = track_lasting(b"vide", 60, &mdhd(1, 30, 60));
        let sound = |secs| track_lasting(b"soun", 7, &mdhd(0, 1, secs));
        let sounds = |file| lengths_of(file).map(|l| (l.picture_secs, l.sound_secs));
        assert_eq!(
            sounds(mov(&[sound(3), video.clone(), sound(1)])),
            Some((2.0, Some(1.0)))
        );
        assert_eq!(sounds(mov(&[video])), Some((2.0, None)));
    }

    /// A fragmented MP4's header has zeros, and a damaged one no scale.
    #[test]
    fn a_mov_whose_header_has_no_length_says_none() {
        assert_eq!(lengths_of(mov(&[track(b"vide", 0)])), None);
        assert_eq!(lengths_of(mov(&[track(b"vide", 100)])), None);
        let no_length = track_lasting(b"vide", 100, &mdhd(0, 60, 0));
        assert_eq!(lengths_of(mov(&[no_length])), None);
        assert_eq!(lengths_of(atom(b"mdat", &[0u8; 32])), None);
    }

    #[test]
    fn a_truncated_mov_reads_as_no_count_without_panicking() {
        let file = mov(&[track(b"vide", 1000)]);
        for cut in [file.len() - 1, file.len() / 2, 9] {
            assert_eq!(frames_of(file[..cut].to_vec()), None, "cut at {cut}");
        }
    }
}
