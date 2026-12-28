//! Whether an MKV, MP4 or MOV lists an audio track, read from its own track
//! list. Looking for the track's mark in the file's bytes instead finds it in
//! a silent MKV's picture data, where three bytes come up by chance, and
//! misses it in an MP4 whose track list lies far from both ends.
//!
//! Only headers are read, a few bytes each, and what lies between them is
//! skipped, so a recording of many gigabytes costs a few reads. `None`
//! everywhere means the file isn't laid out as expected (cut off, damaged,
//! another format), which says nothing about its sound.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// The most boxes or elements one file is walked for, so a damaged one can't
/// keep the scan busy. A fragmented hour-long recording has a few thousand,
/// after its track list.
const MOST_HEADERS: usize = 10_000;

/// A stretch of the file: a box's or an element's content.
#[derive(Clone, Copy)]
struct Span {
    from: u64,
    to: u64,
}

/// The file being walked, and how many headers may still be read.
struct Walk<'a> {
    file: &'a mut File,
    left: usize,
}

/// Whether `file`'s track list has an audio track, or `None` when it has none
/// that can be read. Leaves the file's position anywhere.
pub(super) fn lists_audio(file: &mut File) -> Option<bool> {
    let whole = Span {
        from: 0,
        to: file.metadata().ok()?.len(),
    };
    let mut walk = Walk {
        file,
        left: MOST_HEADERS,
    };
    let start: [u8; 8] = walk.read(whole, 0)?;
    if start.starts_with(&super::EBML_MAGIC) {
        walk.mkv_lists_audio(whole)
    } else if MP4_FIRST_BOXES.iter().any(|kind| start.ends_with(*kind)) {
        walk.mp4_lists_audio(whole)
    } else {
        None
    }
}

