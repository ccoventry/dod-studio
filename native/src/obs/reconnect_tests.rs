use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use serde_json::json;
use tungstenite::Message;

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
    let within = PAUSE_BETWEEN_TRIES * 4;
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

fn config_of(listener: &TcpListener) -> ObsConfig {
    ObsConfig {
        port: listener.local_addr().unwrap().port(),
        ..ObsConfig::default()
    }
}

/// OBS's server says it stops to whoever is just signing in: that is no
/// refusal, unlike a wrong password.
#[test]
fn a_server_that_stops_during_the_sign_in_is_tried_again() {
    use tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};
    // How often OBS is tried within two pauses when it hangs up with `code`.
    let tries = |code: u16| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = config_of(&listener);
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                seen.fetch_add(1, Ordering::SeqCst);
                let mut ws = tungstenite::accept(stream).unwrap();
                let hello = json!({ "op": 0, "d": { "rpcVersion": 1 } }).to_string();
                ws.send(Message::Text(hello.into())).unwrap();
                let _ = ws.read();
                let _ = ws.close(Some(CloseFrame {
                    code: CloseCode::from(code),
                    reason: "".into(),
                }));
                while ws.read().is_ok() {}
            }
        });
        let within = PAUSE_BETWEEN_TRIES * 4;
        assert!(connect_again(&cfg, within, &AtomicBool::new(false)).is_err());
        calls(&count)
    };
    assert!(tries(1001) >= 2, "server stopping");
    assert_eq!(tries(4009), 1, "wrong password");
}

/// A hanging OBS takes the connection and says nothing.
#[test]
fn a_silent_obs_does_not_hold_the_reconnect_past_its_limit() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let since = Instant::now();
    let cancel = AtomicBool::new(false);
    assert!(connect_again(&config_of(&listener), Duration::ZERO, &cancel).is_err());
    let slack = Duration::from_secs(4);
    assert!(since.elapsed() < LAST_TRY_ENDS_WITHIN + slack);
}
