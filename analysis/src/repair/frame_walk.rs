//! Walking a demo's frames by their headers alone, without decoding a single
//! message (#15). This is how a repair finds where the recording breaks and
//! where it resumes: a hole is bytes no frame header makes sense of.
//!
//! A frame is a 9-byte header (type, time, ordinal) and a body whose length is
//! fixed by the type or read from it. The walk stops at the first header that
//! cannot be a frame, or whose body runs past the end.

use dod::le::u32_at;

use super::directory::{directory_at_end, follows_a_section_end, lost_directory};

/// The demo header in front of the first frame.
pub(crate) const DEMO_HEADER_SIZE: usize = 544;
/// Where the header keeps the directory's offset.
pub(crate) const DIRECTORY_OFFSET_POS: usize = 540;
pub(super) const FRAME_HEADER_SIZE: usize = 9;
/// A network frame's fixed part: the 464-byte `demo_info`, the sequence info,
/// then the message length.
const NETMSG_INFO_SIZE: usize = 464;
const NETWORK_HEADER_ALIGNMENT: usize = 468;
/// Where in a network frame's body its `incoming_sequence` is: the first of
/// the seven sequence numbers that end the fixed part.
const INCOMING_SEQUENCE_POS: usize = 436;
/// No real message is longer than this; a longer length is a damaged header.
const MAX_PAYLOAD: usize = 2_097_152;
/// A frame of a fixed-size type (anything but a network message) this long has
/// swallowed bytes that are not its own: a damaged length field.
const SWALLOW_BYTES: usize = 4096;
/// The `NextSection` frame type: the end of a directory entry.
pub(crate) const NEXT_SECTION: u8 = 5;
/// The frame types that carry no time of their own worth comparing.
const LAST_IN_SEGMENT: u8 = 255;

/// What a walk over a run of frames saw.
#[derive(Clone, Debug, Default)]
pub(crate) struct Run {
    pub frames: usize,
    /// Start of the frame the walk could not read: the byte to cut at. Never
    /// the offset part-way through it that the walk gave up at; cutting there
    /// leaves an orphan header whose length is read out of whatever follows.
    pub cut: usize,
    /// Fixed-size frames that swallowed more than [`SWALLOW_BYTES`].
    pub swallows: usize,
    /// Frames whose time steps back from the one before.
    pub backwards: usize,
    /// Client-data (4) and demo-buffer (9) frames, which pair one to one in
    /// every healthy demo measured.
    pub client_data: usize,
    pub demo_buffers: usize,
    pub bytes: usize,
    pub first_time: Option<f32>,
    pub last_time: Option<f32>,
}

/// How much clean recording a resume point must produce to be believed. Long
/// enough that a false alignment will not hold together, short enough that two
/// holes close to each other still leave a usable segment between them.
/// Times [`BYTES_PER_FRAME_LOW`], it is the least unread recording a repair
/// can bring back, which `studio/src/covered_demos.js` mirrors (#1963).
pub(crate) const MIN_RUN_FRAMES: usize = 5000;
/// The bytes a frame a plausible run averages. Wide on purpose: a resume
/// point is confirmed by parsing its run, and the shape only saves parses.
/// Mirrored with [`MIN_RUN_FRAMES`].
const BYTES_PER_FRAME_LOW: f64 = 30.0;
const BYTES_PER_FRAME_HIGH: f64 = 400.0;

impl Run {
    /// Whether the run has the shape of real recording: a sane size a frame
    /// (about 160 bytes in a 12-player match, 77 in `ci_fixture.dem`'s game
    /// against five bots), nothing swallowed, and client-data and demo-buffer
    /// frames paired.
    pub fn is_plausible(&self) -> bool {
        if self.frames < MIN_RUN_FRAMES {
            return false;
        }
        let bytes_per_frame = self.bytes as f64 / self.frames as f64;
        self.swallows == 0
            && self.backwards <= 2
            && self.client_data.abs_diff(self.demo_buffers) <= 2
            && (BYTES_PER_FRAME_LOW..=BYTES_PER_FRAME_HIGH).contains(&bytes_per_frame)
    }
}

