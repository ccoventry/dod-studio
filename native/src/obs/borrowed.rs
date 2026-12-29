//! What DoD Studio changes in the user's own OBS, and putting it back.
//!
//! Recording needs OBS on DoD Studio's profile and scene, with the desktop
//! sound and the microphone muted (`provision`). All three are the user's
//! live setup: left that way, their next stream has no sound and the wrong
//! picture. So whoever sets OBS up holds a [`Loan`] while OBS is in use, a
//! connection check for a moment and a batch until it ends, and what was
//! changed is written down as it is changed ([`Books`]). When the last loan
//! ends, however it ends, OBS gets back what was written down.
//!
//! **Only what is still ours is put back.** The user can change OBS at any
//! time. A profile or scene goes back only while OBS is still on DoD
//! Studio's own, and an input is unmuted only when DoD Studio muted it and it
//! is still muted.
//!
//! **What can't be put back yet stays written down**, on disk, for the next
//! loan: OBS closed first, OBS still recording or streaming, the scene
//! collection the scene and mutes belong to not open, or a Studio that was
//! killed and ran none of this.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard};

use lock_recover::lock_or_recover;
use serde::{Deserialize, Serialize};

use super::client::{ObsClient, ObsError};
use super::provision::{PROFILE_NAME, SCENE_NAME};
use crate::log_markdown;
use crate::messages::obs_setup;

/// What one OBS is owed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Owed {
    /// The profile OBS was on.
    profile: Option<String>,
    /// Scenes and inputs belong to the scene collection they were in.
    collections: BTreeMap<String, OwedCollection>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct OwedCollection {
    /// The scene that was live.
    scene: Option<String>,
    /// Inputs that were not muted.
    muted: BTreeSet<String>,
}

/// The loans of one OBS.
struct InUse {
    loans: usize,
    /// Held while there are any: another Studio's word that this one is
    /// using OBS ([`hold_shared`]).
    _held: Option<File>,
}

/// The OBS instances in use, by address. Locked for as long as OBS is being
/// set up or put back, so the two never cross: a check that ends as a batch
/// starts would otherwise switch OBS away under it.
static IN_USE: Mutex<BTreeMap<String, InUse>> = Mutex::new(BTreeMap::new());

/// One use of the user's OBS. The last one dropped puts OBS back, over a
/// connection of its own, since the caller's may be gone while OBS is not.
/// It logs what it did, or that it has to wait.
pub struct Loan {
    address: String,
    password: String,
}

impl Loan {
    /// Starts using the OBS at `address` (`ObsConfig::address`).
    pub fn take(address: &str, password: &str) -> Self {
        lock_or_recover(&IN_USE)
            .entry(address.to_string())
            .or_insert_with(|| InUse {
                loans: 0,
                _held: hold_shared(address),
            })
            .loans += 1;
        Self {
            address: address.to_string(),
            password: password.to_string(),
        }
    }

    /// Where to write down each change while setting OBS up. Nothing else
    /// sets this process's OBS up or puts it back until it is dropped.
    pub(super) fn books(&self) -> Books<'_> {
        Books {
            address: &self.address,
            _one_at_a_time: lock_or_recover(&IN_USE),
        }
    }
}

impl Drop for Loan {
    fn drop(&mut self) {
        let mut in_use = lock_or_recover(&IN_USE);
        if let Some(here) = in_use.get_mut(&self.address) {
            here.loans -= 1;
            if here.loans > 0 {
                return;
            }
            in_use.remove(&self.address);
        }
        let mut owed = read_owed(&self.address);
        if owed == Owed::default() {
            return;
        }
        let Some(_alone) = hold_alone(&self.address) else {
            return; // Another Studio is using this OBS, and puts it back.
        };
        let given = ObsClient::connect(&self.address, &self.password)
            .and_then(|mut client| give_back(&mut client, &mut owed));
        save_owed(&self.address, &owed);
        let given = match given {
            Ok(given) => given,
            Err(e) => return log_markdown(&obs_setup::not_given_back_yet(e)),
        };
        if !given.is_empty() {
            log_markdown(&obs_setup::given_back(given.join(", ")));
        }
        for collection in owed.collections.keys() {
            log_markdown(&obs_setup::waits_for_collection(collection));
        }
    }
}

/// Puts back what a Studio that was killed left changed, if anything: asked
/// at start-up, once OBS is known not to be recording.
pub(super) fn give_back_leftovers(address: &str, password: &str) {
    drop(Loan::take(address, password));
}

/// Writes down what setting OBS up changes, each just before it changes, so
/// a Studio killed in between leaves nothing unwritten.
pub(super) struct Books<'a> {
    address: &'a str,
    _one_at_a_time: MutexGuard<'static, BTreeMap<String, InUse>>,
}

impl Books<'_> {
    /// OBS is about to leave the profile `from`. It replaces an older one
    /// still owed: the user has moved OBS on since.
    pub(super) fn leaving_profile(&mut self, from: &str) {
        self.write_down(|owed| owed.profile = Some(from.to_string()));
    }

    /// OBS is about to leave the scene `from`, as [`Self::leaving_profile`].
    pub(super) fn leaving_scene(&mut self, collection: &str, from: &str) {
        self.write_down(|owed| {
            let here = owed.collections.entry(collection.to_string());
            here.or_default().scene = Some(from.to_string());
        });
    }

    /// `input`, not muted until now, is about to be.
    pub(super) fn muting(&mut self, collection: &str, input: &str) {
        self.write_down(|owed| {
            let here = owed.collections.entry(collection.to_string());
            here.or_default().muted.insert(input.to_string());
        });
    }

    fn write_down(&mut self, change: impl FnOnce(&mut Owed)) {
        let mut owed = read_owed(self.address);
        change(&mut owed);
        save_owed(self.address, &owed);
    }
}

