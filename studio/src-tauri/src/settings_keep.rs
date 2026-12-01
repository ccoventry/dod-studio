//! What a save of `settings.json` keeps that this build can't read (#1580).
//!
//! A newer Studio writes fields and values an older one doesn't know. An
//! older build that loaded only what it knows and saved its own copy wiped
//! them: switching the update channel to stable (a downgrade) lost the
//! recent projects, the Browse folders, half the Players table and more. So
//! the file as loaded is kept beside the typed settings ([`KeptFields`]),
//! and every save puts back:
//!
//! - fields this build doesn't have, at the top level and inside the nested
//!   tables a newer build extends (the Players table and its rows, the kill
//!   gaps, the command profiles), matched by key since the frontend rebuilds
//!   those from scratch;
//! - values this build can't parse (an enum value it doesn't have), which
//!   load as the default in their place: written back as they were until
//!   the user changes that setting.
//!
//! Only builds with this code protect the file; older ones still drop what
//! they don't know.

use crate::settings_manager::AppSettings;
use serde::Deserialize;
use serde_json::{Map, Value};

/// The file as loaded, for the save to put back what this build drops.
#[derive(Debug, Clone, Default)]
pub struct KeptFields {
    raw: Map<String, Value>,
    unread: Vec<Unread>,
}

/// A saved value this build couldn't parse, and the default it loaded in
/// its place.
#[derive(Debug, Clone)]
struct Unread {
    /// A JSON pointer into the settings object.
    path: String,
    saved: Value,
    stood_in: Value,
}

impl KeptFields {
    /// Where the unparsed values sit, for the activity log.
    pub fn unread_paths(&self) -> Vec<&str> {
        self.unread.iter().map(|u| u.path.as_str()).collect()
    }
}

/// Reads a settings file. `None` when it isn't a JSON object or doesn't
/// hold the fields every file has, as before. A value that fails to parse
/// no longer fails the whole file (which reset every setting): it loads as
/// the default and is kept for the save.
pub fn read(text: &str) -> Option<AppSettings> {
    let Ok(Value::Object(raw)) = serde_json::from_str::<Value>(text) else {
        return None;
    };
    let value = Value::Object(raw.clone());
    let (mut settings, unread) = match AppSettings::deserialize(&value) {
        Ok(settings) => (settings, Vec::new()),
        Err(_) => read_leniently(&raw)?,
    };
    settings.kept = KeptFields { raw, unread };
    Some(settings)
}

/// The defaults, with each saved value laid over them that still parses.
/// A value that doesn't is left as the default; inside an object (the
/// Players table) only the field that fails is.
fn read_leniently(raw: &Map<String, Value>) -> Option<(AppSettings, Vec<Unread>)> {
    let mut root = serde_json::to_value(AppSettings::default()).ok()?;
    let mut unread = Vec::new();
    overlay(&mut root, "", raw, &mut unread);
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
                    stood_in,
                });
            }
            // A field this build doesn't have never fails the parse; the
            // save puts it back from `raw`.
            None => {
                parent.remove(key);
            }
        }
    }
}

/// RFC 6901: `~` and `/` in a key.
fn pointer_escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// `settings` as the file's JSON, with what the load kept put back.
/// `on_disk` is the file as it is now: an installed Studio and a dev one
/// open at once share it, so fields the other one wrote since this load are
/// kept too, and the load's copy covers fields an older build dropped since.
pub fn to_value(settings: &AppSettings, on_disk: &str) -> Result<Value, serde_json::Error> {
    let mut out = serde_json::to_value(settings)?;
    if let Ok(now @ Value::Object(_)) = serde_json::from_str::<Value>(on_disk) {
        keep_unknown_fields(&mut out, &now);
    }
    let raw = Value::Object(settings.kept.raw.clone());
    keep_unknown_fields(&mut out, &raw);
    for u in &settings.kept.unread {
        if let Some(now) = out.pointer_mut(&u.path)
            && *now == u.stood_in
        {
            *now = u.saved.clone();
        }
    }
    Ok(out)
}

/// The objects whose keys are struct fields a newer build may add to. Maps
/// keyed by data (`pick_folders`) and free-form lists (`render_presets`) are
/// left out: the frontend sends those whole, and a key missing there was
/// removed.
fn keep_unknown_fields(out: &mut Value, raw: &Value) {
    copy_missing(out, raw);
    if let (Some(table), Some(saved)) = (out.get_mut("players"), raw.get("players")) {
        copy_missing(table, saved);
        keep_in_rows(table.get_mut("players"), saved.get("players"), player_key);
    }
    if let (Some(gaps), Some(saved)) = (out.get_mut("kill_gaps"), raw.get("kill_gaps")) {
        copy_missing(gaps, saved);
    }
    keep_in_rows(
        out.get_mut("command_profiles"),
        raw.get("command_profiles"),
        |row| row.get("name").and_then(Value::as_str).map(str::to_owned),
    );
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
/// same key. A row added since the load has none to take from.
fn keep_in_rows(out: Option<&mut Value>, saved: Option<&Value>, key: fn(&Value) -> Option<String>) {
    let (Some(Value::Array(rows)), Some(Value::Array(saved))) = (out, saved) else {
        return;
    };
    for row in rows {
        let Some(k) = key(row) else { continue };
        if let Some(old) = saved.iter().find(|s| key(s).as_deref() == Some(k.as_str())) {
            copy_missing(row, old);
        }
    }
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
