//! Walking a demo's frames by their headers alone, without decoding a single
//! message (#15). This is how a repair finds where the recording breaks and
//! where it resumes: a hole is bytes no frame header makes sense of.
//!
//! A frame is a 9-byte header (type, time, ordinal) and a body whose length is
//! fixed by the type or read from it. The walk stops at the first header that
//! cannot be a frame, or whose body runs past the end.

use std::collections::BTreeSet;

use dod::le::u32_at;

/// The demo header in front of the first frame.
pub(crate) const DEMO_HEADER_SIZE: usize = 544;
/// Where the header keeps the directory's offset.
pub(crate) const DIRECTORY_OFFSET_POS: usize = 540;
const FRAME_HEADER_SIZE: usize = 9;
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
    /// A section end with more frames after it. The parser and the engine stop
    /// reading there, so a run that holds one parses whatever follows it.
    pub section_ends_inside: bool,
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
    /// against five bots), nothing swallowed, client-data and demo-buffer
    /// frames paired, and no section end before the last frame.
    pub fn is_plausible(&self) -> bool {
        if self.frames < MIN_RUN_FRAMES {
            return false;
        }
        let bytes_per_frame = self.bytes as f64 / self.frames as f64;
        self.swallows == 0
            && !self.section_ends_inside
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
/// there or it runs past `end`.
pub(crate) fn frame_end(bytes: &[u8], at: usize, end: usize) -> Option<usize> {
    if at + FRAME_HEADER_SIZE > end {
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

/// Whether the frame at `at` is one the file's end at `end` cut short: what
/// is left is less than a frame header, or the header has a frame's type and
/// time and its body runs past `end`. A gap's rubble is not (#1983): its
/// header does not read, or its body ends before `end`.
pub(crate) fn cut_short_at(bytes: &[u8], at: usize, end: usize) -> bool {
    if end.saturating_sub(at) < FRAME_HEADER_SIZE {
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
    let mut section_ended = false;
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
        // Some recordings end a section twice in a row ([`entry0_end`]).
        if t == NEXT_SECTION {
            section_ended = true;
        } else if section_ended {
            run.section_ends_inside = true;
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

/// Whether a walk from `start` comes to a frame that starts at one of
/// `targets`.
pub(crate) fn walk_reaches(bytes: &[u8], start: usize, targets: &BTreeSet<usize>) -> bool {
    let Some(&last) = targets.last() else {
        return false;
    };
    let mut pos = start;
    while pos <= last {
        if targets.contains(&pos) {
            return true;
        }
        match frame_end(bytes, pos, bytes.len()) {
            Some(next) => pos = next,
            None => return false,
        }
    }
    false
}

/// Every frame's start from `start` up to where the walk breaks, and that
/// break: the segment can then be cut at the start of any of them.
pub(crate) fn frame_starts(bytes: &[u8], start: usize, end: usize) -> (Vec<usize>, usize) {
    let mut starts = Vec::new();
    let mut pos = start;
    while let Some(next) = frame_end(bytes, pos, end) {
        starts.push(pos);
        pos = next;
    }
    (starts, pos)
}

/// Where the frames end: at the directory when the header names one inside
/// the file, else at the end of the file (an unfinalised demo, or a directory
/// lost with the end of the file).
pub(crate) fn frames_end(bytes: &[u8]) -> usize {
    match u32_at(bytes, DIRECTORY_OFFSET_POS) {
        Some(dir) if dir as usize > DEMO_HEADER_SIZE && dir as usize <= bytes.len() => dir as usize,
        _ => bytes.len(),
    }
}

/// End of the signon (directory entry 0). It finishes on a `NextSection`
/// frame, and some recordings write two back to back (`m3_h1-1` does, `m3_h2`
/// does not), so the whole run is consumed. Stopping after the first leaves
/// the second as entry 1's opening frame, which ends entry 1 at once: the
/// result parses, and holds 32 frames out of half a million.
pub(crate) fn entry0_end(bytes: &[u8], end: usize) -> Option<usize> {
    let mut pos = DEMO_HEADER_SIZE;
    loop {
        let t = *bytes.get(pos)?;
        pos = frame_end(bytes, pos, end)?;
        if t == NEXT_SECTION {
            while bytes.get(pos) == Some(&NEXT_SECTION) {
                match frame_end(bytes, pos, end) {
                    Some(next) => pos = next,
                    None => break,
                }
            }
            return Some(pos);
        }
    }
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

    /// A demo buffer (type 9) of 40 bytes at `time`.
    fn demo_buffer(time: f32) -> Vec<u8> {
        let mut f = vec![9];
        f.extend_from_slice(&time.to_le_bytes());
        f.extend_from_slice(&0i32.to_le_bytes());
        f.extend_from_slice(&40u32.to_le_bytes());
        f.extend_from_slice(&[0; 40]);
        f
    }

    /// The parser stops at a section end, so it says nothing about what
    /// follows one: such a run is no place to resume at. One at the run's end
    /// is the recording's own.
    #[test]
    fn a_run_with_a_section_end_inside_it_is_not_plausible() {
        let section_end = [NEXT_SECTION, 0, 0, 0, 0, 0, 0, 0, 0];
        let pairs = |count: usize| -> Vec<u8> {
            (0..count)
                .flat_map(|_| [client_data(1.0), demo_buffer(1.0)].concat())
                .collect()
        };
        let plausible = |bytes: &[u8]| walk(bytes, 0, bytes.len(), usize::MAX).is_plausible();
        assert!(plausible(&pairs(MIN_RUN_FRAMES)));
        assert!(!plausible(
            &[&pairs(3), &section_end[..], &pairs(MIN_RUN_FRAMES)].concat()
        ));
        // Twice in a row, as some recordings write it.
        assert!(plausible(
            &[&pairs(MIN_RUN_FRAMES), &section_end[..], &section_end[..]].concat()
        ));
    }

    #[test]
    fn a_walk_reaches_only_frames_on_its_own_way() {
        let bytes = [client_data(1.0), client_data(2.0), client_data(3.0)].concat();
        let second = bytes.len() / 3;
        let reaches = |from: usize, at: usize| walk_reaches(&bytes, from, &[at].into());
        assert!(reaches(0, second * 2));
        assert!(!reaches(0, second + 1), "inside a frame");
        assert!(!reaches(second, 0), "behind the start");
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
