//! What `ds_spec_grenade_cam` prints: the lines, and which are notices.

use super::NAME;
use super::ride::News;
use super::whose::Fit;
use crate::commands::{console_notice, console_print};

pub const POV_LINE: &str = "works in HLTV demos. This is a player's own recording: type dem_forcehltv 1 and load it again to use it here";
pub const REVIEW_LINE: &str = "waits until the review is over";
pub const NOBODY_WATCHED_LINE: &str = "you're not watching a player, so nothing is followed until you do. Or use 2 for anyone, a name, or # and a player's number";

pub fn bare_number_line(number: i32) -> String {
    format!(
        "for a player's number put # in front, like #{number} (ds_hud_deathmsg players lists them)"
    )
}

pub fn no_such_number_line(text: &str) -> String {
    format!(
        "{text} isn't one of its values: 0 is off, 1 the player you're watching, 2 anyone, or type a player's name, or # and their number, #1 to #32"
    )
}

/// What the player asked for by name turned out to be. `called` names a
/// player for a line.
pub fn fit_line(wanted: &str, fit: &Fit, called: impl Fn(i32) -> String) -> String {
    match fit {
        Fit::One(number) => format!("waiting for {}'s next grenade", called(*number)),
        Fit::Nobody => format!("nobody called \"{wanted}\" is in this demo yet"),
        Fit::Several(numbers) => {
            let names: Vec<String> = numbers.iter().map(|n| called(*n)).collect();
            format!(
                "\"{wanted}\" fits {}; type more of the name",
                names.join(", ")
            )
        }
    }
}

/// What the console hears of `news`: only of a demo that can't say what
/// became of the grenade. An HLTV demo can leave one out too
/// (`docs/goldsrc_projectile_kills.md`).
pub fn news_line(news: &News) -> Option<&'static str> {
    match news {
        News::Lost { .. } => {
            Some("the demo has no blast for this grenade, so the view stays where it was last seen")
        }
        News::EndedUnseen { .. } => Some(
            "the demo doesn't show what became of this grenade after it was picked up, so the view stays here",
        ),
        News::Taken { .. }
        | News::TakenInHand { .. }
        | News::PickedUp { .. }
        | News::NotPickedUp { .. }
        | News::ThrownAgain { .. }
        | News::WentOff { .. } => None,
    }
}

/// Whose turn to speak it was: a reply goes without the tag a notice has
/// (`goldsrc-hooks/README.md`, "Console lines").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// The player has just typed the setting.
    Reply,
    /// It comes by itself, a demo loaded with the setting already on
    /// included.
    Notice,
}

impl Line {
    /// What a line about the value is: the value changed in this frame of a
    /// demo that was already playing in the one before, or it didn't.
    pub fn about_the_value(changed: bool, was_playing: bool) -> Self {
        if changed && was_playing {
            Self::Reply
        } else {
            Self::Notice
        }
    }

    pub fn print(self, text: &str) {
        let text = format!("{NAME}: {text}\n");
        match self {
            Self::Reply => console_print(&text),
            Self::Notice => console_notice(&text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::whose::{Ask, parse};
    use super::*;

    #[test]
    fn the_lines_say_what_to_do() {
        let called = |n: i32| format!("player {n}");
        assert!(fit_line("x", &Fit::Nobody, called).contains("\"x\""));
        let several = fit_line("dice", &Fit::Several(vec![3, 5]), called);
        assert!(several.contains("player 3, player 5"), "{several}");
        assert!(no_such_number_line("40").starts_with("40 "));
    }

    /// Every number the hint is given for works once typed as it says.
    #[test]
    fn the_number_hint_suggests_a_players_number() {
        for typed in 3..=32 {
            let Ask::BareNumber(number) = parse(&typed.to_string()) else {
                panic!("{typed} gets no hint");
            };
            let line = bare_number_line(number);
            let suggested = line.split("like ").nth(1).and_then(|s| s.split(' ').next());
            assert_eq!(suggested.map(parse), Some(Ask::Number(typed)), "{line}");
        }
    }

    #[test]
    fn the_console_hears_of_a_grenade_the_demo_loses_and_of_no_other() {
        assert!(news_line(&News::Lost { age: 5.9 }).is_some());
        assert!(news_line(&News::EndedUnseen { age: 5.9 }).is_some());
        for heard in [true, false] {
            assert_eq!(news_line(&News::WentOff { age: 5.1, heard }), None);
        }
        assert_eq!(news_line(&News::PickedUp { by: 3, age: 0.1 }), None);
        assert_eq!(news_line(&News::NotPickedUp { age: 0.1 }), None);
    }

    #[test]
    fn only_a_value_just_typed_is_answered_without_the_tag() {
        assert_eq!(Line::about_the_value(true, true), Line::Reply);
        // Set before the demo was loaded.
        assert_eq!(Line::about_the_value(true, false), Line::Notice);
        // The player asked for by name joined later.
        assert_eq!(Line::about_the_value(false, true), Line::Notice);
    }
}
