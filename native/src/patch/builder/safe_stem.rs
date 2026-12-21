//! The playdemo-safe name of a demo copy Studio writes beside the game.

/// The room a stem leaves below the name budget: the 8 characters of the
/// "_preview" Launch Preview once added, kept so a demo's copy keeps the name
/// it already has on disk (#2269).
pub(crate) const NAME_ROOM: usize = 8;

/// Makes a demo stem safe as a `playdemo`/`viewdemo` target: the name of a
/// demo copy Studio writes beside the game (`source_copies`,
/// `protocol48_copies`), so the game always reaches it by name.
///
/// GoldSrc tokenizes its startup command line on whitespace and treats any
/// `+`/`-` prefixed token as the start of a new launch parm, so an embedded
/// hyphen (common in match-recorded demo names, e.g. "team1-vs-team2")
/// silently truncates a launch-line `+viewdemo` target at the first one
/// instead of failing loudly. Confirmed live: a source stem of
/// "wsod25-po_r3_sf-..." loaded as bare "wsod25". Launch-line
/// playdemo/viewdemo targets may also need to stay under ~40 characters: the
/// console takes longer names, but the launch line is untested
/// (docs/goldsrc_dod_quirks.md, #376). Both constraints are enforced here,
/// once, where a copy's file name is chosen.
pub fn playdemo_safe_stem(raw: &str) -> String {
    // A few characters under the documented ~40 char limit, not right at it,
    // less [`NAME_ROOM`].
    const BUDGET: usize = 36;
    const BASE_BUDGET: usize = BUDGET - NAME_ROOM;

    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.len() <= BASE_BUDGET {
        return sanitized;
    }
    // Too long even after sanitizing — truncate, but append a hash of the
    // *original* stem so two long names sharing a prefix don't collide onto
    // the same output file.
    let hash_suffix = format!(
        "_{:08x}",
        crate::utils::demo_hasher::fnv1a_hash(raw.as_bytes()) as u32
    );
    let keep = BASE_BUDGET.saturating_sub(hash_suffix.len());
    format!("{}{}", &sanitized[..keep], hash_suffix)
}
