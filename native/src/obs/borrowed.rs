//! What DoD Studio changes in the user's own OBS, and putting it back.
//!
//! Recording needs OBS on DoD Studio's profile and scene, with every sound but
//! the game's muted (`provision`, `own_sound`). All three are the user's
//! live setup: left that way, their next stream has no sound and the wrong
//! picture. So whoever sets OBS up holds a [`Loan`] while OBS is in use, Test
//! Connection for a moment and a batch until it ends. What is changed is
//! written down in it as it is changed, and OBS gets it back when the loan
//! ends, however it ends.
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
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::client::{ObsClient, ObsError};
use super::own_sound;
use super::provision::{PROFILE_NAME, SCENE_NAME, share_sound_settings};
use crate::log_markdown;
use crate::messages::obs_setup;

/// How long putting OBS back may take. A batch ends only after it, and
/// closing Studio waits 15 s for that (`CANCEL_WAIT_MS` in
/// `batch_close_prompt.js`). What is left then stays owed.
const GIVE_BACK_LIMIT: Duration = Duration::from_secs(8);

/// How long a start-up waits for the OBS lock. Windows can let go of it a
/// moment after the Studio that held it was killed, and giving up at once
/// left the user's OBS muted until it was next used.
const LOCK_LET_GO_WAIT: Duration = Duration::from_secs(2);
/// How often that wait looks.
const LOCK_POLL: Duration = Duration::from_millis(50);

