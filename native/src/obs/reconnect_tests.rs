use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use serde_json::json;

use super::super::fake_obs::{FakeObs, Reply, serve_while};
use super::*;

/// An OBS whose WebSocket server turns away its first `turns_away` callers,
/// and how many called.
fn obs_back_after(turns_away: usize) -> (FakeObs, ObsConfig, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let obs = serve_while(
        move || seen.fetch_add(1, Ordering::SeqCst) >= turns_away,
        |_, _| Some(Reply::ok(json!({ "outputActive": true }))),
    );
    let cfg = ObsConfig {
        port: obs.url.rsplit_once(':').unwrap().1.parse().unwrap(),
        ..ObsConfig::default()
    };
    (obs, cfg, calls)
}

fn calls(count: &AtomicUsize) -> usize {
    count.load(Ordering::SeqCst)
}

const LONG: Duration = Duration::from_secs(30);

#[test]
fn an_obs_that_is_back_a_little_later_is_reached() {
    let (_obs, cfg, count) = obs_back_after(2);
    let mut client = connect_again(&cfg, LONG, &AtomicBool::new(false)).expect("the third try");
    assert_eq!(calls(&count), 3);
    // No limit of the reconnect is left on the connection.
    assert!(client.is_recording().unwrap());
}

#[test]
fn an_obs_that_stays_away_is_given_up() {
    let (_obs, cfg, count) = obs_back_after(usize::MAX);
    let within = PAUSE_BETWEEN_TRIES * 2;
    let failed = connect_again(&cfg, within, &AtomicBool::new(false)).err();
    assert!(failed.is_some_and(|e| e.is_transport()));
    assert!(calls(&count) >= 2, "tried again");
}

/// A cancelled batch still tries once: its recording is to be stopped too.
#[test]
fn a_cancelled_batch_tries_once() {
    let (_obs, cfg, count) = obs_back_after(1);
    assert!(connect_again(&cfg, LONG, &AtomicBool::new(true)).is_err());
    assert_eq!(calls(&count), 1);
}
