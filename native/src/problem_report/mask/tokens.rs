//! Sign-in tokens and keys in a crash dump or a log that show what they are
//! by how they start, wherever they stand and whatever their name.

use super::Ticker;
use super::units::{Units, Width, follows_an_encoded_character, is_name_unit, run_end};

/// How a service's keys start, and the fewest characters after it: enough
/// that no word or file's name in a log is taken for one.
const KEY_STARTS: [(&str, usize); 20] = [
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
    ("AIza", 30),
    ("hf_", 30),
    ("npm_", 30),
    ("ya29.", 20),
];

/// How the keys of a few AI services start. A demo can start the same way
/// (`sk-gaming-vs-...`), so the rest has to mix capitals, small letters and
/// digits too.
const MIXED_KEY_START: (&str, usize) = ("sk-", 32);

/// How an Amazon key starts, before exactly this many capitals and digits.
const AMAZON_KEY_STARTS: [&str; 2] = ["AKIA", "ASIA"];
const AMAZON_KEY_REST: usize = 16;

/// How a JSON Web Token starts (`{"` and `{ "` in its encoding), which
/// Steam's sign-ins and many services use: three parts joined by full stops.
const WEB_TOKEN_STARTS: [&str; 2] = ["eyJ", "eyA"];

/// The fewest characters in each of a web token's first two parts.
const MIN_WEB_TOKEN_PART: usize = 10;

/// What a web request's token or its user's name and password come after, in
/// any case. `Bearer` also stands alone, and is a word too, so what follows it
/// there has to be long and hold more than small letters.
const AUTHORIZATION: &str = "authorization";
const SCHEMES: [&str; 3] = ["bearer ", "basic ", "token "];
const MIN_AUTHORIZATION: usize = 8;
const MIN_BEARER_TOKEN: usize = 16;
/// The most `=` that end a value in Base64.
const MAX_PADDING: usize = 2;

/// The offset past `literal` at `at` in the same case, or `None`.
fn match_exactly(units: &Units<'_>, at: usize, literal: &str) -> Option<usize> {
    let step = units.width.bytes();
    literal.bytes().enumerate().try_fold(at, |_, (k, want)| {
        let pos = at + k * step;
        (units.get(pos)? == u16::from(want)).then_some(pos + step)
    })
}

/// The offset past `literal`, which is in small letters, at `at` in any case,
/// or `None`.
fn match_any_case(units: &Units<'_>, at: usize, literal: &str) -> Option<usize> {
    let step = units.width.bytes();
    literal.bytes().enumerate().try_fold(at, |_, (k, want)| {
        let pos = at + k * step;
        (units.folded_at(pos)? == u32::from(want)).then_some(pos + step)
    })
}

/// Whether a unit from `at` to `end` is ASCII and `is_wanted` takes it.
fn holds(units: &Units<'_>, at: usize, end: usize, is_wanted: impl Fn(&u8) -> bool) -> bool {
    (at..end)
        .step_by(units.width.bytes())
        .filter_map(|k| units.get(k).and_then(|u| u8::try_from(u).ok()))
        .any(|b| is_wanted(&b))
}

fn key_end(units: &Units<'_>, at: usize) -> Option<usize> {
    let rest = |start: &str| {
        let from = match_exactly(units, at, start)?;
        let end = run_end(units, from, usize::MAX, is_name_unit);
        Some((from, end, (end - from) / units.width.bytes()))
    };
    let by_length = KEY_STARTS
        .iter()
        .find_map(|(start, min)| rest(start).filter(|(_, _, len)| len >= min));
    let mixed = || {
        rest(MIXED_KEY_START.0).filter(|&(from, end, len)| {
            len >= MIXED_KEY_START.1
                && holds(units, from, end, u8::is_ascii_uppercase)
                && holds(units, from, end, u8::is_ascii_lowercase)
                && holds(units, from, end, u8::is_ascii_digit)
        })
    };
    let amazon = || {
        AMAZON_KEY_STARTS.iter().find_map(|start| {
            rest(start).filter(|&(from, end, len)| {
                len == AMAZON_KEY_REST
                    && !holds(units, from, end, |b| {
                        !(b.is_ascii_uppercase() || b.is_ascii_digit())
                    })
            })
        })
    };
    by_length
        .or_else(mixed)
        .or_else(amazon)
        .map(|(_, end, _)| end)
}

