//! Consolidate's paths (#872), from their text alone: how two compare, and
//! where a demo goes under the destination.

use std::path::{Path, PathBuf};

use super::Layout;

/// A path without the `\\?\` (or `\\?\UNC\`) prefix the audit's canonical
/// paths carry, with backslashes.
pub(super) fn plain(path: &str) -> String {
    let text = path.replace('/', "\\");
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_string(),
    }
}

/// For comparing: plain, ASCII lower case (same byte length, so a prefix
/// found here slices the plain form), no trailing separator.
pub(super) fn comparable(path: &str) -> String {
    plain(path).trim_end_matches('\\').to_ascii_lowercase()
}

/// `c:` for `c:\x\y.dem`, `\\nas\share` for a UNC path.
pub(super) fn drive_of(comparable: &str) -> String {
    if let Some(rest) = comparable.strip_prefix(r"\\") {
        let mut parts = rest.splitn(3, '\\');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        return format!(r"\\{server}\{share}");
    }
    comparable
        .split('\\')
        .next()
        .unwrap_or_default()
        .to_string()
}

pub(super) fn is_inside(comparable: &str, folder: &str) -> bool {
    comparable
        .strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('\\'))
}

pub(super) fn is_demo(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dem"))
}

/// Where `source` goes under `dest`. `roots` are [`comparable`].
pub(super) fn target_for(source: &str, dest: &Path, layout: Layout, roots: &[String]) -> PathBuf {
    let shown = plain(source);
    let name = Path::new(&shown)
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    if layout == Layout::Flat {
        return dest.join(name);
    }
    let lower = shown.to_ascii_lowercase();
    // The deepest audited folder holding it: a folder picked inside another
    // keeps the shorter path.
    let root = roots
        .iter()
        .filter(|r| !r.is_empty() && is_inside(&lower, r))
        .max_by_key(|r| r.len());
    match root {
        Some(r) => dest.join(&shown[r.len() + 1..]),
        None => dest.join(name),
    }
}

/// `target`, or `name_2.dem`, `name_3.dem`… when `taken` says it's in use.
pub(super) fn free_name(target: PathBuf, taken: impl Fn(&Path) -> bool) -> (PathBuf, bool) {
    if !taken(&target) {
        return (target, false);
    }
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = target
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = target.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 2;
    loop {
        let candidate = parent.join(format!("{stem}_{n}{ext}"));
        if !taken(&candidate) {
            return (candidate, true);
        }
        n += 1;
    }
}

/// The destination as it was picked, which the moves use, and where it really
/// is, which the audit's paths are compared with.
pub(super) struct DestinationFolder {
    pub(super) picked: String,
    pub(super) real: String,
}

impl DestinationFolder {
    /// `path` as the audit would write it when it is in the destination.
    pub(super) fn real_form(&self, path: &str) -> String {
        let cmp = comparable(path);
        match cmp.strip_prefix(&self.picked) {
            Some(rest) if rest.starts_with('\\') => format!("{}{rest}", self.real),
            _ => cmp,
        }
    }

    pub(super) fn holds(&self, demo: &str) -> bool {
        is_inside(demo, &self.picked) || is_inside(demo, &self.real)
    }
}
