//! The user's own folder name in a crash dump's paths: masked after the
//! folder that holds the profile, its drive, or this PC's name, and before
//! `@<PC>`. Whatever folder stands right before `\AppData` is a profile's,
//! whole or cut off, so it goes too: a piece of memory can start in the middle
//! of a path.

use super::units::{
    Units, Width, encoded_separators, first_units, is_word_unit, match_literal, match_separators,
    name_patterns, separators_before, unit_is,
};
use super::{Mode, Ticker};
use crate::problem_report::identity::{Identity, USERS_FOLDER, flattened, percent_encoded};

/// The folder in every profile that programs keep their data in.
const PROFILE_DATA_FOLDER: &str = "AppData";

/// The longest folder name looked for before [`PROFILE_DATA_FOLDER`].
const MAX_FOLDER_UNITS: usize = 255;

/// A folder (or drive, or PC name) a profile's name follows in a path.
struct Lead {
    units: Vec<u16>,
    /// Whether the lead must start a word and the name end one. `Users` is
    /// a profiles folder wherever it stands and masking a little too much
    /// after it is harmless; after any other word a name that only starts
    /// a longer word would spoil unrelated file names (`allies.wad` for a
    /// profile named `Al`, #1621).
    whole_words: bool,
    /// Whether the name follows the lead straight away, flattened (`E--`
    /// starts `E--<name>-Repos` for a profile right on drive `E:`), rather
    /// than after separators.
    name_follows: bool,
}

/// How a lead is written before the name that follows it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeadForm {
    /// Separators after the lead (`\Users\`, `/Users//`, `Users%5C`).
    Path,
    /// A path flattened into one folder name with `-` for each separator
    /// (`c--Users-<name>-Repos`), as some tools name a folder after a path.
    Flattened,
}

/// What the path pass looks for, in one width.
pub(super) struct PathTargets {
    leads: Vec<Lead>,
    /// The profile's name, its short name, their ANSI and case forms and
    /// URL-encoded forms; longest first, so a name that starts like a
    /// shorter one is masked whole.
    names: Vec<Vec<u16>>,
    /// The names as a flattened path writes them (`john-smith`): only
    /// after a flattened lead.
    flat_names: Vec<Vec<u16>>,
    /// This PC's name, for `<name>@<PC>`.
    pc: Option<Vec<u16>>,
    /// [`PROFILE_DATA_FOLDER`], in a dump: in a log the text before it can be
    /// a sentence, and no path there has lost its start.
    data_folder: Option<Vec<u16>>,
}

impl PathTargets {
    pub(super) fn new(identity: &Identity, width: Width, mode: Mode) -> Self {
        Self {
            leads: leads(identity, width),
            names: own_names(identity, width),
            flat_names: flat_names(identity, width),
            pc: identity.computer_name.as_deref().map(|pc| width.encode(pc)),
            data_folder: (mode == Mode::Dump).then(|| width.encode(PROFILE_DATA_FOLDER)),
        }
    }
}

/// `Users`, the folder a profile kept elsewhere sits in (and its short
/// name), the drive a profile kept right on it sits on, and this PC's name
/// (`<PC>\<name>`).
fn leads(identity: &Identity, width: Width) -> Vec<Lead> {
    let mut leads = vec![Lead {
        units: width.encode(USERS_FOLDER),
        whole_words: false,
        name_follows: false,
    }];
    let strict = |units| Lead {
        units,
        whole_words: true,
        name_follows: false,
    };
    if let Some(home) = identity.home_folder() {
        leads.extend(
            name_patterns(home, identity.home_ansi.as_deref(), width)
                .into_iter()
                .map(strict),
        );
    }
    if let Some(short) = identity.home_short.as_deref() {
        leads.extend(name_patterns(short, None, width).into_iter().map(strict));
    }
    leads.extend(identity.profile_drive().map(|d| strict(width.encode(d))));
    for drive in identity.profile_drive_leads() {
        leads.extend(name_patterns(&drive, None, width).into_iter().map(strict));
    }
    leads.extend(identity.profile_drive_flattened().map(|prefix| Lead {
        units: width.encode(&prefix),
        whole_words: true,
        name_follows: true,
    }));
    leads.extend(
        identity
            .computer_name
            .as_deref()
            .map(|pc| strict(width.encode(pc))),
    );
    leads
}