fn web_token_end(units: &Units<'_>, at: usize) -> Option<usize> {
    let step = units.width.bytes();
    WEB_TOKEN_STARTS
        .iter()
        .find_map(|start| match_exactly(units, at, start))?;
    let full_stop = Some(u16::from(b'.'));
    // The end of a part, when it is long enough or its piece of memory ends
    // in it.
    let part_end = |from: usize| {
        let end = run_end(units, from, usize::MAX, is_name_unit);
        let is_a_part = (end - from) / step >= MIN_WEB_TOKEN_PART;
        (is_a_part || units.get(end).is_none()).then_some(end)
    };
    let first_end = part_end(at)?;
    if units.get(first_end) != full_stop {
        // Only the first part, which holds no secret, is there.
        return None;
    }
    let second_end = part_end(first_end + step)?;
    // The signature: a dump can have lost it.
    if units.get(second_end) != full_stop {
        return Some(second_end);
    }
    Some(run_end(units, second_end + step, usize::MAX, is_name_unit))
}

/// Where what follows an `Authorization:` or a `Bearer ` at `at` starts and
/// ends.
fn authorization(units: &Units<'_>, at: usize) -> Option<(usize, usize)> {
    let step = units.width.bytes();
    let credentials_end = |from: usize| {
        let end = run_end(units, from, usize::MAX, |u| {
            is_name_unit(u) || u8::try_from(u).is_ok_and(|b| b".~+/".contains(&b))
        });
        run_end(units, end, MAX_PADDING, |u| u == u16::from(b'='))
    };
    let is_no_word = |from: usize, end: usize| {
        holds(units, from, end, |b| {
            b.is_ascii_digit() || b.is_ascii_uppercase()
        })
    };
    if let Some(header_end) = match_any_case(units, at, AUTHORIZATION) {
        let value = run_end(units, header_end, usize::MAX, |u| {
            u8::try_from(u).is_ok_and(|b| b"\"' :=\t".contains(&b))
        });
        if !holds(units, header_end, value, |b| matches!(b, b':' | b'=')) {
            return None;
        }
        let scheme_end = SCHEMES
            .iter()
            .find_map(|scheme| match_any_case(units, value, scheme));
        let from = scheme_end.unwrap_or(value);
        let end = credentials_end(from);
        let is_long = (end - from) / step >= MIN_AUTHORIZATION;
        return (is_long && (scheme_end.is_some() || is_no_word(from, end))).then_some((from, end));
    }
    let from = match_any_case(units, at, SCHEMES[0])?;
    let end = credentials_end(from);
    let is_a_token = (end - from) / step >= MIN_BEARER_TOKEN && is_no_word(from, end);
    is_a_token.then_some((from, end))
}

/// Masks every token and key. Returns how many.
pub(super) fn mask_tokens(units: &mut Units<'_>, ticker: &mut Ticker<'_>) -> usize {
    let step = units.width.bytes();
    let mut starts = [false; 256];
    let exact = KEY_STARTS
        .iter()
        .map(|(start, _)| *start)
        .chain([MIXED_KEY_START.0])
        .chain(AMAZON_KEY_STARTS)
        .chain(WEB_TOKEN_STARTS);
    for literal in exact {
        starts[usize::from(literal.as_bytes()[0])] = true;
    }
    for literal in [AUTHORIZATION, SCHEMES[0]] {
        let first = literal.as_bytes()[0];
        starts[usize::from(first)] = true;
        starts[usize::from(first.to_ascii_uppercase())] = true;
    }
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let can_start = starts[usize::from(units.bytes[at])]
            && (units.width == Width::Narrow || units.bytes.get(at + 1) == Some(&0))
            && (!units.before(at).is_some_and(is_name_unit)
                || follows_an_encoded_character(units, at));
        let found = can_start
            .then(|| {
                key_end(units, at)
                    .or_else(|| web_token_end(units, at))
                    .map(|end| (at, end))
                    .or_else(|| authorization(units, at))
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
