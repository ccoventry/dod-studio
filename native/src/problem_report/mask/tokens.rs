//! Sign-in tokens and keys in a crash dump or a log that show what they are
//! by how they start, wherever they stand and whatever their name.

use super::Ticker;
use super::units::{Units, Width, is_name_unit};

/// How a service's keys start, and the fewest characters after it: enough
/// that no word or file's name in a log is taken for one.
const KEY_STARTS: [(&str, usize); 23] = [
    ("sk-", 32),
    ("sk_live_", 16),
    ("sk_test_", 16),
    ("rk_live_", 16),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("github_pat_", 30),
    ("glpat-", 16),
    ("xoxa-", 16),
    ("xoxb-", 16),
    ("xoxp-", 16),
    ("xoxr-", 16),
    ("xoxs-", 16),
    ("xapp-", 16),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 30),
    ("hf_", 30),
    ("npm_", 30),
    ("ya29.", 20),
];

/// How a JSON Web Token starts (`{"` and `{ "` in its encoding), which
/// Steam's sign-ins and many services use: three parts joined by full stops.
const WEB_TOKEN_STARTS: [&str; 2] = ["eyJ", "eyA"];

/// The fewest characters in each of a web token's first two parts.
const MIN_WEB_TOKEN_PART: usize = 10;

/// What a web request names its token with.
const BEARER: &str = "Bearer ";
const MIN_BEARER_TOKEN: usize = 16;

/// Whether `unit` can be in a token.
fn is_token_unit(unit: u16) -> bool {
    is_name_unit(unit)
}

/// The offset past `literal` at `at` in the same case, or `None`.
fn match_exactly(units: &Units<'_>, at: usize, literal: &str) -> Option<usize> {
    let step = units.width.bytes();
    literal.bytes().enumerate().try_fold(at, |_, (k, want)| {
        let pos = at + k * step;
        (units.get(pos)? == u16::from(want)).then_some(pos + step)
    })
}

/// The offset past the run of units from `at` that `belongs` takes, and how
/// many there are.
fn run(units: &Units<'_>, at: usize, belongs: impl Fn(u16) -> bool) -> (usize, usize) {
    let step = units.width.bytes();
    let mut end = at;
    while units.get(end).is_some_and(&belongs) {
        end += step;
    }
    (end, (end - at) / step)
}

fn key_end(units: &Units<'_>, at: usize) -> Option<usize> {
    KEY_STARTS.iter().find_map(|(start, min)| {
        let (end, len) = run(units, match_exactly(units, at, start)?, is_token_unit);
        (len >= *min).then_some(end)
    })
}

fn web_token_end(units: &Units<'_>, at: usize) -> Option<usize> {
    let step = units.width.bytes();
    WEB_TOKEN_STARTS
        .iter()
        .find_map(|start| match_exactly(units, at, start))?;
    let full_stop = Some(u16::from(b'.'));
    let (first_end, first) = run(units, at, is_token_unit);
    if first < MIN_WEB_TOKEN_PART || units.get(first_end) != full_stop {
        return None;
    }
    let (second_end, second) = run(units, first_end + step, is_token_unit);
    if second < MIN_WEB_TOKEN_PART {
        return None;
    }
    // The signature: a dump can have lost it.
    if units.get(second_end) != full_stop {
        return Some(second_end);
    }
    Some(run(units, second_end + step, is_token_unit).0)
}

/// Where the token after a `Bearer ` at `at` starts and ends.
fn bearer_token(units: &Units<'_>, at: usize) -> Option<(usize, usize)> {
    let start = match_exactly(units, at, BEARER)?;
    let (end, len) = run(units, start, |u| {
        is_token_unit(u) || u8::try_from(u).is_ok_and(|b| b".~+/=".contains(&b))
    });
    (len >= MIN_BEARER_TOKEN).then_some((start, end))
}

/// Masks every token and key. Returns how many.
pub(super) fn mask_tokens(units: &mut Units<'_>, ticker: &mut Ticker<'_>) -> usize {
    let step = units.width.bytes();
    let mut starts = [false; 256];
    let literals = KEY_STARTS.iter().map(|(start, _)| *start);
    for literal in literals.chain(WEB_TOKEN_STARTS).chain([BEARER]) {
        starts[usize::from(literal.as_bytes()[0])] = true;
    }
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let can_start = starts[usize::from(units.bytes[at])]
            && (units.width == Width::Narrow || units.bytes.get(at + 1) == Some(&0))
            && !units.before(at).is_some_and(is_token_unit);
        let found = can_start
            .then(|| {
                key_end(units, at)
                    .or_else(|| web_token_end(units, at))
                    .map(|end| (at, end))
                    .or_else(|| bearer_token(units, at))
            })
            .flatten();
        match found {
            Some((start, end)) => {
                units.mask_run(start, (end - start) / step);
                masked += 1;
                at = end;
            }
            None => at += 1,
        }
    }
    masked
}