/// The boxes an MP4 or MOV can start with.
const MP4_FIRST_BOXES: [&[u8; 4]; 6] = [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"];

/// The Matroska element ids the walk looks for, as they are written.
mod mkv {
    pub(super) const SEGMENT: u32 = 0x1853_8067;
    pub(super) const TRACKS: u32 = 0x1654_AE6B;
    pub(super) const TRACK_ENTRY: u32 = 0xAE;
    pub(super) const TRACK_TYPE: u32 = 0x83;
    /// `TRACK_TYPE`'s value for sound.
    pub(super) const AUDIO: u8 = 2;
}

impl Walk<'_> {
    /// `N` bytes `at` bytes into `span`, or `None` when it ends before them.
    fn read<const N: usize>(&mut self, span: Span, at: u64) -> Option<[u8; N]> {
        let from = span.from.checked_add(at)?;
        if from.checked_add(N as u64)? > span.to {
            return None;
        }
        let mut bytes = [0; N];
        self.file.seek(SeekFrom::Start(from)).ok()?;
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Counts one more header, `None` once too many were read.
    fn count(&mut self) -> Option<()> {
        self.left = self.left.checked_sub(1)?;
        Some(())
    }

    /// The box at the start of `span`: its kind and content. One that says it
    /// is longer than `span` was cut off: `None`.
    fn mp4_box(&mut self, span: Span) -> Option<([u8; 4], Span)> {
        self.count()?;
        let [s0, s1, s2, s3, kind @ ..] = self.read::<8>(span, 0)?;
        let (header, size) = match u32::from_be_bytes([s0, s1, s2, s3]) {
            // To the end of the file.
            0 => (8, span.to - span.from),
            // Too big for four bytes: the size follows in eight.
            1 => (16, u64::from_be_bytes(self.read(span, 8)?)),
            size => (8, u64::from(size)),
        };
        let to = span.from.checked_add(size)?;
        let content = Span {
            from: span.from + header,
            to,
        };
        (size >= header && to <= span.to).then_some((kind, content))
    }

    /// The content of the first box of `kind` in `span`; `Some(None)` when
    /// its boxes are all read and none is.
    fn find_mp4_box(&mut self, mut span: Span, kind: &[u8; 4]) -> Option<Option<Span>> {
        while span.from < span.to {
            let (found, content) = self.mp4_box(span)?;
            if found == *kind {
                return Some(Some(content));
            }
            span.from = content.to;
        }
        Some(None)
    }

    /// The first `moov` lists the tracks, each a `trak` whose `mdia` names in
    /// its `hdlr` what it holds.
    fn mp4_lists_audio(&mut self, whole: Span) -> Option<bool> {
        let mut moov = self.find_mp4_box(whole, b"moov")??;
        let mut any = false;
        while let Some(trak) = self.find_mp4_box(moov, b"trak")? {
            let mdia = self.find_mp4_box(trak, b"mdia")??;
            let hdlr = self.find_mp4_box(mdia, b"hdlr")??;
            // After its version and flags, and four bytes of the older MOV's.
            if &self.read::<4>(hdlr, 8)? == b"soun" {
                return Some(true);
            }
            any = true;
            moov.from = trak.to;
        }
        any.then_some(false)
    }

    /// The Matroska number at `at` in `span`, of 1 to 8 bytes, the first of
    /// which says how many by its leading zeros: its length and value, with
    /// (`marked`, an id) or without (a size) that length's own bit.
    fn mkv_number(&mut self, span: Span, at: u64, marked: bool) -> Option<(u64, u64)> {
        let [first] = self.read::<1>(span, at)?;
        let len = u64::from(first.leading_zeros()) + 1;
        if len > 8 {
            return None;
        }
        let mut value = u64::from(first);
        if !marked {
            value &= (1 << (8 - len)) - 1;
        }
        for i in 1..len {
            let [byte] = self.read::<1>(span, at + i)?;
            value = (value << 8) | u64::from(byte);
        }
        Some((len, value))
    }

    /// The element at the start of `span`: its id and content. One of unknown
    /// size (a recording that was never closed) goes on to `span`'s end, and
    /// one that says it is longer than `span` does too: only its start is
    /// needed.
    fn mkv_element(&mut self, span: Span) -> Option<(u32, Span)> {
        self.count()?;
        let (id_len, id) = self.mkv_number(span, 0, true)?;
        let (size_len, size) = self.mkv_number(span, id_len, false)?;
        let from = span.from + id_len + size_len;
        let unknown = size == (1 << (7 * size_len)) - 1;
        let to = if unknown {
            span.to
        } else {
            from.saturating_add(size).min(span.to)
        };
        Some((u32::try_from(id).ok()?, Span { from, to }))
    }

    /// The content of the first `id` element in `span`; `Some(None)` when its
    /// elements are all read and none is.
    fn find_mkv_element(&mut self, mut span: Span, id: u32) -> Option<Option<Span>> {
        while span.from < span.to {
            let (found, content) = self.mkv_element(span)?;
            if found == id {
                return Some(Some(content));
            }
            span.from = content.to;
        }
        Some(None)
    }

    /// The segment's `Tracks` has a `TrackEntry` for each, with its type.
    fn mkv_lists_audio(&mut self, whole: Span) -> Option<bool> {
        let segment = self.find_mkv_element(whole, mkv::SEGMENT)??;
        let mut tracks = self.find_mkv_element(segment, mkv::TRACKS)??;
        let mut any = false;
        while let Some(track) = self.find_mkv_element(tracks, mkv::TRACK_ENTRY)? {
            let kind = self.find_mkv_element(track, mkv::TRACK_TYPE)??;
            // A number of any length up to 8 bytes; its last byte says it all.
            let last = kind.to.checked_sub(kind.from)?.checked_sub(1)?;
            if self.read(kind, last)? == [mkv::AUDIO] {
                return Some(true);
            }
            any = true;
            tracks.from = track.to;
        }
        any.then_some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// `bytes`, then `hole` bytes of nothing, then `after`, as a file.
    fn read(name: &str, bytes: &[u8], hole: u64, after: &[u8]) -> Option<bool> {
        use std::io::Write;
        let dir = Scratch::new(&format!("audio_track_{name}"));
        let path = dir.join("take.bin");
        let mut file = File::create(&path).unwrap();
        file.write_all(bytes).unwrap();
        file.seek(SeekFrom::Current(hole as i64)).unwrap();
        file.write_all(after).unwrap();
        drop(file);
        lists_audio(&mut File::open(&path).unwrap())
    }

    fn mp4_box(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut bytes = (content.len() as u32 + 8).to_be_bytes().to_vec();
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(content);
        bytes
    }

    /// A `moov` with one track for each of `handlers`.
    fn moov(handlers: &[&[u8; 4]]) -> Vec<u8> {
        let mut content = mp4_box(b"mvhd", &[0; 100]);
        for handler in handlers {
            let hdlr = [&[0; 8], handler.as_slice(), &[0; 12]].concat();
            let mdia = [mp4_box(b"mdhd", &[0; 24]), mp4_box(b"hdlr", &hdlr)].concat();
            let trak = [mp4_box(b"tkhd", &[0; 84]), mp4_box(b"mdia", &mdia)].concat();
            content.extend(mp4_box(b"trak", &trak));
        }
        mp4_box(b"moov", &content)
    }

    #[test]
    fn an_mp4s_tracks_are_found_far_from_both_ends() {
        const HOLE: u64 = 700 * 1024;
        let ftyp = mp4_box(b"ftyp", b"isom0000");
        let mdat = |size: u64| [(size as u32).to_be_bytes().as_slice(), b"mdat"].concat();
        let start = [ftyp.clone(), mdat(HOLE + 8)].concat();
        let end = |handlers: &[&[u8; 4]]| {
            let mut bytes = moov(handlers);
            bytes.extend(mp4_box(b"free", &vec![0; HOLE as usize]));
            bytes
        };
        let both = end(&[b"vide", b"soun"]);
        assert_eq!(read("mp4_sound", &start, HOLE, &both), Some(true));
        assert_eq!(
            read("mp4_silent", &start, HOLE, &end(&[b"vide"])),
            Some(false)
        );
        // A video over 4 GB gives its size in eight bytes.
        let mut long = [ftyp, 1u32.to_be_bytes().to_vec(), b"mdat".to_vec()].concat();
        long.extend_from_slice(&(HOLE + 16).to_be_bytes());
        assert_eq!(read("mp4_long", &long, HOLE, &both), Some(true));
    }

    #[test]
    fn an_mp4_cut_off_or_with_no_track_list_says_nothing() {
        let ftyp = mp4_box(b"ftyp", b"isom0000");
        let whole = [ftyp.clone(), moov(&[b"vide", b"soun"])].concat();
        for len in [0, 7, 8, 20, 60, whole.len() - 1] {
            let name = format!("mp4_cut_{len}");
            assert_eq!(read(&name, &whole[..len], 0, &[]), None, "{len} bytes");
        }
        assert_eq!(read("mp4_no_moov", &ftyp, 0, &[]), None);
        assert_eq!(read("mp4_no_tracks", &ftyp, 0, &moov(&[])), None);
        // A box smaller than its own header would never be got past.
        let stuck = [ftyp, 4u32.to_be_bytes().to_vec(), b"free".to_vec()].concat();
        assert_eq!(read("mp4_stuck", &stuck, 0, &whole), None);
    }

    /// An element with its content's size in `size_len` bytes.
    fn element(id: &[u8], size_len: u32, content: &[u8]) -> Vec<u8> {
        let size = content.len() as u64 | (1 << (7 * size_len));
        let mut bytes = id.to_vec();
        bytes.extend_from_slice(&size.to_be_bytes()[8 - size_len as usize..]);
        bytes.extend_from_slice(content);
        bytes
    }

    /// An MKV with a track of each of `kinds`, then `picture` as its video.
    /// `closed`: its segment's size is known.
    fn mkv(kinds: &[u8], picture: &[u8], closed: bool) -> Vec<u8> {
        let mut tracks = Vec::new();
        for kind in kinds {
            let mut track = element(&[0xD7], 1, &[1]);
            track.extend(element(&[0x83], 1, &[*kind]));
            tracks.extend(element(&[0xAE], 1, &track));
        }
        let mut content = element(&[0xEC], 2, &[0; 200]);
        content.extend(element(&[0x16, 0x54, 0xAE, 0x6B], 4, &tracks));
        content.extend(element(&[0x1F, 0x43, 0xB6, 0x75], 4, picture));
        let mut bytes = element(&super::super::EBML_MAGIC, 1, b"\x42\x82\x88matroska");
        if closed {
            bytes.extend(element(&[0x18, 0x53, 0x80, 0x67], 8, &content));
        } else {
            bytes.extend_from_slice(b"\x18\x53\x80\x67\x01\xFF\xFF\xFF\xFF\xFF\xFF\xFF");
            bytes.extend(content);
        }
        bytes
    }

    /// The bytes that say "audio" in a track list say nothing in a picture.
    #[test]
    fn a_silent_mkv_with_the_audio_mark_in_its_picture_lists_no_audio() {
        for closed in [true, false] {
            let name = format!("mkv_{closed}");
            let silent = mkv(&[1], &[0x83, 0x81, 0x02], closed);
            assert_eq!(read(&name, &silent, 0, &[]), Some(false));
            assert_eq!(read(&name, &mkv(&[1, 2], &[], closed), 0, &[]), Some(true));
        }
    }

    #[test]
    fn an_mkv_cut_off_before_its_tracks_says_nothing() {
        let whole = mkv(&[1, 2], &[], true);
        for len in [4, 12, 24, 100, 230] {
            let name = format!("mkv_cut_{len}");
            assert_eq!(read(&name, &whole[..len], 0, &[]), None, "{len} bytes");
        }
    }

    #[test]
    fn another_kind_of_file_says_nothing() {
        assert_eq!(read("avi", b"RIFF\0\0\0\0AVI LIST", 0, &[]), None);
        assert_eq!(read("empty", b"", 0, &[]), None);
    }
}
