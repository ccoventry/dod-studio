//! Whose grenade `ds_spec_grenade_cam`'s value asks for.

/// The highest player number.
const MAX_PLAYERS: i32 = 32;

/// What the value asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Off,
    /// The player being watched.
    Watched,
    Anyone,
    /// `#5`: the player with this number.
    Number(i32),
    /// Part of a player's name, or all of it.
    Name(String),
    /// A bare number past the two choices, which could mean either.
    BareNumber(String),
}

pub fn parse(text: &str) -> Ask {
    let text = text.trim();
    match text {
        "" | "0" => return Ask::Off,
        "1" => return Ask::Watched,
        "2" => return Ask::Anyone,
        _ => {}
    }
    if let Some(number) = text.strip_prefix('#').and_then(|n| n.parse().ok())
        && (1..=MAX_PLAYERS).contains(&number)
    {
        return Ask::Number(number);
    }
    // `f32` reads "nan" and "inf" too, which are names.
    if text.parse::<f32>().is_ok() && text.contains(|c: char| c.is_ascii_digit()) {
        return Ask::BareNumber(text.to_string());
    }
    Ask::Name(text.to_string())
}

/// The players a name fits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fit {
    One(i32),
    Nobody,
    /// More than one, and none of them by that whole name.
    Several(Vec<i32>),
}

/// Whether `number` is still a player `wanted` fits, so a name already found
/// stays on them, and is looked for again once they left that number.
pub fn still_fits(players: &[(i32, String)], wanted: &str, number: i32) -> bool {
    let wanted = wanted.to_lowercase();
    players
        .iter()
        .any(|(n, name)| *n == number && name.to_lowercase().contains(&wanted))
}

/// The player `wanted` names: the one with exactly that name, upper and lower
/// case alike, or the only one whose name has it in it.
pub fn fit(players: &[(i32, String)], wanted: &str) -> Fit {
    let wanted = wanted.to_lowercase();
    let those = |fits: &dyn Fn(&str) -> bool| -> Vec<i32> {
        players
            .iter()
            .filter(|(_, name)| fits(&name.to_lowercase()))
            .map(|(number, _)| *number)
            .collect()
    };
    let mut found = those(&|name| name == wanted);
    if found.is_empty() {
        found = those(&|name| name.contains(&wanted));
    }
    match found[..] {
        [] => Fit::Nobody,
        [one] => Fit::One(one),
        _ => Fit::Several(found),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_value_is_off_watched_anyone_or_a_player() {
        assert_eq!(parse(""), Ask::Off);
        assert_eq!(parse("0"), Ask::Off);
        assert_eq!(parse("1"), Ask::Watched);
        assert_eq!(parse(" 2 "), Ask::Anyone);
        assert_eq!(parse("#2"), Ask::Number(2));
        assert_eq!(parse("#32"), Ask::Number(32));
        assert_eq!(parse("m00cat"), Ask::Name("m00cat".into()));
        // Nobody has number 33, so it can only be a name.
        assert_eq!(parse("#33"), Ask::Name("#33".into()));
        assert_eq!(parse("5"), Ask::BareNumber("5".into()));
        assert_eq!(parse("1.0"), Ask::BareNumber("1.0".into()));
        for name in ["inf", "NaN", "infinity"] {
            assert_eq!(parse(name), Ask::Name(name.into()));
        }
    }

    #[test]
    fn part_of_a_name_is_enough_when_it_fits_one_player() {
        let players: Vec<(i32, String)> = [(3, "dicE m00cat"), (5, "dicE element"), (9, "dicE")]
            .map(|(n, name)| (n, name.to_string()))
            .to_vec();
        assert_eq!(fit(&players, "M00CAT"), Fit::One(3));
        assert_eq!(fit(&players, "dice"), Fit::One(9), "that whole name");
        assert_eq!(fit(&players, "dicE e"), Fit::One(5));
        assert_eq!(fit(&players, "e"), Fit::Several(vec![3, 5, 9]));
        assert_eq!(fit(&players, "nobody"), Fit::Nobody);
    }

    #[test]
    fn a_name_is_looked_for_again_once_its_player_left_the_number() {
        let players = [(3, "dicE m00cat".to_string()), (5, "other".to_string())];
        assert!(still_fits(&players, "M00cat", 3));
        // They came back as number 5, and someone else has number 3.
        let players = [(3, "other".to_string()), (5, "dicE m00cat".to_string())];
        assert!(!still_fits(&players, "m00cat", 3));
        assert!(!still_fits(&players[1..], "m00cat", 3), "nobody has it");
    }
}
