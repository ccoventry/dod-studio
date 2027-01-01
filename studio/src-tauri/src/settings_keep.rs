//! What a save of `settings.json` keeps that this build can't read (#1580).
//!
//! A newer Studio writes fields and values an older one doesn't know, and an
//! older build that saved only what it knows wiped them (switching the
//! update channel to stable is a downgrade). So the file as loaded is kept
//! beside the typed settings ([`KeptFields`]), and every save puts back:
//!
//! - fields this build doesn't have, at the top level and inside the nested
//!   tables a newer build extends (the Players table and its rows, the kill
//!   gaps, the command profiles), matched by key since the frontend rebuilds
//!   those from scratch;
//! - values this build can't parse (an enum value it doesn't have), which
//!   load as the default in their place: written back as they were until a
//!   save writes something else there.
//!
//! After each save the kept copy is what was written ([`KeptFields::saved`]),
//! so what the user replaced or removed stays gone.
//!
//! Only builds with this code protect the file; older ones drop what they
//! don't know.

use crate::settings_manager::AppSettings;
use serde::Deserialize;
use serde_json::{Map, Value};

/// The file as loaded, for the save to put back what this build drops.
#[derive(Debug, Clone, Default)]
pub struct KeptFields {
    raw: Map<String, Value>,
    unread: Vec<Unread>,
    /// The settings file couldn't be read at all, so these are a fresh
    /// install's settings (`defaults_for_existing_install`), until the player
    /// has been told (#1820).
    reset: bool,
    /// The same, until this version's copy of the user's own is set aside
    /// before a save (`settings_backup.rs`).
    reset_copy_due: bool,
}

/// A saved value this build couldn't parse, and what it loaded in its
/// place: a default, or nothing for an entry of a map (`pick_folders`).
#[derive(Debug, Clone)]
struct Unread {
    /// A JSON pointer into the settings object.
    path: String,
    saved: Value,
    stood_in: Option<Value>,
}

impl KeptFields {
    /// Where the unparsed values sit, for the activity log and the toast that
    /// says a setting shows its default (#1623).
    pub fn unread_paths(&self) -> Vec<&str> {
        self.unread.iter().map(|u| u.path.as_str()).collect()
    }

    /// Marks these settings as standing in for a file that couldn't be read.
    pub fn mark_reset(&mut self) {
        self.reset = true;
        self.mark_copy_due();
    }

    /// Marks these settings as not the user's last ones, which a copy may
    /// still hold, with nothing to tell the player: there is no settings file,
    /// as on a new install.
    pub fn mark_copy_due(&mut self) {
        self.reset_copy_due = true;
    }

    /// Whether `on_disk` is what these settings were last saved as.
    pub fn wrote(&self, on_disk: &[u8]) -> bool {
        !self.raw.is_empty()
            && serde_json::from_slice::<Map<String, Value>>(on_disk).is_ok_and(|m| m == self.raw)
    }

    /// Whether the next save still has this version's copy to keep from these
    /// settings, whether the player has been told of the reset or not.
    pub fn reset_copy_is_due(&self) -> bool {
        self.reset_copy_due
    }

    /// This version's copy is out of the way of these settings' saves.
    pub fn reset_copy_kept(&mut self) {
        self.reset_copy_due = false;
    }

    /// True the first time it is asked after [`Self::mark_reset`], for the
    /// toast that says the settings were reset (#1820); false after that.
    pub fn take_reset_notice(&mut self) -> bool {
        std::mem::take(&mut self.reset)
    }

    /// After a save of `written`: it is the copy later saves keep from, and
    /// an unparsed value a save replaced is no longer put back.
    pub fn saved(&mut self, written: &Value) {
        if let Value::Object(map) = written {
            self.raw = map.clone();
        }
        self.unread
            .retain(|u| written.pointer(&u.path) == Some(&u.saved));
    }
}

/// Reads a settings file; `None` when it isn't a JSON object. A value that
/// fails to parse doesn't fail the whole file: it loads as the default and
/// is kept for the save, and the rest loads as saved.
pub fn read(text: &str) -> Option<AppSettings> {
    let Ok(Value::Object(raw)) = serde_json::from_str::<Value>(text) else {
        return None;
    };
    let value = Value::Object(raw.clone());
    let (mut settings, unread) = match AppSettings::deserialize(&value) {
        Ok(settings) => (settings, Vec::new()),
        Err(_) => read_leniently(&raw)?,
    };
    settings.kept = KeptFields {
        raw,
        unread,
        reset: false,
        reset_copy_due: false,
    };
    Some(settings)
}

