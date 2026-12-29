use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::super::fake_obs::{FakeObs, Reply, serve_all};
use super::super::take_folders::TakeFolders;
use super::super::{ObsSession, provision};
use super::*;
use crate::patch::ObsConfig;

const MINE: &str = "Mine";
const LIVE: &str = "Live";
const DESKTOP: &str = "Desktop Audio";
const MIC: &str = "Mic/Aux";

/// The user's OBS as a fake keeps it between requests.
#[derive(Debug, Clone, PartialEq)]
struct State {
    /// OBS is running.
    open: bool,
    profile: String,
    collection: String,
    scenes: Vec<String>,
    scene: String,
    muted: BTreeSet<String>,
    recording: bool,
    /// Requests OBS refuses.
    refuses: Vec<&'static str>,
}

/// A user's own OBS: on their profile and scene, both sound inputs heard.
struct UsersObs {
    fake: FakeObs,
    state: Arc<Mutex<State>>,
}

impl UsersObs {
    fn new() -> Self {
        let state = Arc::new(Mutex::new(State {
            open: true,
            profile: MINE.into(),
            collection: "Untitled".into(),
            scenes: vec![LIVE.into(), "Break".into()],
            scene: LIVE.into(),
            muted: BTreeSet::new(),
            recording: false,
            refuses: Vec::new(),
        }));
        let obs = Arc::clone(&state);
        let fake = serve_all(move |kind, data| answer(&mut obs.lock().unwrap(), kind, data));
        remove_files(&fake.url);
        Self { fake, state }
    }