/// What one OBS is owed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Owed {
    /// The profile OBS was on.
    profile: Option<OwedProfile>,
    /// Scenes and inputs belong to the scene collection they were in.
    collections: BTreeMap<String, OwedCollection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct OwedProfile {
    name: String,
    /// Its `provision::sound_settings`, which ours gets too.
    sound: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct OwedCollection {
    /// The scene that was live.
    scene: Option<String>,
    /// Inputs that were not muted.
    muted: BTreeSet<String>,
}

/// The one use of the user's OBS, this Studio's or another's (an installed one
/// beside a dev build). Dropping it puts OBS back, over a connection of its
/// own, since the caller's may be gone while OBS is not, and logs what it did.
pub struct Loan {
    address: String,
    password: String,
    /// What OBS gets back. The file holds it too, for the next loan.
    owed: Owed,
    /// What an earlier loan left owed has been looked at
    /// ([`Self::check_leftovers`]): the rest is this loan's own doing.
    checked: bool,
    /// The lock that keeps OBS to this loan. `None` when the file can't be
    /// made, which only costs that.
    lock: Option<File>,
}

impl Loan {
    /// Starts using the OBS at `address` (`ObsConfig::address`), `None` while
    /// another loan has it.
    pub fn take(address: &str, password: &str) -> Option<Self> {
        let lock = match lock_file(address) {
            Ok(lock) => match lock.try_lock() {
                Err(TryLockError::WouldBlock) => return None,
                _ => Some(lock),
            },
            Err(_) => None,
        };
        Some(Self {
            address: address.to_string(),
            password: password.to_string(),
            owed: read_owed(address),
            checked: false,
            lock,
        })
    }

    /// [`Self::take`], trying again for up to `wait` while another has it.
    fn take_within(address: &str, password: &str, wait: Duration) -> Option<Self> {
        let give_up_at = Instant::now() + wait;
        loop {
            let loan = Self::take(address, password);
            if loan.is_some() || Instant::now() >= give_up_at {
                return loan;
            }
            std::thread::sleep(LOCK_POLL);
        }
    }

    /// OBS is about to leave the profile `from`, which has these sound
    /// settings. It replaces an older one still owed: the user has moved OBS
    /// on since.
    pub(super) fn leaving_profile(&mut self, from: &str, sound: Vec<String>) {
        let name = from.to_string();
        self.owed.profile = Some(OwedProfile { name, sound });
        save_owed(&self.address, &self.owed);
    }

    /// The sound settings of the profile OBS was on, `None` when that isn't
    /// known.
    pub(super) fn owed_sound(&self) -> Option<&[String]> {
        self.owed.profile.as_ref().map(|p| &*p.sound)
    }

    /// OBS is about to leave the scene `from`, as [`Self::leaving_profile`].
    pub(super) fn leaving_scene(&mut self, collection: &str, from: &str) {
        self.owed_in(collection).scene = Some(from.to_string());
        save_owed(&self.address, &self.owed);
    }

    /// `input`, not muted until now, is about to be.
    pub(super) fn muting(&mut self, collection: &str, input: &str) {
        self.owed_in(collection).muted.insert(input.to_string());
        save_owed(&self.address, &self.owed);
    }

    /// OBS refused to mute `input`, so there is nothing to put back.
    pub(super) fn not_muted(&mut self, collection: &str, input: &str) {
        self.owed_in(collection).muted.remove(input);
        save_owed(&self.address, &self.owed);
    }

    fn owed_in(&mut self, collection: &str) -> &mut OwedCollection {
        self.owed
            .collections
            .entry(collection.to_string())
            .or_default()
    }

    /// To be asked before OBS is set up or given a leftover back: the scene
    /// collection it is on, with the mutes the user has taken back dropped.
    /// On an error it isn't known whose the mutes are now, so what an earlier
    /// loan left owed all waits, in the file. A loan that sets OBS up again
    /// has no leftovers any more, only its own changes: an OBS that came back
    /// on the user's scene may still have the mutes.
    pub(super) fn check_leftovers(&mut self, client: &mut ObsClient) -> Result<String, ObsError> {
        if self.checked {
            return Ok(client.scene_collections()?.1);
        }
        let checked = client.scene_collections().and_then(|(_, collection)| {
            self.drop_mutes_taken_back(client, &collection)?;
            Ok(collection)
        });
        self.checked = checked.is_ok();
        if !self.checked {
            self.owed = Owed::default();
        }
        checked
    }

    /// Drops the mutes an earlier loan left owed when OBS is on neither our
    /// profile nor our scene: the user has set OBS right by hand since, and
    /// an input that is muted now may be muted by them. The log names those.
    fn drop_mutes_taken_back(
        &mut self,
        client: &mut ObsClient,
        collection: &str,
    ) -> Result<(), ObsError> {
        let here = self.owed.collections.get_mut(collection);
        let Some(here) = here.filter(|here| !here.muted.is_empty()) else {
            return Ok(());
        };
        if client.profile_list()?.1 == PROFILE_NAME || client.current_scene()? == SCENE_NAME {
            return Ok(());
        }
        let mut muted = std::mem::take(&mut here.muted);
        save_owed(&self.address, &self.owed);
        muted.retain(|input| client.input_muted(input).unwrap_or(false));
        if !muted.is_empty() {
            let inputs: Vec<_> = muted.into_iter().collect();
            log_markdown(&obs_setup::left_muted(inputs.join(", ")));
        }
        Ok(())
    }

    /// Puts OBS back now, and gives the warning for the user when that has
    /// to wait.
    pub fn give_back(mut self) -> Option<String> {
        self.give_back_within(GIVE_BACK_LIMIT)
    }

    /// [`Self::give_back`] after setting OBS up `failed`: the error to show,
    /// which has the warning too when there is one.
    pub(super) fn give_back_after(self, failed: ObsError) -> ObsError {
        match self.give_back() {
            Some(warning) => ObsError::NotGivenBack(obs_setup::failed_and_waits(failed, &warning)),
            None => failed,
        }
    }

    fn give_back_within(&mut self, limit: Duration) -> Option<String> {
        let mut owed = std::mem::take(&mut self.owed);
        if owed == Owed::default() {
            return None;
        }
        let give_up_at = Some(Instant::now() + limit);
        let mut given = Vec::new();
        let done = ObsClient::connect_until(&self.address, &self.password, give_up_at)
            .map_err(|e| e.to_string())
            .and_then(|mut client| give_back(&mut client, &mut owed, &mut given));
        save_owed(&self.address, &owed);
        if !given.is_empty() {
            log_markdown(&obs_setup::given_back(given.join(", ")));
        }
        let warning = match done {
            Err(why) => obs_setup::not_given_back_yet(why),
            Ok(()) => obs_setup::waits_for_collection(owed.collections.keys().next()?),
        };
        log_markdown(&obs_setup::warning_line(&warning));
        Some(warning)
    }
}

impl Drop for Loan {
    fn drop(&mut self) {
        self.give_back_within(GIVE_BACK_LIMIT);
        if let Some(lock) = &self.lock {
            // Windows may let go of a closed file's lock late.
            let _ = lock.unlock();
        }
    }
}

/// Whether a [`Loan`] has the OBS at `address` now.
pub(super) fn in_use(address: &str) -> bool {
    let Ok(lock) = lock_file(address) else {
        return false;
    };
    let taken = matches!(lock.try_lock(), Err(TryLockError::WouldBlock));
    // By name, as in the loan's own end.
    let _ = lock.unlock();
    taken
}

/// Puts back what a Studio that was killed left changed, if anything: asked
/// at start-up, once OBS is known not to be recording.
pub(super) fn give_back_leftovers(client: &mut ObsClient, address: &str, password: &str) {
    let Some(mut loan) = Loan::take_within(address, password, LOCK_LET_GO_WAIT) else {
        return log_markdown(obs_setup::LEFT_TO_OTHER_LOAN);
    };
    if loan.owed == Owed::default() {
        return;
    }
    if let Err(e) = loan.check_leftovers(client) {
        log_markdown(&obs_setup::warning_line(&obs_setup::not_given_back_yet(e)));
    }
}

/// Puts back what `owed` says, taking each part off it once that part is
/// settled: put back, changed by the user since, or refused by OBS (a scene
/// deleted since). `given` gets what it put back. An error means OBS is busy
/// or gone, and leaves the rest in `owed`.
fn give_back(
    client: &mut ObsClient,
    owed: &mut Owed,
    given: &mut Vec<String>,
) -> Result<(), String> {
    // OBS doesn't apply a profile's canvas while an output runs, and the last
    // clip's can still be finishing (#2027). Not the batch's own cancel: a
    // cancelled batch gives OBS back too.
    if let Err(e) = client.refuse_if_busy(&AtomicBool::new(false)) {
        return Err(match e {
            // Its own refusal, not OBS's to one of its questions.
            ObsError::Request { request, .. } if request == "StartRecord" => {
                obs_setup::BUSY.to_string()
            }
            e => e.to_string(),
        });
    }
    give_back_parts(client, owed, given).map_err(|e| e.to_string())
}

fn give_back_parts(
    client: &mut ObsClient,
    owed: &mut Owed,
    given: &mut Vec<String>,
) -> Result<(), ObsError> {
    let (collections, collection) = client.scene_collections()?;
    if let Some(here) = owed.collections.get_mut(&collection) {
        if let Some(scene) = &here.scene {
            if client.current_scene()? == SCENE_NAME && settled(client.set_scene(scene))? {
                given.push(obs_setup::given_scene(scene));
            }
            here.scene = None;
        }
        while let Some(input) = here.muted.first().cloned() {
            match own_sound::unmute(client, &input) {
                Ok(true) => given.push(obs_setup::given_sound(&input)),
                Ok(false) => {}
                Err(e) if e.is_transport() || e.is_not_ready() => return Err(e),
                Err(e) => log_markdown(&obs_setup::sound_not_given_back(&input, e)),
            }
            here.muted.remove(&input);
        }
        owed.collections.remove(&collection);
    }
    // One deleted since has nothing left to put back.
    owed.collections
        .retain(|name, _| collections.contains(name));
    if let Some(profile) = &owed.profile {
        if client.profile_list()?.1 == PROFILE_NAME {
            // A setup that failed at its own switch never got to it.
            share_sound_settings(client, &profile.sound);
            if settled(client.set_profile(&profile.name))? {
                given.push(obs_setup::given_profile(&profile.name));
            }
        }
        owed.profile = None;
    }
    Ok(())
}

/// Whether OBS did it. A refusal is an answer, logged; only a lost
/// connection, or an OBS that isn't ready (it is closing), is an error.
fn settled(done: Result<(), ObsError>) -> Result<bool, ObsError> {
    match done {
        Err(e) if e.is_transport() || e.is_not_ready() => Err(e),
        Err(e) => {
            log_markdown(&obs_setup::part_refused(e));
            Ok(false)
        }
        Ok(()) => Ok(true),
    }
}

/// `%APPDATA%\dod-studio\obs_borrowed\<host>_<port>.<ext>`: `json` for what
/// that OBS is owed, there only while it is owed something, and `lock` for
/// the loan that has it.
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

/// A file that can't be parsed says nothing, and is deleted.
fn read_owed(address: &str) -> Owed {
    let path = file(address, "json");
    let Ok(bytes) = std::fs::read(&path) else {
        return Owed::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        log_markdown(&obs_setup::file_failed(path.display(), e));
        let _ = std::fs::remove_file(&path);
        Owed::default()
    })
}