/// The earliest time a real frame carries. An HLTV proxy stamps the first
/// frames of its demo, in the signon and at the start of playback, a little
/// below zero: 4 to 6 frames, down to -0.0213 s, in 29 of the PRE install's
/// 492 demos (`*_hltv`, `scrim_*`; measured 2026-12-16), and a 30th, saved by
/// a #1134 test build, stamps every frame -0.000001 s. A walk that took only
/// 0 and up stopped at the first frame of such a demo, which then read as
/// damaged at 0:00 and never repaired (#2058). A second below zero is far
/// below any of them. Floats bunch up near zero, so this time check passes
/// about half of random 32-bit time fields (from 0 s it passed about a
/// quarter): damage is turned away by the type and length checks, the parse
/// checks, and the resume search, which never resumes before the time the
/// recording had reached ahead of the hole (`bridge::next_resume`). The four
/// multi-hole Monday demos of #15 repair byte for byte as they did from 0 s.
const EARLIEST_FRAME_SECS: f32 = -1.0;
/// The latest: more than a day of recording.
const LATEST_FRAME_SECS: f32 = 100_000.0;

/// A frame's time from its header at `at`, when it is a plausible one.
pub(crate) fn frame_time(bytes: &[u8], at: usize) -> Option<f32> {
    let time = f32::from_bits(u32_at(bytes, at + 1)?);
    (time.is_finite() && (EARLIEST_FRAME_SECS..=LATEST_FRAME_SECS).contains(&time)).then_some(time)
}

/// The type byte at `at` when it is a frame type.
pub(crate) fn frame_type(bytes: &[u8], at: usize) -> Option<u8> {
    let t = *bytes.get(at)?;
    (t <= 9 || t == LAST_IN_SEGMENT).then_some(t)
}

/// The `incoming_sequence` of the frame at `at`, when it is a network frame.
pub(crate) fn incoming_sequence(bytes: &[u8], at: usize) -> Option<i32> {
    matches!(bytes.get(at), Some(0 | 1))
        .then(|| u32_at(bytes, at + FRAME_HEADER_SIZE + INCOMING_SEQUENCE_POS))
        .flatten()
        .map(|sequence| sequence as i32)
}

/// The end of the frame starting at `at`, or `None` when no frame starts
/// there or it runs past `end`. A header of nine zero bytes is no frame: it
/// is where a copy stopped after the file was given its full size, and read
/// as frames the zeros ran to the end of the file (#2059).
pub(crate) fn frame_end(bytes: &[u8], at: usize, end: usize) -> Option<usize> {
    if at + FRAME_HEADER_SIZE > end || dem::demo_parser::is_zero_frame_header(bytes.get(at..)?) {
        return None;
    }
    let t = frame_type(bytes, at)?;
    frame_time(bytes, at)?;
    let body = at + FRAME_HEADER_SIZE;
    let next = match t {
        2 | NEXT_SECTION | LAST_IN_SEGMENT => body,
        0 | 1 => {
            let length = u32_at(bytes, body + NETMSG_INFO_SIZE)? as i32;
            if body + NETWORK_HEADER_ALIGNMENT > end || length < 0 || length as usize > MAX_PAYLOAD
            {
                return None;
            }
            body + NETWORK_HEADER_ALIGNMENT + length as usize
        }
        3 => body + 64,
        4 => body + 32,
        6 => body + 84,
        7 => body + 8,
        // Checked: a damaged length near `u32::MAX` overflows a 32-bit
        // `usize` (the wasm build).
        8 => (body + 24).checked_add(u32_at(bytes, body + 4)? as usize)?,
        9 => (body + 4).checked_add(u32_at(bytes, body)? as usize)?,
        _ => return None,
    };
    (next <= end).then_some(next)
}

/// Whether `bytes` holds nothing but zeros from `at` to its end: what a copy
/// that stopped after the file was given its full size leaves (#2059).
pub(crate) fn only_zeros_from(bytes: &[u8], at: usize) -> bool {
    bytes
        .get(at..)
        .is_some_and(|rest| rest.iter().all(|&b| b == 0))
}

/// Whether the frame at `at` is one the file's end at `end` cut short: what
/// is left is less than a frame header or only zeros, or the header has a frame's type and
/// time and its body runs past `end`. A gap's rubble is not (#1983): its
/// header does not read, or its body ends before `end`.
pub(crate) fn cut_short_at(bytes: &[u8], at: usize, end: usize) -> bool {
    if end.saturating_sub(at) < FRAME_HEADER_SIZE || only_zeros_from(bytes, at) {
        return true;
    }
    let (Some(t), Some(_)) = (frame_type(bytes, at), frame_time(bytes, at)) else {
        return false;
    };
    let body = at + FRAME_HEADER_SIZE;
    match frame_end(bytes, at, usize::MAX) {
        Some(next) => next > end,
        // The length field itself lies past the end.
        None => match t {
            0 | 1 => body + NETWORK_HEADER_ALIGNMENT > end,
            8 => body + 8 > end,
            9 => body + 4 > end,
            _ => false,
        },
    }
}

