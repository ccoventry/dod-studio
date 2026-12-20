//! The environment variables in a crash dump that name the account, the
//! PC or the Steam sign-in: their values are masked.

use super::units::{Units, first_units, match_literal};
use super::{Mode, Ticker};

/// Environment variables whose values name the account, the PC or the
/// Steam sign-in. Matched in any case.
const ACCOUNT_VARIABLES: [&str; 9] = [
    "USERNAME=",
    "COMPUTERNAME=",
    "USERDOMAIN=",
    "USERDOMAIN_ROAMINGPROFILE=",
    "USERDNSDOMAIN=",
    "LOGONSERVER=",
    "CLIENTNAME=",
    STEAM_VARIABLES[0],
    STEAM_VARIABLES[1],
];

/// The variables whose value is the Steam sign-in the game ran under.
const STEAM_VARIABLES: [&str; 2] = ["SteamUser=", "SteamAppUser="];

/// A variable's value longer than this is not an environment entry: only
/// this much of it is masked.
const MAX_VALUE_UNITS: usize = 256;

/// What the variables pass found.
#[derive(Default)]
pub(super) struct Masked {
    /// How many values were masked.
    pub(super) count: usize,
    /// The Steam sign-ins the dump's own `SteamUser=` / `SteamAppUser=`
    /// held, read before they were masked: the account the game ran under,
    /// which need not be one this PC remembers now (#1621).
    pub(super) steam_logins: Vec<String>,
}

/// What ends a variable's value in text besides a control character: a
/// log names one in a URL's query or a sentence, not an environment block
/// (`?username=bob&map=dod_anzio`, #2156 review).
const TEXT_VALUE_ENDS: &[u8] = b" &;,\"'";

/// The number of units in a variable's value at `at`: up to its NUL, a
/// line break or any control character, and in text also up to one of
/// [`TEXT_VALUE_ENDS`]; at most [`MAX_VALUE_UNITS`].
fn value_len(units: &Units<'_>, at: usize, mode: Mode) -> usize {
    let step = units.width.bytes();
    let in_value = |u: u16| {
        u >= 0x20
            && !(mode == Mode::Text && u8::try_from(u).is_ok_and(|b| TEXT_VALUE_ENDS.contains(&b)))
    };
    (0..MAX_VALUE_UNITS)
        .take_while(|k| units.get(at + k * step).is_some_and(in_value))
        .count()
}

/// The value of `len` units at `at` as text, when it is printable ASCII
/// (a Steam account name always is).
fn ascii_value(units: &Units<'_>, at: usize, len: usize) -> Option<String> {
    let step = units.width.bytes();
    (0..len)
        .map(|k| {
            let unit = units.get(at + k * step)?;
            u8::try_from(unit)
                .ok()
                .filter(u8::is_ascii_graphic)
                .map(char::from)
        })
        .collect()
}

/// Masks the value of every [`ACCOUNT_VARIABLES`] entry, keeping the Steam
/// sign-ins it held.
pub(super) fn mask_account_variables(
    units: &mut Units<'_>,
    mode: Mode,
    ticker: &mut Ticker<'_>,
) -> Masked {
    let width = units.width;
    let variables: Vec<Vec<u16>> = ACCOUNT_VARIABLES.iter().map(|v| width.encode(v)).collect();
    let refs: Vec<&[u16]> = variables.iter().map(Vec::as_slice).collect();
    let firsts = first_units(&refs, width);
    let step = width.bytes();
    let mut found = Masked::default();
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        if !units.folded_at(at).is_some_and(|u| firsts.contains(&u)) {
            at += 1;
            continue;
        }
        let value_at = variables
            .iter()
            .enumerate()
            .find_map(|(i, v)| match_literal(units, at, v).map(|start| (i, start)));
        let len = value_at.map_or(0, |(_, start)| value_len(units, start, mode));
        match value_at {
            Some((i, start)) if len > 0 => {
                let is_steam = STEAM_VARIABLES.contains(&ACCOUNT_VARIABLES[i]);
                if is_steam
                    && let Some(login) = ascii_value(units, start, len)
                    && !found
                        .steam_logins
                        .iter()
                        .any(|l| l.eq_ignore_ascii_case(&login))
                {
                    found.steam_logins.push(login);
                }
                units.mask_run(start, len);
                found.count += 1;
                at = start + len * step;
            }
            _ => at += 1,
        }
    }
    found
}