/// Every form of the profile's name and short name [`PathTargets::names`]
/// holds.
fn own_names(identity: &Identity, width: Width) -> Vec<Vec<u16>> {
    let mut names = Vec::new();
    let own = identity.profile_name();
    let forms = own
        .map(|n| (n, identity.ansi_name.as_deref()))
        .into_iter()
        .chain(identity.short_name.as_deref().map(|s| (s, None)));
    for (name, ansi) in forms {
        names.extend(name_patterns(name, ansi, width));
        // Each case form encoded: `%C3%A9` and `%C3%89` differ in their
        // digits, not only in case.
        for form in [name.to_string(), name.to_lowercase(), name.to_uppercase()] {
            if let Some(encoded) = percent_encoded(&form) {
                names.extend(name_patterns(&encoded, None, width));
            }
        }
    }
    names.sort();
    names.dedup();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names
}

/// The flattened forms of the profile's name and short name, where they
/// differ from the name.
fn flat_names(identity: &Identity, width: Width) -> Vec<Vec<u16>> {
    let mut names: Vec<Vec<u16>> = identity
        .profile_name()
        .into_iter()
        .chain(identity.short_name.as_deref())
        .filter_map(|n| {
            let flat = flattened(n);
            (flat != n).then(|| name_patterns(&flat, None, width))
        })
        .flatten()
        .collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names
}

/// The offset past the `-` that ends a lead (which runs from `at` to
/// `end`) in a path flattened into one folder name (`c--Users-<name>-`),
/// or `None`.
fn match_flattened(units: &Units<'_>, at: usize, end: usize) -> Option<usize> {
    let step = units.width.bytes();
    let after_dash = units.before(at) == Some(u16::from(b'-'));
    (after_dash && unit_is(units, end, b'-')).then_some(end + step)
}

/// Whether a match that ends at `end` ends a word.
fn ends_a_word(units: &Units<'_>, end: usize) -> bool {
    !units.get(end).is_some_and(is_word_unit)
}

/// The start and length (in units) of the user's own name that follows a
/// lead at `at`, or `None`.
fn name_after_lead(
    units: &Units<'_>,
    at: usize,
    targets: &PathTargets,
    encoded: &[Vec<u16>],
) -> Option<(usize, usize)> {
    // A URL-encoded separator (`%5C`) ends the word before, though its
    // last unit is a letter.
    let starts_word =
        !units.before(at).is_some_and(is_word_unit) || separators_before(units, at, encoded).1 > 0;
    targets.leads.iter().find_map(|lead| {
        if lead.whole_words && !starts_word {
            return None;
        }
        let end = match_literal(units, at, &lead.units)?;
        let (start, form) = if lead.name_follows {
            (end, LeadForm::Flattened)
        } else {
            match match_separators(units, end, encoded) {
                Some(start) => (start, LeadForm::Path),
                None => (match_flattened(units, at, end)?, LeadForm::Flattened),
            }
        };
        let flat: &[Vec<u16>] = if form == LeadForm::Flattened {
            &targets.flat_names
        } else {
            &[]
        };
        targets.names.iter().chain(flat).find_map(|name| {
            let name_end = match_literal(units, start, name)?;
            (!lead.whole_words || ends_a_word(units, name_end)).then_some((start, name.len()))
        })
    })
}

/// The length (in units) of the user's own name at `at` when `@<PC>`
/// follows it (`<name>@<PC>`), or `None`.
fn name_before_pc(units: &Units<'_>, at: usize, targets: &PathTargets) -> Option<usize> {
    let pc = targets.pc.as_ref()?;
    if units.before(at).is_some_and(is_word_unit) {
        return None;
    }
    let step = units.width.bytes();
    targets.names.iter().find_map(|name| {
        let end = match_literal(units, at, name)?;
        let pc_end = unit_is(units, end, b'@')
            .then(|| match_literal(units, end + step, pc))
            .flatten()?;
        ends_a_word(units, pc_end).then_some(name.len())
    })
}

/// Whether `unit` can be in a folder's name on Windows, and in one that a
/// variable's value or a list of folders holds.
fn is_folder_unit(unit: u16) -> bool {
    unit >= 0x20 && !u8::try_from(unit).is_ok_and(|b| b"\\/\"<>|:*?=;".contains(&b))
}

