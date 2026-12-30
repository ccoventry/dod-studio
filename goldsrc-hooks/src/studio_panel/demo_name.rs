//! The line over the playback controls that names the demo playing (#899),
//! as the title of the game's own VCR bar does. No game in it.

/// The line's panel name, in `Playback.res`.
pub(super) const DEMO_NAME: &str = "DemoName";

/// What it says with no demo playing.
const NO_DEMO: &str = "No demo is playing. Pick one on the Demos tab.";
/// And with one whose name isn't known (`timedemo` keeps none).
const NO_NAME: &str = "A demo is playing.";

/// The line for the demo named `name`, as it was started, in at most `room`
/// characters: its file name, cut in the middle when it is longer, since demo
/// names differ at either end.
pub(super) fn line(playing: bool, name: Option<&str>, room: usize) -> String {
    match (playing, name.map(file_name)) {
        (false, _) => NO_DEMO.to_string(),
        (true, None | Some("")) => NO_NAME.to_string(),
        (true, Some(name)) => shortened(name, room),
    }
}

/// Pixels a character takes at most on average, in text at its own size.
const CHARACTER_WIDE: i32 = 8;

/// How many characters fit a label `wide` pixels wide, with the text `scale`
/// (a fraction) times its own size: the label cuts off what is past its end,
/// which is where names differ.
pub(super) fn room(wide: i32, scale: (i32, i32)) -> usize {
    (wide.max(0) * scale.1.max(1) / (CHARACTER_WIDE * scale.0.max(1))) as usize
}

/// The file name of the demo started as `name`, in at most `room` characters.
pub(crate) fn short_demo_name(name: &str, room: usize) -> String {
    shortened(file_name(name), room)
}

/// `name` without its folders and `.dem`.
fn file_name(name: &str) -> &str {
    let file = name.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    match file.len().checked_sub(4) {
        Some(at) if file.is_char_boundary(at) && file[at..].eq_ignore_ascii_case(".dem") => {
            &file[..at]
        }
        _ => file,
    }
}

fn shortened(name: &str, room: usize) -> String {
    const CUT: &str = "...";
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= room || room <= CUT.len() + 2 {
        return name.to_string();
    }
    let kept = room - CUT.len();
    let (start, end) = (kept.div_ceil(2), kept / 2);
    let mut out: String = letters[..start].iter().collect();
    out.push_str(CUT);
    out.extend(&letters[letters.len() - end..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_the_demo_s_file_name() {
        for given in [
            "my_demo",
            "my_demo.dem",
            "test/my_demo.DEM",
            r"D:\demos\my_demo.dem",
        ] {
            assert_eq!(line(true, Some(given), 60), "my_demo", "{given}");
        }
        assert_eq!(line(true, Some("a.b"), 60), "a.b");
    }

    #[test]
    fn a_long_name_keeps_both_ends() {
        let long = "ktps8w8-the_first_team_vs_the_other_team-dod_anzio_h1_p2";
        let short = line(true, Some(long), 30);
        assert_eq!(short.chars().count(), 30);
        assert!(short.starts_with("ktps8w8-the_fi") && short.ends_with("anzio_h1_p2"));
        assert_eq!(line(true, Some(long), 80), long);
        // Letters of more than one byte aren't cut in two.
        assert_eq!(line(true, Some("éééééééééé"), 9), "ééé...ééé");
    }

    /// On the 25th Anniversary game the text grows with the screen, the label
    /// only with the window.
    #[test]
    fn bigger_text_leaves_room_for_fewer_letters() {
        assert_eq!(room(520, (1, 1)), 65);
        assert_eq!(room(520, (1440, 720)), 32);
        assert_eq!(room(-4, (0, 0)), 0);
    }

    #[test]
    fn no_demo_and_no_name_say_so() {
        assert_eq!(line(false, Some("my_demo"), 60), NO_DEMO);
        assert_eq!(line(true, None, 60), NO_NAME);
        assert_eq!(line(true, Some("demos/"), 60), NO_NAME);
    }
}
