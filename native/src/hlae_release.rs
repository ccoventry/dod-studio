//! Whether a newer HLAE is out (#1492): once a day at most, GitHub's latest
//! HLAE release is read and kept in the app's data folder, and the Setup page
//! compares it with the installed one. It only tells: nothing here downloads
//! or changes an HLAE, because a newer one is not always better for DoD
//! Studio. The request is a plain GET that says nothing about the user, the
//! PC or the HLAE on it.

use crate::messages::hlae_release as msg;
use lock_recover::lock_or_recover;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// GitHub's newest HLAE release, drafts and prereleases left out.
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/advancedfx/advancedfx/releases/latest";

/// The HLAE release captures were last tested with. Raise it once a batch
/// with a newer one has recorded and rendered well
/// (docs/housekeeping.md, "Third-party tools").
pub const TESTED_VERSION: &str = "2.194.0";

/// How long after a look, one that failed included, the next one may be.
const LOOK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Held while the last look's file is read or written for a look, so two at
/// once (the start's and the setting's) make one, and neither reads the
/// other's half-written file. Never held while GitHub is asked.
static LAST_LOOK: Mutex<()> = Mutex::new(());

const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// The last look's file name in the app's data folder.
const LAST_LOOK_FILE: &str = "hlae_release_check.json";

/// What the last look left: when it was, and the newest release's tag as the
/// last look that got an answer read it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct LastLook {
    looked_at_unix_secs: u64,
    #[serde(default)]
    latest_tag: Option<String>,
}

/// A newer HLAE than the installed one, as the Setup page tells it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct NewerHlae {
    /// `2.195.0`
    pub latest: String,
    /// `2.194.0`
    pub installed: String,
    /// [`TESTED_VERSION`]
    pub tested: String,
    /// Whether `latest` is past `tested`.
    pub untested: bool,
    /// The release's page on GitHub.
    pub url: String,
}

/// Why a look came to nothing.
#[derive(Debug, PartialEq)]
pub enum LookError {
    /// When the last look was could not be read, or when this one is could
    /// not be saved, so GitHub was not asked: it would be asked again at every
    /// start.
    NotAsked(String),
    /// GitHub answered, but the answer could not be saved, so the Setup page
    /// can't tell it.
    NotKept(String),
    /// Offline, timed out, or refused (GitHub limits requests per address).
    NoAnswer(String),
    /// The answer holds no version.
    Unreadable(String),
}

impl std::fmt::Display for LookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAsked(text)
            | Self::NotKept(text)
            | Self::NoAnswer(text)
            | Self::Unreadable(text) => f.write_str(text),
        }
    }
}

/// A version's numbers, compared left to right; a missing one counts as 0, so
/// a tag's `v2.194.0` equals a file version's `2.194.0.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version([u32; 4]);

impl Version {
    /// Reads `v2.194.0`, `2.194.0.0` or `2.192.4.0+55ebb71` (HLAE.exe's
    /// product version, with its build's git hash). `None` for anything else,
    /// a `-beta` suffix included.
    fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let numbers = text.split_once('+').map_or(text, |(numbers, _)| numbers);
        let mut version = [0; 4];
        let mut slots = version.iter_mut();
        for part in numbers.split('.') {
            if !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *slots.next()? = part.parse().ok()?;
        }
        Some(Self(version))
    }

    /// Reads a release's tag: numbers and dots alone after its `v`, since the
    /// tag goes into the release page's address ([`newer_than`]).
    fn of_tag(tag: &str) -> Option<Self> {
        Self::parse(tag).filter(|_| !tag.contains('+'))
    }
}

/// `2.194.0`, with the fourth number only when it isn't 0, as HLAE's own
/// releases are named.
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [major, minor, patch, build] = self.0;
        write!(f, "{major}.{minor}.{patch}")?;
        if build != 0 {
            write!(f, ".{build}")?;
        }
        Ok(())
    }
}