/// Walks up to `max_frames` frames from `start`, stopping at the first one it
/// cannot read.
pub(crate) fn walk(bytes: &[u8], start: usize, end: usize, max_frames: usize) -> Run {
    let mut run = Run {
        cut: start,
        ..Default::default()
    };
    let mut pos = start;
    let mut prev_time: Option<f32> = None;
    while run.frames < max_frames {
        let Some(next) = frame_end(bytes, pos, end) else {
            break;
        };
        let t = bytes[pos];
        if t != LAST_IN_SEGMENT && t != NEXT_SECTION {
            let time = frame_time(bytes, pos).unwrap_or(0.0);
            run.first_time.get_or_insert(time);
            if prev_time.is_some_and(|p| time + 0.001 < p) {
                run.backwards += 1;
            }
            prev_time = Some(time);
            run.last_time = Some(time);
        }
        match t {
            4 => run.client_data += 1,
            9 => run.demo_buffers += 1,
            _ => {}
        }
        if next - pos > SWALLOW_BYTES && t != 0 && t != 1 {
            run.swallows += 1;
        }
        run.frames += 1;
        pos = next;
        run.cut = pos;
    }
    run.bytes = run.cut - start;
    run
}

/// Every frame's start from `start` up to where the walk breaks, and that
/// break: the segment can then be trimmed back frame by frame.
pub(crate) fn frame_starts(bytes: &[u8], start: usize, end: usize) -> (Vec<usize>, usize) {
    let mut starts = Vec::new();
    let mut pos = start;
    while let Some(next) = frame_end(bytes, pos, end) {
        starts.push(pos);
        pos = next;
    }
    (starts, pos)
}

/// Where the header says the directory is, 0 in a recording that never
/// finished.
fn directory_offset(bytes: &[u8]) -> Option<usize> {
    u32_at(bytes, DIRECTORY_OFFSET_POS).map(|offset| offset as usize)
}

/// Where the zeros start in a copy that stopped after the file was given its
/// full size, its directory (if the recording had finished) among them
/// (#2059). `None` for any other file.
fn stopped_copy_end(bytes: &[u8]) -> Option<usize> {
    dem::demo_parser::zeros_from_a_stopped_copy(bytes, directory_offset(bytes)?)
        .map(|zeros_from| zeros_from.max(DEMO_HEADER_SIZE))
}

/// Where the frames end: at the directory when the header names one inside
/// the file, else at the end of the file (an unfinalised demo, or a directory
/// lost with the end of the file). Damage to those four bytes can name any
/// place in the recording, so where no directory reads at the address the one
/// at the end of the file counts, and without that the address is believed
/// only right behind the frame that closes a recording. The frames of a copy that stopped at full
/// size end where its zeros start ([`stopped_copy_end`]), as if the file had
/// been cut off there, as the analyzer's tolerant parse reads it. Otherwise
/// the frame the copy stopped in keeps its header and reads with a body of
/// zeros, which the repair took for a join (#2059).
pub(crate) fn frames_end(bytes: &[u8]) -> usize {
    let named = || directory_offset(bytes).filter(|&at| at > DEMO_HEADER_SIZE && at <= bytes.len());
    stopped_copy_end(bytes)
        .or_else(|| named().filter(|_| !lost_directory(bytes)))
        .or_else(|| directory_at_end(bytes))
        .or_else(|| named().filter(|&at| follows_a_section_end(bytes, at)))
        .unwrap_or(bytes.len())
}

/// End of the signon (directory entry 0). It finishes on a `NextSection`
/// frame, and some recordings write two back to back (`m3_h1-1` does, `m3_h2`
/// does not), so the whole run is consumed. Stopping after the first leaves
/// the second as entry 1's opening frame, which ends entry 1 at once: the
/// result parses, and holds 32 frames out of half a million.
pub(crate) fn entry0_end(bytes: &[u8], end: usize) -> Option<usize> {
    let mut pos = first_section_end(bytes, end)?;
    while bytes.get(pos) == Some(&NEXT_SECTION) {
        match frame_end(bytes, pos, end) {
            Some(next) => pos = next,
            None => break,
        }
    }
    Some(pos)
}