/// Writes the file beside itself first, so a Studio killed meanwhile leaves
/// the old one or the new one.
fn save_owed(address: &str, owed: &Owed) {
    let path = file(address, "json");
    let saved = if *owed == Owed::default() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        let part = file(address, "part");
        make_folder(&path)
            .and_then(|()| Ok(serde_json::to_vec_pretty(owed)?))
            .and_then(|json| std::fs::write(&part, json))
            .and_then(|()| std::fs::rename(&part, &path))
    };
    if let Err(e) = saved {
        log_markdown(&obs_setup::file_failed(path.display(), e));
    }
}

fn make_folder(path: &Path) -> std::io::Result<()> {
    path.parent().map_or(Ok(()), std::fs::create_dir_all)
}

/// The lock file, opened. The system lets go of its lock when the process
/// ends, however it ends.
fn lock_file(address: &str) -> std::io::Result<File> {
    let path = file(address, "lock");
    make_folder(&path)?;
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// Deletes both files of the OBS at `address`: a test's fake one.
#[cfg(test)]
pub(super) fn remove_files(address: &str) {
    for ext in ["json", "part", "lock"] {
        let _ = std::fs::remove_file(file(address, ext));
    }
}

#[cfg(test)]
impl Loan {
    /// Ends the loan with nothing put back, and gives the profile OBS was to
    /// go back to.
    pub(super) fn owed_profile_of_test(mut self) -> Option<String> {
        std::mem::take(&mut self.owed).profile.map(|p| p.name)
    }
}

#[cfg(test)]
#[path = "borrowed_tests.rs"]
mod tests;
