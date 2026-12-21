use crate::localization::translate_key;
use dod::Weapon;

/// Every `Weapon` variant paired with the `weapon.*` loc-file key that names
/// it in `localizations/dod_studio_english.txt`. The single list both
/// [`weapon_display_name`] and [`all_weapon_display_names`] draw from, so a
/// resolved name can never disagree with itself between the two.
const WEAPON_KEYS: &[(Weapon, &str)] = &[
    (Weapon::Unknown, "weapon.unknown"),
    (Weapon::Kabar, "weapon.kabar"),
    (Weapon::GermanKnife, "weapon.germanknife"),
    (Weapon::M1911, "weapon.m1911"),
    (Weapon::Luger, "weapon.luger"),
    (Weapon::Garand, "weapon.garand"),
    (Weapon::ScopedK98, "weapon.scopedk98"),
    (Weapon::Thompson, "weapon.thompson"),
    (Weapon::Stg44, "weapon.stg44"),
    (Weapon::Springfield, "weapon.springfield"),
    (Weapon::K98, "weapon.k98"),
    (Weapon::Bar, "weapon.bar"),
    (Weapon::Mp40, "weapon.mp40"),
    (Weapon::Mk2Grenade, "weapon.mk2grenade"),
    (Weapon::StickGrenade, "weapon.stickgrenade"),
    (Weapon::Mg42, "weapon.mg42"),
    (Weapon::Browning30Cal, "weapon.browning30cal"),
    (Weapon::Spade, "weapon.spade"),
    (Weapon::M1Carbine, "weapon.m1carbine"),
    (Weapon::Mg34, "weapon.mg34"),
    (Weapon::GreaseGun, "weapon.greasegun"),
    (Weapon::Fg42, "weapon.fg42"),
    (Weapon::K43, "weapon.k43"),
    (Weapon::LeeEnfield, "weapon.leeenfield"),
    (Weapon::Sten, "weapon.sten"),
    (Weapon::Bren, "weapon.bren"),
    (Weapon::Webley, "weapon.webley"),
    (Weapon::Bazooka, "weapon.bazooka"),
    (Weapon::Panzerschreck, "weapon.panzerschreck"),
    (Weapon::Piat, "weapon.piat"),
    (Weapon::Mortar, "weapon.mortar"),
    (Weapon::ScopedFg42, "weapon.scopedfg42"),
    (Weapon::M1A1Carbine, "weapon.m1a1carbine"),
    (Weapon::K98Bayonet, "weapon.k98bayonet"),
    (Weapon::ScopedLeeEnfield, "weapon.scopedleeenfield"),
    (Weapon::MillsBomb, "weapon.millsbomb"),
    (Weapon::BritishKnife, "weapon.britishknife"),
    (Weapon::ButtStock, "weapon.buttstock"),
    (Weapon::EnfieldBayonet, "weapon.enfieldbayonet"),
];

/// The word a highlight's timeline shows for a kill with no weapon name,
/// here so both the Highlights page (`native::messages::highlights::
/// WEAPON_UNKNOWN`, which points at this) and the in-game Highlights tab
/// (`goldsrc-hooks`' `Streak::new`, which can't reach `native`) use it
/// (#2203). The same word as Studio's `STRINGS.ANALYZER.WEAPON_UNKNOWN`: all
/// three are tested on `test-fixtures/streak_visuals.json`.
pub const WEAPON_UNKNOWN: &str = "Unknown";

/// A kill's weapon name as a highlight's timeline writes it: a `Weapon::`
/// prefix dropped, the name trimmed, and [`WEAPON_UNKNOWN`] for a kill with
/// none, never a blank between two commas (#2173). The one Rust copy, so the
/// Highlights page (`CaptureStreak::update_visuals`) and the in-game
/// Highlights tab (`Streak::new`) can't drift apart (#2203).
pub fn weapon_label(name: &str) -> &str {
    match name.strip_prefix("Weapon::").unwrap_or(name).trim() {
        "" => WEAPON_UNKNOWN,
        name => name,
    }
}

/// Resolves a weapon's real display name from the loc files (e.g.
/// `ScopedK98` -> "Scoped K98"). The single source of truth for weapon
/// text — `native::patch::scanner`'s kill-streak timeline and the frontend's
/// weapon tables (via [`all_weapon_display_names`]) both go through this
/// instead of independently deriving a name, which is what let the same
/// weapon show different text in different panes (issue #34).
///
/// Where no loc file can be found (the in-game DLL runs from `hl.exe`'s
/// folder, nowhere near `localizations/`), the English names built in here
/// stand in, rather than an empty name (#573).
pub fn weapon_display_name(weapon: &Weapon) -> String {
    WEAPON_KEYS
        .iter()
        .find(|(w, _)| w == weapon)
        .and_then(|(_, key)| translate_key(key).or_else(|| built_in_english(key)))
        .unwrap_or_default()
}

/// Studio's own English names, built in.
const ENGLISH: &str = include_str!("../../localizations/dod_studio_english.txt");

/// `key`'s English name from the built-in copy: the line `"key"  "Name"`.
fn built_in_english(key: &str) -> Option<String> {
    let quoted = format!("\"{key}\"");
    ENGLISH
        .lines()
        .find_map(|line| line.trim().strip_prefix(&quoted))
        .map(|rest| rest.trim().trim_matches('"').to_string())
        .filter(|name| !name.is_empty())
}

/// Every weapon's raw JSON tag (as serde serializes a bare `Weapon` value,
/// e.g. `"ScopedK98"` — identical to `Debug`'s output for a unit variant,
/// since `Weapon` carries no `#[serde(rename...)]`) mapped to its resolved
/// display name. Meant to be shipped to the frontend once (e.g. over a Tauri
/// command) so it can look up the same names `weapon_display_name` produces
/// without duplicating the loc-key table in JS.
pub fn all_weapon_display_names() -> std::collections::HashMap<String, String> {
    WEAPON_KEYS
        .iter()
        .map(|(w, key)| (format!("{:?}", w), translate_key(key).unwrap_or_default()))
        .collect()
}

#[cfg(test)]
mod built_in_tests {
    use super::*;

    #[test]
    fn every_weapon_has_a_built_in_english_name() {
        for (weapon, key) in WEAPON_KEYS {
            assert!(built_in_english(key).is_some(), "{weapon:?} ({key})");
        }
        assert_eq!(
            built_in_english("weapon.stickgrenade").as_deref(),
            Some("Stick")
        );
        // A key that is a prefix of another must not match it.
        assert_eq!(built_in_english("weapon.k98").as_deref(), Some("K98"));
        assert_eq!(built_in_english("weapon.no_such"), None);
    }

    #[test]
    fn weapon_label_cleans_a_name_and_names_a_missing_one_unknown() {
        assert_eq!(weapon_label("K98"), "K98");
        assert_eq!(weapon_label("Weapon::ScopedK98"), "ScopedK98");
        assert_eq!(weapon_label("  Thompson "), "Thompson");
        assert_eq!(weapon_label(""), WEAPON_UNKNOWN);
        assert_eq!(weapon_label("   "), WEAPON_UNKNOWN);
        assert_eq!(weapon_label("Weapon::"), WEAPON_UNKNOWN);
    }
}