/// The start and length (in units) of the folder right before an `AppData`
/// folder at `at`, or `None` when there is none, it is a variable
/// (`%USERPROFILE%\AppData`) or it is masked already.
fn profile_before_data(
    units: &Units<'_>,
    at: usize,
    targets: &PathTargets,
    encoded: &[Vec<u16>],
) -> Option<(usize, usize)> {
    let data_end = match_literal(units, at, targets.data_folder.as_ref()?)?;
    let (end, separators) = separators_before(units, at, encoded);
    if separators == 0 || !ends_a_word(units, data_end) {
        return None;
    }
    let step = units.width.bytes();
    let mut start = end;
    let mut len = 0;
    while len < MAX_FOLDER_UNITS
        && units.before(start).is_some_and(is_folder_unit)
        && separators_before(units, start, encoded).1 == 0
    {
        start -= step;
        len += 1;
    }
    let is_a_variable = units.before(end) == Some(u16::from(b'%'));
    (len > 0 && !is_a_variable && !units.is_masked(start, len)).then_some((start, len))
}

/// The fewest units of the user's name masked where the rest is lost: fewer
/// can be the start or the end of any word.
const MIN_CUT_NAME_UNITS: usize = 3;

/// The start and length (in units) of what the end of a piece of memory left
/// of the user's name after a `Users` folder at `at`, or `None`.
fn cut_name_at_the_end(
    units: &Units<'_>,
    at: usize,
    targets: &PathTargets,
    encoded: &[Vec<u16>],
) -> Option<(usize, usize)> {
    let lead_ends = targets.leads.iter().filter(|lead| !lead.name_follows);
    lead_ends
        .filter_map(|lead| {
            let end = match_literal(units, at, &lead.units)?;
            match_separators(units, end, encoded)
        })
        .find_map(|start| {
            let len = (units.bytes.len() - start) / units.width.bytes();
            let is_a_start = |name: &Vec<u16>| {
                name.len() > len && match_literal(units, start, &name[..len]).is_some()
            };
            (len >= MIN_CUT_NAME_UNITS && targets.names.iter().any(is_a_start))
                .then_some((start, len))
        })
}

/// The length (in units) of what the start of a piece of memory left of the
/// user's name in a path (`ssler\Desktop`), or `None`.
fn cut_name_at_the_start(
    units: &Units<'_>,
    targets: &PathTargets,
    encoded: &[Vec<u16>],
) -> Option<usize> {
    targets.names.iter().find_map(|name| {
        (1..name.len())
            .map(|lost| &name[lost..])
            .take_while(|rest| rest.len() >= MIN_CUT_NAME_UNITS)
            .find(|rest| {
                match_literal(units, 0, rest)
                    .is_some_and(|end| match_separators(units, end, encoded).is_some())
            })
            .map(<[u16]>::len)
    })
}

/// Masks the user's own name wherever it follows a lead (see
/// [`PathTargets`]) or comes before `@<PC>`, and the folder right before
/// `\AppData`. Of a name that a piece of a dump cuts off it masks what is left.
/// Returns how many were masked.
pub(super) fn mask_profile_paths(
    units: &mut Units<'_>,
    targets: &PathTargets,
    ticker: &mut Ticker<'_>,
) -> usize {
    let width = units.width;
    let encoded = encoded_separators(width);
    let mut starts: Vec<&[u16]> = targets.leads.iter().map(|l| l.units.as_slice()).collect();
    starts.extend(targets.data_folder.as_deref());
    if targets.pc.is_some() {
        starts.extend(targets.names.iter().map(Vec::as_slice));
    }
    let firsts = first_units(&starts, width);
    let step = width.bytes();
    let mut masked = 0;
    let mut at = 0;
    if targets.data_folder.is_some()
        && let Some(len) = cut_name_at_the_start(units, targets, &encoded)
    {
        units.mask_run(0, len);
        masked += 1;
    }
    while at < units.bytes.len() {
        ticker.at(at);
        if !units.folded_at(at).is_some_and(|u| firsts.contains(&u)) {
            at += 1;
            continue;
        }
        let hit = name_after_lead(units, at, targets, &encoded)
            .or_else(|| name_before_pc(units, at, targets).map(|len| (at, len)))
            .or_else(|| profile_before_data(units, at, targets, &encoded))
            .or_else(|| cut_name_at_the_end(units, at, targets, &encoded));
        match hit {
            Some((start, len)) => {
                units.mask_run(start, len);
                masked += 1;
                // Never back: the folder before `AppData` ends before `at`.
                at = (start + len * step).max(at + 1);
            }
            // One byte on, not one unit: see [`Units`].
            None => at += 1,
        }
    }
    masked
}
