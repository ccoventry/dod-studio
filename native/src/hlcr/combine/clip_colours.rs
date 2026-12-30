//! Which colours a clip's numbers are in, and what brings clips of several
//! colours to one (#2128).
//!
//! A render made with the BT.709 choice says so: in the picture's tags, or in
//! an AVI, which has none, in its comment ([`AVI_MARK`]). A render in the old
//! colours says nothing, and neither do many videos of other programs.

use crate::hlcr::renderer::colour_matrix::{AVI_MARK, BT709};

/// What is known of one clip's colours.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipColours {
    /// RGB: exact as it is, with no matrix to know.
    Rgb,
    /// BT.709, by its tags or by Studio's mark.
    Bt709,
    /// Tagged with another matrix, this one, which FFmpeg converts from by
    /// itself.
    OtherTagged(String),
    /// Written by FFmpeg with no tags: converted from RGB with its default,
    /// the BT.601 matrix, as Studio's renders in the old colours are. An OBS
    /// take's AVI from before [`AVI_MARK`] reads as this too, though it holds
    /// the take's own BT.709: nothing in the file tells the two apart.
    FfmpegDefault,
    /// Another program's, with no tags. Players show such an HD video as
    /// BT.709, so its numbers are left as they are.
    #[default]
    NotSaid,
}

impl ClipColours {
    /// Reads them out of `ffmpeg -i`'s `report`: `codec` and `format` are the
    /// picture's first two fields ("prores", "yuv422p10le(tv, bt709)").
    pub(super) fn read(codec: &str, format: &str, report: &str) -> Self {
        let (pix_fmt, notes) = format.split_once('(').unwrap_or((format, ""));
        if ["rgb", "bgr", "gbr"].iter().any(|x| pix_fmt.contains(x)) {
            return Self::Rgb;
        }
        // An AVI's writer is its "software", any other file's its "encoder".
        let by_ffmpeg = ["encoder", "software"]
            .iter()
            .any(|key| value_of(report, key).any(|v| v.starts_with("Lavf")));
        // "bt709" when matrix, primaries and transfer all say it, else
        // "matrix/primaries/transfer".
        let mut notes = notes.trim_end_matches(')').split(',').map(str::trim);
        let matrix = notes.find_map(|note| match note.split_once('/') {
            Some((matrix, _)) => Some((matrix, false)),
            None => MATRICES.contains(&note).then_some((note, true)),
        });
        match matrix {
            // FFmpeg calls every DNxHR picture's matrix BT.709, whatever it
            // was converted with. A render that is says all three.
            Some(("bt709", false)) if codec == "dnxhd" && by_ffmpeg => Self::FfmpegDefault,
            Some(("bt709", _)) => Self::Bt709,
            Some((matrix, _)) if matrix != "unknown" => Self::OtherTagged(matrix.to_string()),
            _ if value_of(report, "comment").any(|v| v == AVI_MARK) => Self::Bt709,
            _ if by_ffmpeg => Self::FfmpegDefault,
            _ => Self::NotSaid,
        }
    }

    /// Whether clips of these two colours may be copied into one file, which
    /// says one thing about all of them. Two that say nothing may, since the
    /// joined file says nothing either; FFmpeg writes that file, so another
    /// program's clips joined this way read as `FfmpegDefault` from then on.
    pub(super) fn copies_with(&self, other: &Self) -> bool {
        let silent = |c: &Self| matches!(c, Self::FfmpegDefault | Self::NotSaid);
        self == other || (silent(self) && silent(other))
    }
}

/// The matrix names FFmpeg prints alone.
const MATRICES: [&str; 4] = ["bt709", "bt470bg", "smpte170m", "smpte240m"];

/// The values the report gives for `key`, of the file or of a stream
/// ("encoder         : Lavf61.7.100"). An MKV's keys are in capitals.
fn value_of<'a>(report: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    report.lines().filter_map(move |line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(key)
            .then_some(value.trim())
    })
}