/// `value` as the file writes it: through its text, so an `f32` keeps its
/// short form (`0.05`, not `0.05000000074505806` as `to_value` widens it).
fn as_written<T: serde::Serialize>(value: &T) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&serde_json::to_string(value)?)
}

/// The defaults (`defaults_for_existing_install`), with each saved value laid
/// over them that still parses.
/// A value that doesn't is left as the default; inside an object (the
/// Players table) only the field that fails is. A field the file doesn't
/// have then gets its serde default, as the strict parse gives it, not
/// `Default`'s (a fresh install's, which starts the decal flush off, #1820,
/// where a file from before that setting keeps it on).
fn read_leniently(raw: &Map<String, Value>) -> Option<(AppSettings, Vec<Unread>)> {
    let mut root = as_written(&crate::settings_load::defaults_for_existing_install()).ok()?;
    let mut unread = Vec::new();
    overlay(&mut root, "", raw, &mut unread);
    let absent: Vec<String> = root
        .as_object()?
        .keys()
        .filter(|k| !raw.contains_key(*k))
        .cloned()
        .collect();
    for key in absent {
        let before = root.as_object_mut()?.remove(&key);
        if AppSettings::deserialize(&root).is_err()
            && let (Some(map), Some(before)) = (root.as_object_mut(), before)
        {
            map.insert(key, before);
        }
    }
    let settings = AppSettings::deserialize(&root).ok()?;
    Some((settings, unread))
}

fn overlay(root: &mut Value, at: &str, saved: &Map<String, Value>, unread: &mut Vec<Unread>) {
    for (key, value) in saved {
        let path = format!("{at}/{}", pointer_escape(key));
        let Some(Value::Object(parent)) = root.pointer_mut(at) else {
            return;
        };
        let before = parent.insert(key.clone(), value.clone());
        if AppSettings::deserialize(&*root).is_ok() {
            continue;
        }
        let Some(Value::Object(parent)) = root.pointer_mut(at) else {
            return;
        };
        match before {
            Some(stood_in @ Value::Object(_)) if value.is_object() => {
                parent.insert(key.clone(), stood_in);
                if let Value::Object(inner) = value {
                    overlay(root, &path, inner, unread);
                }
            }
            Some(stood_in) => {
                parent.insert(key.clone(), stood_in.clone());
                unread.push(Unread {
                    path,
                    saved: value.clone(),
                    stood_in: Some(stood_in),
                });
            }
            // An entry of a map (`pick_folders`) whose value doesn't parse:
            // a key a struct doesn't have never fails the parse.
            None => {
                parent.remove(key);
                unread.push(Unread {
                    path,
                    saved: value.clone(),
                    stood_in: None,
                });
            }
        }
    }
}

/// RFC 6901: `~` and `/` in a key.
fn pointer_escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// The pointer to a path's parent, and its last key unescaped.
fn split_pointer(path: &str) -> Option<(&str, String)> {
    let (parent, last) = path.rsplit_once('/')?;
    Some((parent, last.replace("~1", "/").replace("~0", "~")))
}

/// `settings` as the file's JSON, with what the load kept put back.
/// `on_disk` is the file as it is now: an installed Studio and a dev one
/// open at once share it, so fields the other one wrote since this load are
/// kept too, and the kept copy covers fields an older build dropped since.
pub fn to_value(settings: &AppSettings, on_disk: &str) -> Result<Value, serde_json::Error> {
    let mut out = as_written(settings)?;
    if let Ok(now @ Value::Object(_)) = serde_json::from_str::<Value>(on_disk) {
        keep_unknown_fields(&mut out, &now);
    }
    let raw = Value::Object(settings.kept.raw.clone());
    keep_unknown_fields(&mut out, &raw);
    for u in &settings.kept.unread {
        restore(&mut out, u);
    }
    Ok(out)
}