/// The end of the first `NextSection` frame.
pub(crate) fn first_section_end(bytes: &[u8], end: usize) -> Option<usize> {
    let mut pos = DEMO_HEADER_SIZE;
    loop {
        let t = *bytes.get(pos)?;
        pos = frame_end(bytes, pos, end)?;
        if t == NEXT_SECTION {
            return Some(pos);
        }
    }
}

/// Whether the recording was closed right where its frames stop, at `at`: the
/// frame that ends its playback is the last one, though the directory after it
/// is gone. In a file whose rest is zeros that frame can end in some of them,
/// so it can also start at `at`. `e0` is the end of the signon, which closes on
/// such a frame of its own.
pub(super) fn is_closed_at(bytes: &[u8], e0: usize, at: usize) -> bool {
    let starts_at = || {
        bytes.get(at) == Some(&NEXT_SECTION)
            && only_zeros_from(bytes, (at + FRAME_HEADER_SIZE).min(bytes.len()))
    };
    (at > e0 && follows_a_section_end(bytes, at))
        || (starts_at() && follows_a_section_end(bytes, at + FRAME_HEADER_SIZE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Studio keeps a damaged demo in a project while a repair may bring more
    /// of it back, so its limit has to be the one the repair resumes at.
    #[test]
    fn the_frontend_mirrors_the_least_a_repair_resumes_in() {
        let js = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../studio/src/covered_demos.js"),
        )
        .unwrap();
        let line =
            format!("export const REPAIRABLE_BYTES = {MIN_RUN_FRAMES} * {BYTES_PER_FRAME_LOW};");
        assert!(
            js.contains(&line),
            "studio/src/covered_demos.js must say `{line}`"
        );
    }

    /// A frame of type 4 (client data, 32 bytes) at `time`.
    fn client_data(time: f32) -> Vec<u8> {
        let mut f = vec![4];
        f.extend_from_slice(&time.to_le_bytes());
        f.extend_from_slice(&0i32.to_le_bytes());
        f.extend_from_slice(&[0; 32]);
        f
    }

    #[test]
    fn a_walk_stops_at_the_start_of_the_first_frame_it_cannot_read() {
        let mut bytes = client_data(1.0);
        bytes.extend(client_data(1.5));
        let good = bytes.len();
        bytes.extend([42, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        let run = walk(&bytes, 0, bytes.len(), usize::MAX);
        assert_eq!(run.frames, 2);
        assert_eq!(run.cut, good);
        assert_eq!(run.last_time, Some(1.5));
    }

    #[test]
    fn a_frame_whose_body_runs_past_the_end_is_not_read() {
        let bytes = client_data(1.0);
        assert_eq!(frame_end(&bytes, 0, bytes.len() - 1), None);
        assert_eq!(frame_end(&bytes, 0, bytes.len()), Some(bytes.len()));
    }

    /// Zeros where a copy stopped read as a network frame at 0 s with an
    /// empty body (#2059).
    #[test]
    fn a_header_of_zeros_is_not_a_frame() {
        let mut bytes = client_data(1.0);
        let good = bytes.len();
        bytes.resize(good + 4096, 0);
        let run = walk(&bytes, 0, bytes.len(), usize::MAX);
        assert_eq!((run.frames, run.cut), (1, good));
    }

    #[test]
    fn a_time_that_steps_back_is_counted() {
        let mut bytes = client_data(2.0);
        bytes.extend(client_data(1.0));
        assert_eq!(walk(&bytes, 0, bytes.len(), usize::MAX).backwards, 1);
    }

    #[test]
    fn a_header_with_a_nonsense_time_is_not_a_frame() {
        let bytes = client_data(f32::NAN);
        assert_eq!(frame_end(&bytes, 0, bytes.len()), None);
        let bytes = client_data(-3.0);
        assert_eq!(frame_end(&bytes, 0, bytes.len()), None);
        let bytes = client_data(200_000.0);
        assert_eq!(frame_end(&bytes, 0, bytes.len()), None);
    }

    /// An HLTV demo's first frames are stamped a little below zero (#2058).
    #[test]
    fn a_frame_stamped_a_little_below_zero_is_read() {
        let mut bytes = client_data(-0.0213);
        bytes.extend(client_data(-0.000_001));
        bytes.extend(client_data(0.0));
        let run = walk(&bytes, 0, bytes.len(), usize::MAX);
        assert_eq!(run.frames, 3);
        assert_eq!(run.cut, bytes.len());
        assert_eq!(run.backwards, 0);
    }
}
