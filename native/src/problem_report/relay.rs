//! Posts a report to DoD Studio's relay and reads its answer. The relay and
//! what it answers are in `relay/README.md` (#2147).

use std::io::Read;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::envelope::ReportId;
use crate::messages::problem_report as msg;

/// Where an installed Studio sends its reports.
const RELAY_URL: &str = "https://dod-studio-relay.ccoventry.workers.dev/api/1/envelope/";

/// Names another address for a build made on this PC (a relay run with
/// `wrangler dev`), and is the only place such a build sends to.
pub const RELAY_URL_ENV: &str = "DOD_STUDIO_REPORT_RELAY";

/// 10 MB at about 0.3 Mbit/s.
const WHOLE_CALL_LIMIT: Duration = Duration::from_secs(5 * 60);
const CONNECT_LIMIT: Duration = Duration::from_secs(20);
/// An answer is a few words of JSON.
const MAX_ANSWER_BYTES: u64 = 16 * 1024;

/// The address reports go to, or `None` when this build has none: a build
/// made on this PC (`is_local_build`) sends only to `from_env`
/// ([`RELAY_URL_ENV`]'s value), so a test never reaches the real one. An
/// installed Studio never reads `from_env`.
pub fn relay_url(is_local_build: bool, from_env: Option<String>) -> Option<String> {
    if is_local_build {
        from_env.filter(|url| !url.trim().is_empty())
    } else {
        Some(RELAY_URL.to_string())
    }
}

/// What came of sending a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SendOutcome {
    /// The relay says Sentry has it.
    Sent,
    /// It didn't arrive, and may later.
    NotYet {
        reason: NotYet,
        /// How long the relay asks to wait, when it says.
        wait_secs: Option<u64>,
        /// The error or answer, for the activity log.
        detail: String,
    },
    /// The relay won't take this report, however often it is sent.
    Refused { detail: String },
    /// It was no longer in the outbox when its turn came: another sending
    /// took it, or the user deleted it.
    NoLongerWaiting,
}

/// Why a report didn't arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotYet {
    /// There is no connection to the relay.
    NoConnection,
    /// The connection broke off, or was too slow for a report this large.
    BrokeOff,
    /// Too many reports for now, from here or from everyone.
    TooMany,
    /// The relay or Sentry is not working.
    Unavailable,
}

/// The relay's answers that say this report itself is wrong: a bad shape,
/// no length, too large, compressed.
const REFUSED_STATUSES: [u16; 4] = [400, 411, 413, 415];
const TOO_MANY_STATUS: u16 = 429;

#[derive(Deserialize)]
struct Accepted {
    id: String,
}

/// The relay's own refusal. A proxy or a firewall on the way can answer with
/// the same status, and says nothing about the report.
#[derive(Deserialize)]
struct RelayRefusal {
    #[serde(rename = "error")]
    _word: String,
}

/// Posts `envelope`, the report `id`, to `url`. `progress` gets the bytes
/// sent so far as they go. Blocks for up to [`WHOLE_CALL_LIMIT`].
pub fn send(
    url: &str,
    id: &ReportId,
    envelope: &[u8],
    studio_version: &str,
    progress: &mut dyn FnMut(u64),
) -> SendOutcome {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(WHOLE_CALL_LIMIT))
        .timeout_connect(Some(CONNECT_LIMIT))
        // The relay never redirects: a page that does is a hotel's or an
        // office's sign-in page, and the report must not go there.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .https_only(!is_this_pc(url))
        .user_agent(format!("dod-studio/{studio_version}"))
        .build()
        .into();
    let mut body = CountedBody {
        rest: envelope,
        sent: 0,
        progress,
    };
    let answer = agent
        .post(url)
        .header("Content-Type", "application/x-sentry-envelope")
        .header("Content-Length", envelope.len().to_string())
        .send(ureq::SendBody::from_reader(&mut body));
    match answer {
        Ok(mut response) => {
            let wait_secs = response
                .headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok()?.parse().ok());
            let status = response.status().as_u16();
            let mut text = String::new();
            // An answer that breaks off reads as what came of it: without
            // the report's ID it is not a yes.
            let _ = response
                .body_mut()
                .as_reader()
                .take(MAX_ANSWER_BYTES)
                .read_to_string(&mut text);
            outcome(id, status, wait_secs, &text)
        }
        Err(error) => SendOutcome::NotYet {
            reason: if body.sent == 0 {
                NotYet::NoConnection
            } else {
                NotYet::BrokeOff
            },
            wait_secs: None,
            detail: error.to_string(),
        },
    }
}

