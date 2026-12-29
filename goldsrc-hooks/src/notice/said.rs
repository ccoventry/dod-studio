//! A problem as it is said: its words, on one line, and what tells it from
//! another. One about a demo names it, the same way everywhere.

/// The most letters of a demo's name a line has: a longer one is cut in the
/// middle, since demo names differ at either end.
const NAME_ROOM: usize = 40;

/// One problem's words.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Said {
    /// What it says, on one line: a notice has one, and so has the pipe.
    pub(crate) text: String,
    /// The demo it is about, as its whole path in small letters, or empty.
    /// Two demos whose cut names read the same are still two.
    demo: String,
}

impl Said {
    /// `text`, about the demo started as `name`, whose file name goes in
    /// front of it. `None` when that isn't known (`timedemo` keeps none).
    pub(crate) fn of_demo(name: Option<&str>, text: &str) -> Self {
        match name {
            Some(name) => Self::of_file(name, &crate::demo_damage::demo_file_path(name), text),
            None => text.into(),
        }
    }

    /// [`Said::of_demo`] with the demo's `path` worked out.
    pub(super) fn of_file(name: &str, path: &str, text: &str) -> Self {
        let short = crate::studio_panel::short_demo_name(name, NAME_ROOM);
        if short.is_empty() {
            return text.into();
        }
        Self {
            text: one_line(&format!("{short}: {text}")),
            demo: path.to_lowercase(),
        }
    }
}

impl From<&str> for Said {
    fn from(text: &str) -> Self {
        Self {
            text: one_line(text),
            demo: String::new(),
        }
    }
}

impl From<&String> for Said {
    fn from(text: &String) -> Self {
        text.as_str().into()
    }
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
            Said::of_file("a.dem", &path.to_uppercase(), "x")
        );
    }
}