    fn now(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    /// The user (or OBS itself) changes something.
    fn change(&self, how: impl FnOnce(&mut State)) {
        how(&mut self.state.lock().unwrap());
    }

    fn config(&self) -> ObsConfig {
        let (host, port) = self
            .fake
            .url
            .trim_start_matches("ws://")
            .rsplit_once(':')
            .unwrap();
        ObsConfig {
            host: host.into(),
            port: port.parse().unwrap(),
            ..ObsConfig::default()
        }
    }

    /// Test Connection, as Studio's `obs_test_connection` runs it.
    fn check(&self) -> Result<(), ObsError> {
        let mut client = ObsClient::connect(&self.fake.url, "")?;
        client.refuse_if_busy(&AtomicBool::new(false))?;
        let loan = Loan::take(&self.fake.url, "");
        let quality = Default::default();
        provision::ensure_dod_studio_setup(&mut client, &loan, 1280, 720, 120, quality)?;
        assert_eq!(self.now().profile, PROFILE_NAME, "set up for the report");
        client.preflight(1280, 720).map(drop)
    }

    /// A batch's session, OBS set up for it.
    fn batch(&self) -> ObsSession {
        let folders = TakeFolders::by_demo(vec![vec![PathBuf::from("unused")]]);
        let cancel = Arc::new(AtomicBool::new(false));
        let (session, _) = ObsSession::start(&self.config(), folders, 1280, 720, 120, cancel)
            .expect("the batch starts");
        let now = self.now();
        assert_eq!((&*now.profile, &*now.scene), (PROFILE_NAME, SCENE_NAME));
        assert!(now.muted.contains(DESKTOP) && now.muted.contains(MIC));
        session
    }

    fn assert_own_setup(&self) {
        let now = self.now();
        assert_eq!((&*now.profile, &*now.scene), (MINE, LIVE));
        assert_eq!(now.muted, BTreeSet::new());
        assert_eq!(read_owed(&self.fake.url), Owed::default());
    }
}

impl Drop for UsersObs {
    fn drop(&mut self) {
        remove_files(&self.fake.url);
    }
}

fn answer(obs: &mut State, kind: &str, data: &serde_json::Value) -> Option<Reply> {
    if !obs.open {
        return None;
    }
    if obs.refuses.contains(&kind) {
        return Some(Reply::err("refused"));
    }
    let text = |key: &str| data[key].as_str().unwrap_or_default().to_string();
    let input = text("inputName");
    let is_users_input = input == DESKTOP || input == MIC;
    Some(match kind {
        "GetVersion" => Reply::ok(json!({
            "obsVersion": "30.0.0",
            "obsWebSocketVersion": "5.4.0",
            "availableRequests": super::super::client::REQUIRED_REQUESTS,
        })),
        "GetProfileList" => Reply::ok(json!({
            "profiles": [MINE, "Other", PROFILE_NAME],
            "currentProfileName": obs.profile,
        })),
        "SetCurrentProfile" => {
            obs.profile = text("profileName");
            Reply::ok(json!({}))
        }
        "GetSceneCollectionList" => Reply::ok(json!({
            "sceneCollections": ["Untitled", "Second"],
            "currentSceneCollectionName": obs.collection,
        })),
        "GetSceneList" => {
            let scenes = obs.scenes.iter().map(|s| json!({ "sceneName": s }));
            Reply::ok(json!({ "scenes": scenes.collect::<Vec<_>>() }))
        }
        "CreateScene" => {
            obs.scenes.push(text("sceneName"));
            Reply::ok(json!({}))
        }
        "GetCurrentProgramScene" => Reply::ok(json!({ "currentProgramSceneName": obs.scene })),
        "SetCurrentProgramScene" if obs.scenes.contains(&text("sceneName")) => {
            obs.scene = text("sceneName");
            Reply::ok(json!({}))
        }
        "SetCurrentProgramScene" => Reply::err("no such scene"),
        "GetInputMute" if is_users_input => {
            Reply::ok(json!({ "inputMuted": obs.muted.contains(&input) }))
        }
        "SetInputMute" if is_users_input => {
            if data["inputMuted"] == true {
                obs.muted.insert(input);
            } else {
                obs.muted.remove(&input);
            }
            Reply::ok(json!({}))
        }
        "GetRecordStatus" => Reply::ok(json!({ "outputActive": obs.recording })),
        _ => Reply::ok(json!({})),
    })
}

#[test]
fn a_connection_check_leaves_obs_on_the_users_own_setup() {
    let obs = UsersObs::new();
    obs.check().expect("connects");
    obs.assert_own_setup();
}

/// Start Capture Batch checks the connection first, and one Studio runs
/// batch after batch: each ends with OBS as the user had it.
#[test]
fn every_batch_after_its_check_gives_obs_back() {
    let obs = UsersObs::new();
    for _ in 0..2 {
        obs.check().expect("connects");
        obs.batch().finish();
        obs.assert_own_setup();
    }
}

/// A batch that ends before its game starts drops its session unfinished.
#[test]
fn a_batch_dropped_unfinished_gives_obs_back() {
    let obs = UsersObs::new();
    drop(obs.batch());
    obs.assert_own_setup();
}

#[test]
fn a_setup_that_fails_half_way_gives_obs_back() {
    let obs = UsersObs::new();
    obs.change(|o| o.refuses = vec!["SetVideoSettings"]);
    let mut client = ObsClient::connect(&obs.fake.url, "").unwrap();
    let loan = Loan::take(&obs.fake.url, "");
    let quality = Default::default();
    provision::ensure_dod_studio_setup(&mut client, &loan, 1280, 720, 120, quality)
        .expect_err("OBS refused the video settings");
    assert_eq!(obs.now().profile, PROFILE_NAME);
    drop(loan);
    obs.assert_own_setup();
}

#[test]
fn an_input_the_user_had_muted_stays_muted() {
    let obs = UsersObs::new();
    obs.change(|o| o.muted = BTreeSet::from([MIC.into()]));
    obs.batch().finish();
    let now = obs.now();
    assert_eq!(now.muted, BTreeSet::from([MIC.to_string()]));
    assert_eq!((&*now.profile, &*now.scene), (MINE, LIVE));
}

/// What the user changed during the batch is theirs, and stays.
#[test]
fn what_the_user_changed_during_a_batch_stays() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| {
        o.profile = "Other".into();
        o.scene = "Break".into();
        o.muted.remove(MIC);
    });
    obs.fake.requests.lock().unwrap().clear();
    session.finish();
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), ("Other", "Break"));
    assert_eq!(now.muted, BTreeSet::new());
    assert_eq!(obs.fake.sent("SetCurrentProfile"), 0);
    assert_eq!(obs.fake.sent("SetCurrentProgramScene"), 0);
    assert_eq!(obs.fake.sent("SetInputMute"), 1, "only the desktop sound");
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
}

/// Between two batches the user moves to another profile and scene: the
/// second batch gives those back, not the first one's.
#[test]
fn a_later_batch_gives_back_what_the_user_moved_to() {
    let obs = UsersObs::new();
    obs.batch().finish();
    obs.change(|o| {
        o.profile = "Other".into();
        o.scene = "Break".into();
        o.muted.insert(MIC.into());
    });
    let before = obs.now();
    obs.batch().finish();
    assert_eq!(obs.now(), before);
}