/// Puts an unparsed value back while what stands in its place is still what
/// the load gave it.
fn restore(out: &mut Value, u: &Unread) {
    match &u.stood_in {
        Some(stood_in) => {
            if let Some(now) = out.pointer_mut(&u.path)
                && now == stood_in
            {
                *now = u.saved.clone();
            }
        }
        None => {
            if let Some((parent, key)) = split_pointer(&u.path)
                && let Some(Value::Object(map)) = out.pointer_mut(parent)
                && !map.contains_key(&key)
            {
                map.insert(key, u.saved.clone());
            }
        }
    }
}

/// The nested objects whose keys are struct fields a newer build may add to,
/// as JSON pointers. Maps keyed by data (`pick_folders`) and free-form lists
/// (`render_presets`) are left out: the frontend sends those whole, and a key
/// missing there was removed. A test checks each one exists in the settings,
/// so a typo is not silent (#1623).
const KEPT_OBJECTS: &[&str] = &["/players", "/kill_gaps"];

/// The lists of rows a newer build may add fields to, as JSON pointers, with
/// what identifies a row.
const KEPT_ROW_LISTS: &[(&str, fn(&Value) -> Option<String>)] = &[
    ("/players/players", player_key),
    ("/command_profiles", profile_key),
];

fn keep_unknown_fields(out: &mut Value, raw: &Value) {
    copy_missing(out, raw);
    for path in KEPT_OBJECTS {
        if let (Some(table), Some(saved)) = (out.pointer_mut(path), raw.pointer(path)) {
            copy_missing(table, saved);
        }
    }
    for (path, key) in KEPT_ROW_LISTS {
        keep_in_rows(out.pointer_mut(path), raw.pointer(path), *key);
    }
}

/// Adds the keys of `saved` that `out` lacks: `out` is this build's whole
/// struct, so a key it lacks is one this build doesn't have.
fn copy_missing(out: &mut Value, saved: &Value) {
    let (Some(out), Some(saved)) = (out.as_object_mut(), saved.as_object()) else {
        return;
    };
    for (key, value) in saved {
        if !out.contains_key(key) {
            out.insert(key.clone(), value.clone());
        }
    }
}

/// [`copy_missing`] for each row of a list, from the saved row with the
/// same key: the n-th row with a key takes from the n-th saved row with it.
/// A row added since has none to take from, and a row whose key changed
/// (a corrected SteamID, a renamed profile) loses its unknown fields. A key
/// that several rows share is matched only while the current list has at
/// least as many of them as the saved one: after one was removed there is no
/// telling which is which, and a field on the wrong row is worse than a lost
/// one. A row added since is appended, so the older ones keep their order and
/// their fields (#1623). A swap of two such rows can't be seen without row
/// ids.
fn keep_in_rows(out: Option<&mut Value>, saved: Option<&Value>, key: fn(&Value) -> Option<String>) {
    let (Some(Value::Array(rows)), Some(Value::Array(saved))) = (out, saved) else {
        return;
    };
    let counts = |list: &[Value]| {
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for k in list.iter().filter_map(key) {
            *counts.entry(k).or_insert(0) += 1;
        }
        counts
    };
    let (now, before) = (counts(rows), counts(saved));
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in rows {
        let Some(k) = key(row) else { continue };
        if now.get(&k).copied().unwrap_or(0) < before.get(&k).copied().unwrap_or(0) {
            continue;
        }
        let nth = seen.entry(k.clone()).or_insert(0);
        let old = saved
            .iter()
            .filter(|s| key(s).as_deref() == Some(k.as_str()))
            .nth(*nth);
        *nth += 1;
        if let Some(old) = old {
            copy_missing(row, old);
        }
    }
}

/// A command profile is its name.
fn profile_key(row: &Value) -> Option<String> {
    row.get("name").and_then(Value::as_str).map(str::to_owned)
}

/// A Players row is its SteamID, or its name when it has none.
fn player_key(row: &Value) -> Option<String> {
    let text = |field: &str| row.get(field).and_then(Value::as_str).unwrap_or_default();
    match (text("steam_id"), text("name")) {
        ("", "") => None,
        ("", name) => Some(format!("name:{name}")),
        (id, _) => Some(format!("id:{id}")),
    }
}

#[cfg(test)]
#[path = "settings_keep_tests.rs"]
mod tests;