/// Whether `url` is an address on this PC, where a test's relay has no
/// certificate.
fn is_this_pc(url: &str) -> bool {
    url.parse::<ureq::http::Uri>()
        .is_ok_and(|uri| matches!(uri.host(), Some("127.0.0.1" | "localhost")))
}

/// What the relay's answer means. Only a 200 that names this report is a
/// yes: a network's sign-in page can answer 200 too.
fn outcome(id: &ReportId, status: u16, wait_secs: Option<u64>, text: &str) -> SendOutcome {
    let names_this_report = || {
        serde_json::from_str::<Accepted>(text)
            .is_ok_and(|a| a.id.replace('-', "").eq_ignore_ascii_case(id.as_str()))
    };
    if status == 200 && names_this_report() {
        return SendOutcome::Sent;
    }
    let detail = msg::relay_answered(status, text);
    let is_the_relays = || serde_json::from_str::<RelayRefusal>(text).is_ok();
    if REFUSED_STATUSES.contains(&status) && is_the_relays() {
        return SendOutcome::Refused { detail };
    }
    let reason = if status == TOO_MANY_STATUS {
        NotYet::TooMany
    } else {
        NotYet::Unavailable
    };
    SendOutcome::NotYet {
        reason,
        wait_secs,
        detail,
    }
}

/// The report's bytes, telling `progress` how many have been read.
struct CountedBody<'a> {
    rest: &'a [u8],
    sent: u64,
    progress: &'a mut dyn FnMut(u64),
}

