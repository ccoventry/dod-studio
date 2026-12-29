//! A problem as it is said: its words, on one line, and what tells it from
//! another. One about a demo names it, the same way everywhere.

/// The most letters of a demo's name a line has: a longer one is cut in the
/// middle, since demo names differ at either end.
const NAME_ROOM: usize = 40;

/// The game folder's list of the demos a batch's patched copies were made
/// from, one `<copy>\t<demo's path>` line each, and what those copies' names
/// start with (`native`'s `shared/paths.rs`).
const COPIES_LIST: &str = "dodstudio_chain_sources.txt";
const COPY_PREFIX: &str = "dodstudio_chain_";

/// One problem's words.
#[derive(Debug, Clone)]
pub(crate) struct Said {
    /// What it says, on one line: a notice has one, and so has the pipe.
    pub(crate) text: String,
    /// [`Said::text`] without the demo's name.
    words: String,
    /// The demo it is about, as its whole path in small letters, or empty.
    demo: String,
}

/// The same words about the same file: two demos whose cut names read the
/// same are still two, and one demo's name typed two ways is one.
impl PartialEq for Said {
    fn eq(&self, other: &Self) -> bool {
        (&self.words, &self.demo) == (&other.words, &other.demo)
    }
}

impl Said {
    /// `text`, about the demo started as `name`, whose file name goes in
    /// front of it. `None` when that isn't known (`timedemo` keeps none).
    pub(crate) fn of_demo(name: Option<&str>, text: &str) -> Self {
        let Some(name) = name else {
            return text.into();
        };
        if name.contains(COPY_PREFIX) {
            let list = crate::texture_hires::game_dir().join(COPIES_LIST);
            let list = std::fs::read_to_string(list).unwrap_or_default();
            if let Some(demo) = copied_from(name, &list) {
                return Self::of_file(demo, demo, text);
            }
        }
        // `playing` remembers the one demo that plays, so another's file is
        // looked up on its own.
        let file = if crate::demo_reload::current_demo().as_deref() == Some(name) {
            crate::demo_locate::playing(name)
        } else {
            crate::demo_locate::file_for(name)
        };
        let path = crate::review_ask::demo_path(&file);
        Self::of_file(name, &path.display().to_string(), text)
    }

    /// [`Said::of_demo`] with the demo's `path` worked out.
    pub(super) fn of_file(name: &str, path: &str, text: &str) -> Self {
        let short = crate::studio_panel::short_demo_name(name, NAME_ROOM);
        if short.is_empty() {
            return text.into();
        }
        Self {
            text: one_line(&format!("{short}: {text}")),
            words: one_line(text),
            demo: path.replace('/', "\\").to_lowercase(),
        }
    }
}

impl From<&str> for Said {
    fn from(text: &str) -> Self {
        Self {
            text: one_line(text),
            words: one_line(text),
            demo: String::new(),
        }
    }
}

impl From<&String> for Said {
    fn from(text: &String) -> Self {
        text.as_str().into()
    }
}

/// The demo that the batch's copy `name` was made from, from the text of
/// [`COPIES_LIST`].
fn copied_from<'l>(name: &str, list: &'l str) -> Option<&'l str> {
    let file = name.rsplit(['/', '\\']).next()?;
    let copy = file.strip_suffix(".dem").unwrap_or(file);
    list.lines()
        .filter_map(|line| line.split_once('\t'))
        .find_map(|(of, demo)| of.eq_ignore_ascii_case(copy).then_some(demo.trim()))
        .filter(|demo| !demo.is_empty())
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_is_one_line() {
        let said: Said = "Refused `connect`:  a\n  b.\n".into();
        assert_eq!(said.text, "Refused `connect`: a b.");
    }

    #[test]
    fn a_problem_of_a_demo_starts_with_its_name() {
        let said = Said::of_file(
            "demos/my_demo.dem",
            r"C:\dod\demos\my_demo.dem",
            "It broke.\n",
        );
        assert_eq!(said.text, "my_demo: It broke.");
        let long = "ktps8w8-the_first_team_vs_the_other_team-dod_anzio_h1_p2";
        let said = Said::of_file(long, "", "It broke.");
        assert_eq!(
            said.text,
            "ktps8w8-the_first_t...am-dod_anzio_h1_p2: It broke."
        );
        assert_eq!(Said::of_demo(None, "It broke."), "It broke.".into());
        assert_eq!(Said::of_file("", "", "It broke."), "It broke.".into());
    }

    #[test]
    fn two_demos_are_two_problems_even_when_their_cut_names_read_the_same() {
        let name =
            |middle: &str| format!("ktps8w8-the_first_team_{middle}_other_team-dod_anzio_h1_p2");
        let said = |name: &str| Said::of_file(name, &format!(r"C:\dod\{name}.dem"), "It broke.");
        let (a, b) = (said(&name("vs_the")), said(&name("at_the")));
        assert_eq!(a.text, b.text);
        assert_ne!(a, b);
        // One demo is one, however it was typed.
        let path = r"C:\dod\a.dem";
        assert_eq!(
            Said::of_file("a", path, "x"),
            Said::of_file("A.dem", &path.to_uppercase(), "x")
        );
        assert_ne!(Said::of_file("a", path, "x"), "x".into());
    }

    /// Seek Between Clips off plays `dodstudio_chain_03`, which says nothing
    /// to the player.
    #[test]
    fn a_patched_copy_is_named_by_its_demo() {
        let list = "dodstudio_chain_01\tC:\\demos\\a.dem\ndodstudio_chain_03\tC:\\demos\\b c.dem\n";
        assert_eq!(
            copied_from("dodstudio_chain_03", list),
            Some(r"C:\demos\b c.dem")
        );
        assert_eq!(
            copied_from("dod/dodstudio_chain_01.dem", list),
            Some(r"C:\demos\a.dem")
        );
        assert_eq!(copied_from("dodstudio_chain_02", list), None);
        assert_eq!(copied_from("a", ""), None);
        // As Studio writes it.
        let paths = include_str!("../../../native/src/shared/paths.rs");
        for (name, value) in [
            ("CHAIN_SOURCES_FILE", COPIES_LIST),
            ("CHAIN_DEMO_PREFIX", COPY_PREFIX),
        ] {
            assert!(
                paths.contains(&format!("pub const {name}: &str = \"{value}\";")),
                "{name}"
            );
        }
    }
}