/// Puts back what `owed` says, taking each part off it once that part is
/// settled: put back, changed by the user since, or refused by OBS (a scene
/// deleted since). Says what it put back. An error means OBS is busy or
/// gone, and leaves the rest in `owed`.
fn give_back(client: &mut ObsClient, owed: &mut Owed) -> Result<Vec<String>, ObsError> {
    // OBS doesn't apply a profile's canvas while an output runs, and the last
    // clip's can still be finishing (#2027). Not the batch's own cancel: a
    // cancelled batch gives OBS back too.
    client.refuse_if_busy(&AtomicBool::new(false))?;
    let mut given = Vec::new();
    let (collections, collection) = client.scene_collections()?;
    if let Some(here) = owed.collections.get_mut(&collection) {
        if let Some(scene) = &here.scene {
            if client.current_scene()? == SCENE_NAME && settled(client.set_scene(scene))? {
                given.push(obs_setup::given_scene(scene));
            }
            here.scene = None;
        }
        while let Some(input) = here.muted.first().cloned() {
            if client.input_muted(&input).or_else(refused_as(false))?
                && settled(client.set_input_mute(&input, false))?
            {
                given.push(obs_setup::given_sound(&input));
            }
            here.muted.remove(&input);
        }
        owed.collections.remove(&collection);
    }
    // One deleted since has nothing left to put back.
    owed.collections
        .retain(|name, _| collections.contains(name));
    if let Some(profile) = &owed.profile {
        if client.profile_list()?.1 == PROFILE_NAME && settled(client.set_profile(profile))? {
            given.push(obs_setup::given_profile(profile));
        }
        owed.profile = None;
    }
    Ok(given)
}

/// Whether OBS did it. A refusal is an answer, logged; only a lost
/// connection is an error.
fn settled(done: Result<(), ObsError>) -> Result<bool, ObsError> {
    done.map(|()| true).or_else(refused_as(false))
}

/// `answer` in place of a request OBS refused, which is logged.
fn refused_as<T>(answer: T) -> impl FnOnce(ObsError) -> Result<T, ObsError> {
    move |e| {
        if e.is_transport() {
            return Err(e);
        }
        log_markdown(&obs_setup::part_refused(e));
        Ok(answer)
    }
}

/// `%APPDATA%\dod-studio\obs_borrowed\<host>_<port>.<ext>`: `json` for what
/// that OBS is owed, there only while it is owed something, and `lock` for
/// the Studios using it.
fn file(address: &str, ext: &str) -> PathBuf {
    let base = if cfg!(test) {
        std::env::temp_dir().join("dod_studio_test_obs")
    } else {
        crate::shared::paths::get_appdata_dir()
    };
    let name: String = address
        .trim_start_matches("ws://")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    base.join("obs_borrowed").join(format!("{name}.{ext}"))
}

fn read_owed(address: &str) -> Owed {
    let path = file(address, "json");
    let read = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Owed::default(),
        read => read.and_then(|bytes| Ok(serde_json::from_slice(&bytes)?)),
    };
    read.unwrap_or_else(|e| {
        log_markdown(&obs_setup::file_failed(path.display(), e));
        Owed::default()
    })
}

fn save_owed(address: &str, owed: &Owed) {
    let path = file(address, "json");
    let saved = if *owed == Owed::default() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        make_folder(&path)
            .and_then(|()| Ok(serde_json::to_vec_pretty(owed)?))
            .and_then(|json| std::fs::write(&path, json))
    };
    if let Err(e) = saved {
        log_markdown(&obs_setup::file_failed(path.display(), e));
    }
}

fn make_folder(path: &std::path::Path) -> std::io::Result<()> {
    path.parent().map_or(Ok(()), std::fs::create_dir_all)
}

/// The lock file, opened. Windows lets go of its locks when the process ends,
/// however it ends.
fn lock_file(address: &str) -> std::io::Result<File> {
    let path = file(address, "lock");
    make_folder(&path)?;
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// Marks the OBS at `address` as in use by this Studio, for another one
/// (an installed one beside a dev build). Waits while another Studio is
/// putting it back. `None` when the mark can't be made, which only costs
/// that other Studio's word.
fn hold_shared(address: &str) -> Option<File> {
    let file = lock_file(address).ok()?;
    file.lock_shared().ok()?;
    Some(file)
}

/// Keeps other Studios from using the OBS at `address` while it is put back:
/// `None` when one is using it now.
fn hold_alone(address: &str) -> Option<Option<File>> {
    let Ok(file) = lock_file(address) else {
        return Some(None);
    };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => None,
        _ => Some(Some(file)),
    }
}

/// Deletes both files of the OBS at `address`: a test's fake one.
#[cfg(test)]
pub(super) fn remove_files(address: &str) {
    for ext in ["json", "lock"] {
        let _ = std::fs::remove_file(file(address, ext));
    }
}

/// The profile the OBS at `address` is to go back to.
#[cfg(test)]
pub(super) fn owed_profile(address: &str) -> Option<String> {
    read_owed(address).profile
}

#[cfg(test)]
#[path = "borrowed_tests.rs"]
mod tests;