impl Read for CountedBody<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.rest.read(buf)?;
        self.sent += read as u64;
        (self.progress)(self.sent);
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    /// A relay on this PC that takes one whole request and gives `status`,
    /// `headers` and `body` as its answer. Returns its URL and the request.
    fn relay(status: u16, headers: &str, body: String) -> (String, Arc<Mutex<Vec<u8>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&got);
        let headers = headers.to_string();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let read = stream.read(&mut buf).unwrap_or(0);
                request.extend_from_slice(&buf[..read]);
                if read == 0 || is_whole(&request) {
                    break;
                }
            }
            *seen.lock().unwrap() = request;
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
                body.len()
            );
        });
        (format!("http://127.0.0.1:{port}/api/1/envelope/"), got)
    }

    fn split(request: &[u8]) -> Option<(String, &[u8])> {
        let end = request.windows(4).position(|w| w == b"\r\n\r\n")?;
        Some((
            String::from_utf8_lossy(&request[..end]).to_ascii_lowercase(),
            &request[end + 4..],
        ))
    }

    fn is_whole(request: &[u8]) -> bool {
        split(request).is_some_and(|(head, body)| {
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap();
            body.len() >= length.parse().unwrap()
        })
    }

    #[test]
    fn a_report_is_posted_as_the_relay_asks() {
        let id = ReportId::random();
        let (url, got) = relay(200, "", format!(r#"{{"id":"{}"}}"#, id.as_str()));
        let envelope = vec![b'x'; 300_000];
        let mut sent = Vec::new();
        let outcome = send(&url, &id, &envelope, "0.2.1", &mut |n| sent.push(n));
        assert_eq!(outcome, SendOutcome::Sent);
        let request = got.lock().unwrap().clone();
        let (head, body) = split(&request).unwrap();
        assert_eq!(body, envelope);
        assert!(head.starts_with("post /api/1/envelope/ http/1.1"), "{head}");
        assert!(head.contains("content-length: 300000"), "{head}");
        assert!(head.contains("user-agent: dod-studio/0.2.1"), "{head}");
        for refused in ["transfer-encoding", "content-encoding", "origin"] {
            assert!(!head.contains(refused), "{head}");
        }
        assert_eq!(sent.last(), Some(&300_000));
        assert!(sent.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn a_200_that_does_not_name_the_report_is_not_a_yes() {
        let id = ReportId::random();
        for text in ["", "<html>Sign in to the hotel's Wi-Fi</html>", "{}"] {
            let got = outcome(&id, 200, None, text);
            assert!(
                matches!(
                    got,
                    SendOutcome::NotYet {
                        reason: NotYet::Unavailable,
                        ..
                    }
                ),
                "{text}: {got:?}"
            );
        }
        let other = format!(r#"{{"id":"{}"}}"#, ReportId::random().as_str());
        assert_ne!(outcome(&id, 200, None, &other), SendOutcome::Sent);
    }

    #[test]
    fn a_redirect_is_not_followed() {
        let id = ReportId::random();
        let (elsewhere, reached) = relay(200, "", format!(r#"{{"id":"{}"}}"#, id.as_str()));
        let (url, _) = relay(307, &format!("Location: {elsewhere}\r\n"), String::new());
        let outcome = send(&url, &id, b"x", "1", &mut |_| {});
        assert!(matches!(outcome, SendOutcome::NotYet { .. }), "{outcome:?}");
        assert!(reached.lock().unwrap().is_empty());
    }

    #[test]
    fn too_many_reports_says_how_long_to_wait() {
        let id = ReportId::random();
        let (url, _) = relay(
            429,
            "Retry-After: 420\r\n",
            r#"{"error":"too_many_reports"}"#.into(),
        );
        assert_eq!(
            send(&url, &id, b"x", "1", &mut |_| {}),
            SendOutcome::NotYet {
                reason: NotYet::TooMany,
                wait_secs: Some(420),
                detail: msg::relay_answered(429, r#"{"error":"too_many_reports"}"#),
            }
        );
    }

    #[test]
    fn only_a_wrong_report_is_refused_for_good() {
        let id = ReportId::random();
        for status in [400, 411, 413, 415] {
            assert!(matches!(
                outcome(&id, status, None, r#"{"error":"bad_report","reason":"x"}"#),
                SendOutcome::Refused { .. }
            ));
            // A proxy's answer, not the relay's.
            assert!(matches!(
                outcome(&id, status, None, "<html>Too large</html>"),
                SendOutcome::NotYet { .. }
            ));
        }
        for status in [301, 403, 404, 405, 500, 502, 503] {
            assert!(matches!(
                outcome(&id, status, None, ""),
                SendOutcome::NotYet {
                    reason: NotYet::Unavailable,
                    ..
                }
            ));
        }
    }

    #[test]
    fn no_relay_there_is_no_connection() {
        let id = ReportId::random();
        let outcome = send("http://127.0.0.1:1/", &id, b"x", "1", &mut |_| {});
        assert!(matches!(
            outcome,
            SendOutcome::NotYet {
                reason: NotYet::NoConnection,
                ..
            }
        ));
    }

    #[test]
    fn a_connection_that_ends_during_the_report_broke_off() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 1024]).unwrap();
        });
        let id = ReportId::random();
        let outcome = send(&url, &id, &vec![0; 4 << 20], "1", &mut |_| {});
        server.join().unwrap();
        assert!(
            matches!(
                outcome,
                SendOutcome::NotYet {
                    reason: NotYet::BrokeOff,
                    ..
                }
            ),
            "{outcome:?}"
        );
    }

    #[test]
    fn an_installed_studio_sends_only_to_the_relay_and_a_local_build_never_does() {
        let test = || Some("http://127.0.0.1:8787/api/1/envelope/".to_string());
        assert_eq!(relay_url(false, None).as_deref(), Some(RELAY_URL));
        assert_eq!(relay_url(false, test()).as_deref(), Some(RELAY_URL));
        assert_eq!(relay_url(true, test()), test());
        assert_eq!(relay_url(true, None), None);
        assert_eq!(relay_url(true, Some(" ".into())), None);
        assert!(!is_this_pc(RELAY_URL));
    }
}
