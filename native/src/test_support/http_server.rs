//! A local HTTP server for the download tests (`utils::download`, `hd::setup`):
//! each connection gets its request read, then goes to the test's `reply`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

/// Serves `reply` on a free local port and returns the URL to GET.
pub(crate) fn serve(reply: impl Fn(TcpStream) + Send + Sync + 'static) -> String {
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
    format!("http://127.0.0.1:{port}/file.bin")
}

/// A 200 reply's headers, stating `length` bytes of body.
pub(crate) fn headers(stream: &mut TcpStream, length: usize) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    );
}

/// Holds a connection open, sending nothing, well past any stall limit here.
pub(crate) fn hold(stream: TcpStream) {
    std::thread::sleep(Duration::from_secs(5));
    drop(stream);
}
