//! The app's HTTP GETs, so every caller reports a failed request or a non-2xx
//! reply in the same words (#485). Each form has a time limit, because ureq has
//! none: [`get_with_timeout`] for a short read a window waits on, and
//! [`get_with_read_limit`] for a download's body (`utils::download`). A GET
//! that starts on https stays on https: ureq follows redirects, and without
//! `https_only` one could move a map or WAD download to plain http (#2162).

/// GETs `url` and hands back the response once its status is a success; the
/// error names the URL and either the transport failure or the status. Gives
/// up after `timeout` in total, so a stalled connection cannot wait forever.
/// For reads a window waits on (the What's new release list, #1013).
pub fn get_with_timeout(
    url: &str,
    timeout: std::time::Duration,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    let config = ureq::Agent::config_builder().timeout_global(Some(timeout));
    let agent = agent_for(url, config);
    check(url, agent.get(url).call())
}

/// Like [`get_with_timeout`], but each wait on the network (the lookup, the connect,
/// sending the request, the reply's headers, each read of the body) gives up
/// after `limit` of silence, while the whole download may take as long as it
/// keeps arriving. ureq measures its body limit from each read, not from the
/// first (`utils::download`'s tests pin that). For a download's reading
/// thread, so a stalled one ends by itself (#1616).
pub fn get_with_read_limit(
    url: &str,
    limit: std::time::Duration,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    // No `timeout_recv_response`: ureq would also count it against the body,
    // from the moment the headers arrived. `timeout_send_request` bounds the
    // wait for the headers instead.
    let config = ureq::Agent::config_builder()
        .timeout_resolve(Some(limit))
        .timeout_connect(Some(limit))
        .timeout_send_request(Some(limit))
        .timeout_recv_body(Some(limit));
    let agent = agent_for(url, config);
    check(url, agent.get(url).call())
}

/// Builds the agent for a GET of `url`. When `url` is https, the agent is
/// `https_only`, which ureq checks on the first request and again on every
/// redirect it follows, so a redirect to plain http fails (#2162). Every real
/// download starts on https: `map_url` and `wad_url` refuse a mirror that
/// isn't, and the HD Textures tools' and the release list's URLs are https
/// constants. The local test servers speak plain http, so a plain-http start
/// is left as it was.
fn agent_for(
    url: &str,
    config: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
) -> ureq::Agent {
    config.https_only(starts_on_https(url)).build().into()
}

/// Whether `url` is an https URL, read the way ureq reads it.
fn starts_on_https(url: &str) -> bool {
    url.parse::<ureq::http::Uri>()
        .is_ok_and(|uri| uri.scheme() == Some(&ureq::http::uri::Scheme::HTTPS))
}

fn check(
    url: &str,
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    let response = result.map_err(|e| crate::messages::labeled(url, e))?;
    let status = response.status();
    if !status.is_success() {
        return Err(crate::messages::url_returned_status(url, status));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request that never reaches a server fails with the URL in the text,
    /// without needing the network.
    #[test]
    fn a_failed_request_names_the_url() {
        let url = "http://127.0.0.1:1/nothing-listens-here";
        let err = get_with_timeout(url, std::time::Duration::from_secs(5)).unwrap_err();
        assert!(err.contains(url), "{err}");
    }

    #[test]
    fn only_an_https_url_starts_on_https() {
        assert!(starts_on_https(
            "https://fastdl.example/dod/maps/dod_anzio.bsp"
        ));
        assert!(starts_on_https("HTTPS://fastdl.example/x"));
        assert!(!starts_on_https("http://fastdl.example/x"));
        assert!(!starts_on_https("not a url"));
    }

    /// The agent an https download gets follows a 302 from an https server
    /// to a plain-http one and refuses the hop, so the plain-http server is
    /// never asked (#2162). ureq checks `https_only` on every redirect it
    /// follows; this pins that through a version bump.
    #[test]
    fn an_https_download_refuses_a_redirect_to_plain_http() {
        use crate::test_support::http_server::{TLS_CERT_PEM, headers, redirect, serve, serve_tls};
        let plain_http = serve(|mut stream| headers(&mut stream, 0));
        let location = plain_http.clone();
        let https = serve_tls(move |stream| redirect(stream, &location));
        let local_cert = ureq::tls::Certificate::from_pem(TLS_CERT_PEM).unwrap();
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::Specific(std::sync::Arc::new(vec![
                local_cert,
            ])))
            .build();
        let config = ureq::Agent::config_builder().tls_config(tls).proxy(None);
        let agent = agent_for(&https, config);
        let result = agent.get(&https).call();
        assert!(
            matches!(&result, Err(ureq::Error::RequireHttpsOnly(hop)) if *hop == plain_http),
            "{result:?}"
        );
    }

    /// A plain-http GET still works, so the local download tests keep theirs.
    #[test]
    fn a_plain_http_get_is_left_as_it_was() {
        use crate::test_support::http_server::{headers, serve};
        let plain_http = serve(|mut stream| headers(&mut stream, 0));
        assert!(get_with_timeout(&plain_http, std::time::Duration::from_secs(5)).is_ok());
    }

    /// A local server that reads the request, sends `reply` and then holds
    /// the connection open, silent, far past any limit here.
    fn silent_after(reply: &'static [u8]) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut request = [0u8; 2048];
                    let _ = stream.read(&mut request);
                    let _ = stream.write_all(reply);
                    std::thread::sleep(std::time::Duration::from_secs(10));
                });
            }
        });
        format!("http://127.0.0.1:{port}/x")
    }

    const LIMIT: std::time::Duration = std::time::Duration::from_millis(300);

    /// `utils::download` leaves its reading thread behind on a stall or a
    /// cancel; these pin that the thread's own call ends by itself. A server
    /// that never replies: ureq bounds the wait for the headers by
    /// `timeout_send_request`, counted from when the request went out.
    #[test]
    fn a_server_that_never_replies_ends_the_call_by_itself() {
        let url = silent_after(b"");
        let started = std::time::Instant::now();
        assert!(get_with_read_limit(&url, LIMIT).is_err());
        assert!(started.elapsed() < LIMIT * 6, "{:?}", started.elapsed());
    }

    /// A body that stops midway: each read is limited, so the read errors.
    #[test]
    fn a_body_that_stops_ends_the_read_by_itself() {
        use std::io::Read;
        let url = silent_after(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nabc");
        let started = std::time::Instant::now();
        let mut response = get_with_read_limit(&url, LIMIT).unwrap();
        let mut body = Vec::new();
        let read = response.body_mut().as_reader().read_to_end(&mut body);
        assert!(read.is_err(), "{read:?}");
        assert!(started.elapsed() < LIMIT * 6, "{:?}", started.elapsed());
    }
}