/// OBS closed mid-batch and opened again comes up as it was closed. The next
/// connection, the check of a later batch or a Test Connection, puts it back.
#[test]
fn an_obs_closed_before_the_batch_ended_is_given_back_at_the_next_connection() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.open = false);
    session.finish();
    assert_eq!(obs.now().profile, PROFILE_NAME);
    obs.change(|o| o.open = true);
    obs.check().expect("connects");
    obs.assert_own_setup();
}

/// An OBS that crashed can come up again on the user's own setup, its last
/// save: what was owed is dropped, and nothing is switched.
#[test]
fn an_obs_that_came_back_on_the_users_setup_is_left_as_it_is() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| {
        o.open = false;
        o.profile = "Other".into();
        o.scene = "Break".into();
        o.muted.clear();
    });
    session.finish();
    obs.change(|o| o.open = true);
    let before = obs.now();
    super::super::check_orphan(&obs.config()).expect("connects");
    assert_eq!(obs.now(), before);
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
}

/// The connection drops while OBS runs on: OBS still gets its setup back,
/// over a new one.
#[test]
fn a_lost_connection_does_not_stop_the_giving_back() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.open = false);
    let handle = session.stop_handle();
    let mut guard = lock_or_recover(&handle);
    assert!(guard.as_mut().unwrap().is_recording().is_err(), "it drops");
    drop(guard);
    obs.change(|o| o.open = true);
    session.finish();
    obs.assert_own_setup();
}

/// A Test Connection pressed between two clips must not take OBS away from
/// the batch.
#[test]
fn a_check_during_a_batch_leaves_obs_to_the_batch() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.check().expect("connects");
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (PROFILE_NAME, SCENE_NAME));
    assert!(now.muted.contains(MIC));
    session.finish();
    obs.assert_own_setup();
}

/// An installed Studio beside a dev build: the one that is still using OBS
/// keeps it.
#[test]
fn a_check_leaves_obs_to_another_studio_using_it() {
    let obs = UsersObs::new();
    let other_studio = hold_shared(&obs.fake.url).expect("marked in use");
    obs.check().expect("connects");
    assert_eq!(obs.now().profile, PROFILE_NAME);
    drop(other_studio);
    give_back_leftovers(&obs.fake.url, "");
    obs.assert_own_setup();
}

/// A recording OBS is still running blocks a profile's canvas: nothing is
/// switched under it, and it is owed on.
#[test]
fn nothing_is_put_back_under_a_running_recording() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.recording = true);
    session.finish();
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (PROFILE_NAME, SCENE_NAME));
    obs.change(|o| o.recording = false);
    // As Studio's start-up check does after a crash.
    super::super::check_orphan(&obs.config()).expect("connects");
    obs.assert_own_setup();
}

/// Another scene collection has its own scenes and inputs, under the same
/// names: those are left alone, and the first collection's wait for it.
#[test]
fn another_scene_collection_is_left_alone_until_the_first_is_back() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    let first = obs.now();
    obs.change(|o| {
        o.collection = "Second".into();
        o.scenes = vec!["Theirs".into()];
        o.scene = "Theirs".into();
    });
    session.finish();
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (MINE, "Theirs"));
    assert!(now.muted.contains(MIC), "muted there by the user");
    obs.change(|o| {
        *o = State {
            profile: MINE.into(),
            ..first
        }
    });
    give_back_leftovers(&obs.fake.url, "");
    obs.assert_own_setup();
}

/// A scene deleted during the batch can't come back; the rest still does.
#[test]
fn a_scene_deleted_since_does_not_hold_up_the_rest() {
    let obs = UsersObs::new();
    let mut session = obs.batch();
    obs.change(|o| o.scenes.retain(|s| s != LIVE));
    session.finish();
    let now = obs.now();
    assert_eq!((&*now.profile, &*now.scene), (MINE, SCENE_NAME));
    assert_eq!(now.muted, BTreeSet::new());
    assert_eq!(read_owed(&obs.fake.url), Owed::default());
}

/// An OBS with nothing owed isn't connected to again.
#[test]
fn an_unused_loan_never_connects() {
    let obs = UsersObs::new();
    drop(Loan::take(&obs.fake.url, ""));
    assert!(obs.fake.requests.lock().unwrap().is_empty());
}
