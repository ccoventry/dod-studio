//! A local HTTP server for the download tests (`utils::download`, `hd::setup`):
//! each connection gets its request read, then goes to the test's `reply`.
//! [`serve_tls`] is the https form, for the redirect test in `utils::http`.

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

/// A 302 reply's headers, sending the client on to `location`.
pub(crate) fn redirect(stream: &mut dyn Write, location: &str) {
    // A client that hung up early is the test's to notice, not the server's.
    let _ = write!(
        stream,
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
}

/// The certificate [`serve_tls`] presents: self-signed for `127.0.0.1` and
/// `localhost`, test-only, valid to 2126 (`test-fixtures/README.md`). A
/// client trusts it through ureq's `RootCerts::Specific`.
pub(crate) const TLS_CERT_PEM: &[u8] =
    include_bytes!("../../../test-fixtures/localhost_tls_cert.pem");
const TLS_KEY_PEM: &[u8] = include_bytes!("../../../test-fixtures/localhost_tls_key.pem");

/// Like [`serve`], over TLS with [`TLS_CERT_PEM`]: returns the https URL.
pub(crate) fn serve_tls(reply: impl Fn(&mut dyn Write) + Send + Sync + 'static) -> String {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let cert = CertificateDer::from_pem_slice(TLS_CERT_PEM).unwrap();
    let key = PrivateKeyDer::from_pem_slice(TLS_KEY_PEM).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    let config = Arc::new(config);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let reply = Arc::new(reply);
    std::thread::spawn(move || {
        for tcp in listener.incoming().flatten() {
            let reply = Arc::clone(&reply);
            let config = Arc::clone(&config);
            std::thread::spawn(move || {
                let connection = rustls::ServerConnection::new(config).unwrap();
                let mut stream = rustls::StreamOwned::new(connection, tcp);
                let mut request = [0u8; 2048];
                // The request is read only to complete the handshake; a test
                // whose client never sends one (a refused hop) still ends.
                let _ = stream.read(&mut request);
                reply(&mut stream);
                stream.conn.send_close_notify();
                // As in `serve`: a client already gone is the test's to see.
                let _ = stream.flush();
            });
        }
    });
    format!("https://127.0.0.1:{port}/file.bin")
}