/// The steps that give each clip of a re-encoded video the same colours, one
/// pair per clip: before anything else touches the picture, and last. BT.709
/// as soon as one clip says what it is in; when none does, no step, and their
/// numbers stay as they are, under no label.
pub(super) fn steps<'a>(
    clips: impl Iterator<Item = &'a ClipColours> + Clone,
) -> Vec<(String, String)> {
    let to_bt709 = clips
        .clone()
        .any(|c| !matches!(c, ClipColours::FfmpegDefault | ClipColours::NotSaid));
    clips
        .map(|c| {
            if !to_bt709 {
                return Default::default();
            }
            // What the numbers are in, where FFmpeg would guess or believe a
            // decoder.
            let first = match c {
                ClipColours::Bt709 | ClipColours::NotSaid => "setparams=colorspace=bt709,",
                ClipColours::FfmpegDefault => "setparams=colorspace=smpte170m,",
                ClipColours::Rgb | ClipColours::OtherTagged(_) => "",
            };
            (first.to_string(), format!("{BT709},"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BY_FFMPEG: &str = "  Metadata:\n    encoder         : Lavf61.7.100\n";
    const AVI_BY_FFMPEG: &str = "  Metadata:\n    software        : Lavf61.7.100\n";

    #[test]
    fn a_clips_colours_come_from_its_format_its_mark_or_its_writer() {
        use ClipColours::*;
        let other = |matrix: &str| OtherTagged(matrix.to_string());
        let marked = format!("{AVI_BY_FFMPEG}    comment         : {AVI_MARK}\n");
        for (codec, format, report, expected) in [
            ("rawvideo", "bgr24", AVI_BY_FFMPEG, Rgb),
            ("utvideo", "gbrp(pc, gbr/unknown/unknown)", BY_FFMPEG, Rgb),
            ("h264", "yuv420p(tv, bt709, progressive)", BY_FFMPEG, Bt709),
            ("h264", "yuv420p(bt709/unknown/unknown)", "", Bt709),
            ("dnxhd", "yuv422p(tv, bt709)", BY_FFMPEG, Bt709),
            (
                "dnxhd",
                "yuv422p(tv, bt709/unknown/unknown)",
                BY_FFMPEG,
                FfmpegDefault,
            ),
            // The matrix is what counts.
            (
                "h264",
                "yuv420p(tv, bt470bg/bt709/bt709)",
                "",
                other("bt470bg"),
            ),
            ("h264", "yuv420p(tv, smpte170m)", "", other("smpte170m")),
            (
                "h264",
                "yuv420p(tv, unknown/bt709/bt709)",
                BY_FFMPEG,
                FfmpegDefault,
            ),
            (
                "h264",
                "yuv420p(progressive)",
                "    ENCODER         : Lavf61.7.100",
                FfmpegDefault,
            ),
            ("huffyuv", "yuv422p", &marked, Bt709),
            ("huffyuv", "yuv422p", AVI_BY_FFMPEG, FfmpegDefault),
            ("prores", "yuv422p10le(progressive)", "", NotSaid),
            // Only a stream's encoder: another program that uses the codec.
            (
                "h264",
                "yuv420p",
                "encoder : Lavc61.19.101 libx264",
                NotSaid,
            ),
        ] {
            let read = ClipColours::read(codec, format, report);
            assert_eq!(read, expected, "{codec} {format}");
        }
    }

    #[test]
    fn only_clips_that_say_the_same_are_copied_together() {
        use ClipColours::*;
        let other = |matrix: &str| OtherTagged(matrix.to_string());
        for (one, two, copied) in [
            (Bt709, Bt709, true),
            (FfmpegDefault, NotSaid, true),
            (Bt709, FfmpegDefault, false),
            (Bt709, NotSaid, false),
            (other("smpte170m"), NotSaid, false),
            (other("smpte170m"), other("smpte170m"), true),
            (other("smpte170m"), other("smpte240m"), false),
        ] {
            assert_eq!(one.copies_with(&two), copied, "{one:?} {two:?}");
            assert_eq!(two.copies_with(&one), copied, "{two:?} {one:?}");
        }
    }

    #[test]
    fn each_clip_is_converted_from_what_its_numbers_are_in() {
        use ClipColours::*;
        let first = |clips: &[ClipColours]| -> Vec<String> {
            let steps = steps(clips.iter());
            steps.into_iter().map(|(first, _)| first).collect()
        };
        let other = || OtherTagged("smpte170m".to_string());
        assert_eq!(
            first(&[Bt709, FfmpegDefault, NotSaid, other(), Rgb]),
            [
                "setparams=colorspace=bt709,",
                "setparams=colorspace=smpte170m,",
                "setparams=colorspace=bt709,",
                "",
                ""
            ]
        );
        for clips in [[Rgb, Rgb], [other(), NotSaid], [other(), other()]] {
            for (_, last) in steps(clips.iter()) {
                assert_eq!(last, format!("{BT709},"), "{clips:?}");
            }
        }
        // Clips that say nothing stay as they are.
        let old = steps([FfmpegDefault, NotSaid].iter());
        assert_eq!(old, vec![Default::default(); 2]);
    }
}
