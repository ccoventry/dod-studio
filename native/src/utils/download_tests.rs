use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A local server that hands each connection, its request read, to `reply`.
fn serve(reply: impl Fn(TcpStream) + Send + Sync + 'static) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let reply = Arc::new(reply);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let reply = Arc::clone(&reply);
            std::thread::spawn(move || {
                let mut request = [0u8; 2048];
                let _ = stream.read(&mut request);
                reply(stream);
            });
        }
    });
    format!("http://127.0.0.1:{port}/file.wad")
}

fn headers(stream: &mut TcpStream, length: usize) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    );
}

/// Holds a connection open, sending nothing, well past any stall limit here.
fn hold(stream: TcpStream) {
    std::thread::sleep(Duration::from_secs(5));
    drop(stream);
}

fn control(stall: Duration, is_cancelled: &dyn Fn() -> bool) -> Control<'_> {
    Control {
        stall,
        is_cancelled,
    }
}

#[test]
fn a_whole_body_arrives_with_every_chunk_counted() {
    let data: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
    let served = data.clone();
    let url = serve(move |mut s| {
        headers(&mut s, served.len());
        let _ = s.write_all(&served);
    });
    let mut counted = 0;
    let mut totals = Vec::new();
    let body = download(&url, 1 << 20, Control::uncancellable(), &mut |n, total| {
        counted += n;
        totals.push(total);
    })
    .unwrap();
    assert_eq!(body, data);
    assert_eq!(counted, 200_000);
    assert!(totals.iter().all(|t| *t == Some(200_000)));
}

#[test]
fn a_reply_that_stops_sending_midway_is_given_up_after_the_stall() {
    let url = serve(|mut s| {
        headers(&mut s, 1_000_000);
        let _ = s.write_all(&[7u8; 1000]);
        hold(s);
    });
    let stall = Duration::from_millis(300);
    let started = Instant::now();
    let err = download(&url, 1 << 20, control(stall, &|| false), &mut |_, _| {}).unwrap_err();
    assert!(matches!(err, DownloadError::Stalled { .. }), "{err}");
    assert!(err.to_string().contains(&url), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_server_that_never_replies_is_given_up_after_the_stall() {
    let url = serve(hold);
    let started = Instant::now();
    let err = download(
        &url,
        1 << 20,
        control(Duration::from_millis(300), &|| false),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(err, DownloadError::Stalled { .. }), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

/// A slow line is not a stall: the whole download takes far longer than the
/// stall limit (and than ureq's own per-read limit behind it), but never goes
/// quiet that long, so it arrives. Fails if ureq ever counts its body limit
/// from the first read rather than from each one.
#[test]
fn a_slow_body_that_keeps_arriving_is_not_cut_off() {
    const CHUNKS: usize = 12;
    let url = serve(|mut s| {
        headers(&mut s, CHUNKS * 10);
        for _ in 0..CHUNKS {
            std::thread::sleep(Duration::from_millis(150));
            let _ = s.write_all(&[1u8; 10]);
            let _ = s.flush();
        }
    });
    let stall = Duration::from_millis(700);
    let started = Instant::now();
    let body = download(&url, 1 << 20, control(stall, &|| false), &mut |_, _| {})
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(body.len(), CHUNKS * 10);
    assert!(started.elapsed() > stall * 2, "{:?}", started.elapsed());
}

#[test]
fn a_cancel_answers_at_once_even_while_the_server_is_silent() {
    let url = serve(|mut s| {
        headers(&mut s, 1_000_000);
        hold(s);
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let flip = Arc::clone(&cancel);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        flip.store(true, Ordering::SeqCst);
    });
    let started = Instant::now();
    let is_cancelled = || cancel.load(Ordering::SeqCst);
    let err = download(
        &url,
        1 << 20,
        control(Duration::from_secs(30), &is_cancelled),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_eq!(err, DownloadError::Cancelled);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_body_over_the_limit_fails_rather_than_filling_memory() {
    let url = serve(|mut s| {
        headers(&mut s, 5000);
        let _ = s.write_all(&[0u8; 5000]);
    });
    let err = download(&url, 1000, Control::uncancellable(), &mut |_, _| {}).unwrap_err();
    assert!(matches!(err, DownloadError::Failed(_)), "{err}");
}

#[test]
fn a_refused_connection_fails_with_the_url() {
    let url = "http://127.0.0.1:1/nothing-listens-here";
    let err = download(url, 1000, Control::uncancellable(), &mut |_, _| {}).unwrap_err();
    assert!(err.to_string().contains(url), "{err}");
}

/// A Cancel stored before the call began never reaches the server.
#[test]
fn a_cancel_before_the_start_opens_no_connection() {
    let connected = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&connected);
    let url = serve(move |s| {
        seen.store(true, Ordering::SeqCst);
        drop(s);
    });
    let err = download(
        &url,
        1000,
        control(Duration::from_secs(30), &|| true),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_eq!(err, DownloadError::Cancelled);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!connected.load(Ordering::SeqCst));
}
