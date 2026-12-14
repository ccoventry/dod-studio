//! What Initial Commands state for a cvar, in the order they run: the lines
//! typed there and the settings of each config an `exec` there runs (#1975).

use super::cfg_scan::{self, follow_initial_exec};
use std::path::Path;

/// The values `init_commands` state for any of `names`, oldest first, so the
/// caller takes the last one that parses, as the console does.
///
/// A typed line counts when it starts with one of `names` and a space. An
/// `exec x.cfg` counts for each setting its file (and the files it execs in
/// turn) makes, where the `exec` stands, when `game_dir` is known: the same
/// read-only reader the value warnings use (`follow_initial_exec`). Values are
/// returned unquoted. Never writes a config.
pub(super) fn stated_values(
    init_commands: &[String],
    game_dir: Option<&Path>,
    names: &[&str],
) -> Vec<String> {
    let mut out = Vec::new();
    for cmd in init_commands {
        let trimmed = cmd.trim();
        let typed = names.iter().find_map(|name| {
            let rest = trimmed.strip_prefix(name)?;
            // Guard against matching a longer command that merely starts the same.
            rest.starts_with(char::is_whitespace)
                .then(|| cfg_scan::unquote(rest.trim()))
        });
        if let Some(value) = typed {
            out.push(value);
        } else if let Some(dir) = game_dir
            && let Some(followed) = follow_initial_exec(dir, trimmed)
        {
            out.extend(
                followed
                    .settings
                    .into_iter()
                    .filter(|s| names.iter().any(|n| s.cvar.eq_ignore_ascii_case(n)))
                    .map(|s| s.value),
            );
        }
    }
    out
}