/// Asks `url` (a GitHub "latest release") for the newest HLAE, unless `dir`'s
/// last look was less than a day before `now`, and saves the answer in `dir`.
/// `Ok(None)` when it wasn't time, else the version found. A look that fails
/// counts as the day's one and leaves the last answer standing. Waits on the
/// network, so call it off the main thread.
pub fn look_if_due(url: &str, dir: &Path, now: SystemTime) -> Result<Option<String>, LookError> {
    let now = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let Some(mut look) = claim_look(dir, now)? else {
        return Ok(None);
    };
    let (tag, version) = fetch_latest(url)?;
    look.latest_tag = Some(tag);
    let _one_at_a_time = lock_or_recover(&LAST_LOOK);
    save_last_look(dir, &look)
        .map_err(|e| LookError::NotKept(msg::answer_not_kept(version, file(dir).display(), e)))?;
    Ok(Some(version.to_string()))
}

/// Saves that a look starts `now`, before anyone is asked, so one that ends
/// with Studio counts too. Gives that look, with the last answer in it, or
/// `None` when the last one was less than a day ago.
fn claim_look(dir: &Path, now: u64) -> Result<Option<LastLook>, LookError> {
    let _one_at_a_time = lock_or_recover(&LAST_LOOK);
    let not_asked = |e: std::io::Error| LookError::NotAsked(msg::not_asked(file(dir).display(), e));
    let last = read_last_look(dir).map_err(not_asked)?;
    if !is_due(&last, now) {
        return Ok(None);
    }
    let look = LastLook {
        looked_at_unix_secs: now,
        ..last
    };
    save_last_look(dir, &look).map_err(not_asked)?;
    Ok(Some(look))
}

/// A look saved in the future (the PC's clock was wrong) doesn't hold the
/// next one back.
fn is_due(last: &LastLook, now: u64) -> bool {
    now.checked_sub(last.looked_at_unix_secs)
        .is_none_or(|since| since >= LOOK_EVERY.as_secs())
}

/// The newer release `dir`'s last look found, for the HLAE at `hlae_exe`.
/// `None` when that one is as new, its version can't be read, or no look has
/// had an answer yet. Reads two files and never the network.
pub fn newer_than_installed(dir: &Path, hlae_exe: &Path) -> Option<NewerHlae> {
    let tag = read_last_look(dir).ok()?.latest_tag?;
    let (installed, _) = crate::tool_versions::versions(hlae_exe, Path::new(""));
    newer_than(&tag, &installed?)
}

fn newer_than(latest_tag: &str, installed: &str) -> Option<NewerHlae> {
    let latest = Version::of_tag(latest_tag)?;
    let installed = Version::parse(installed)?;
    (latest > installed).then(|| NewerHlae {
        latest: latest.to_string(),
        installed: installed.to_string(),
        tested: TESTED_VERSION.to_string(),
        untested: Version::parse(TESTED_VERSION).is_none_or(|tested| latest > tested),
        url: format!("https://github.com/advancedfx/advancedfx/releases/tag/{latest_tag}"),
    })
}

fn file(dir: &Path) -> std::path::PathBuf {
    dir.join(LAST_LOOK_FILE)
}

/// The last look, or none ever when the file isn't there or holds something
/// else. Any other failure (another program has it open) is an error: the last
/// look may have been a minute ago.
fn read_last_look(dir: &Path) -> std::io::Result<LastLook> {
    match std::fs::read(file(dir)) {
        Ok(json) => Ok(serde_json::from_slice(&json).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(LastLook::default()),
        Err(e) => Err(e),
    }
}

fn save_last_look(dir: &Path, look: &LastLook) -> std::io::Result<()> {
    std::fs::write(file(dir), serde_json::to_vec(look)?)
}

/// The newest release's tag, and the version in it.
fn fetch_latest(url: &str) -> Result<(String, Version), LookError> {
    let text = crate::utils::http::get_with_timeout(url, FETCH_TIMEOUT)
        .and_then(|mut response| {
            response
                .body_mut()
                .read_to_string()
                .map_err(|e| crate::messages::labeled(url, e))
        })
        .map_err(LookError::NoAnswer)?;
    parse_latest(&text)
}

fn parse_latest(json: &str) -> Result<(String, Version), LookError> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let Release { tag_name } =
        serde_json::from_str(json).map_err(|e| LookError::Unreadable(msg::reply_unreadable(e)))?;
    let version = Version::of_tag(&tag_name)
        .ok_or_else(|| LookError::Unreadable(msg::tag_not_a_version(&tag_name)))?;
    Ok((tag_name, version))
}

#[cfg(test)]
#[path = "hlae_release_tests.rs"]
mod tests;
