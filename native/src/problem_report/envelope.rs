//! The report Studio sends, as one Sentry envelope: a JSON header line, then
//! the event and its files, each a JSON header line and its bytes
//! (<https://develop.sentry.dev/sdk/data-model/envelopes/>). What the relay
//! takes is in `relay/README.md` (#2147).
//!
//! It is written here rather than with the `sentry` crate: that crate adds
//! what it finds on the PC to every event (the PC's name, for one), and its
//! transports don't say whether a report arrived.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::crash_site::{CrashKind, CrashSite};
use super::versions::ReportVersions;
use crate::messages::problem_report as msg;

/// The largest report the relay takes, files and all. Mirrors
/// `MAX_REPORT_BYTES` in `relay/src/relay.mjs` (a test checks).
pub const MAX_ENVELOPE_BYTES: u64 = 10 * 1024 * 1024;

/// The most characters of a report's text that go in the event itself:
/// Sentry cuts a message at 8,192. The whole text is in the zip.
const MAX_MESSAGE_CHARS: usize = 8000;

/// The most characters of a tag's value Sentry keeps.
const MAX_TAG_CHARS: usize = 200;

/// The digits of a report's ID that are shown and quoted.
const SHORT_ID_DIGITS: usize = 8;
const ID_DIGITS: usize = 32;

/// A report's ID: 32 lower-case hex digits, Sentry's event ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ReportId(String);

impl ReportId {
    /// A new random ID, which says nothing about the PC or the user.
    pub fn random() -> Self {
        Self(uuid::Uuid::new_v4().simple().to_string())
    }

    /// `text` as an ID, or `None` when it isn't one, so an ID that came from
    /// a file's name or the page can go in a path.
    pub fn parse(text: &str) -> Option<Self> {
        let is_digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        (text.len() == ID_DIGITS && text.bytes().all(is_digit)).then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first digits, as the user sees and quotes them. The event carries
    /// them as the tag `report_id`, so Sentry finds the report by them.
    pub fn short(&self) -> &str {
        &self.0[..SHORT_ID_DIGITS]
    }
}

impl TryFrom<String> for ReportId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or_else(|| msg::not_a_report_id(&text))
    }
}

/// What the user says a report is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Problem,
    Suggestion,
}

/// Where a problem happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportPlace {
    Studio,
    Game,
    Capture,
}

/// The event's own part of a report.
pub struct EventDetails<'a> {
    /// The report's text with the user name already taken out: what the user
    /// wrote, the versions and the file list.
    pub text: &'a str,
    pub kind: ReportKind,
    /// `None` for a suggestion.
    pub place: Option<ReportPlace>,
    pub versions: &'a ReportVersions,
    /// The crash it reports, when the logs say where that was.
    pub crash: Option<&'a CrashSite>,
}

/// One file of a report.
pub struct Attachment {
    pub name: String,
    pub bytes: Vec<u8>,
    pub kind: AttachmentKind,
}

/// How Sentry takes a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    /// Kept with the report as it is.
    File,
    /// Read for the crash's stack traces.
    Minidump,
}

impl AttachmentKind {
    fn header(self, name: &str, length: usize) -> Value {
        match self {
            Self::File => json!({
                "type": "attachment", "length": length, "filename": name,
                "content_type": "application/zip", "attachment_type": "event.attachment",
            }),
            Self::Minidump => json!({
                "type": "attachment", "length": length, "filename": name,
                "content_type": "application/x-dmp", "attachment_type": "event.minidump",
            }),
        }
    }
}

fn first_chars(text: &str, count: usize) -> &str {
    text.char_indices()
        .nth(count)
        .map_or(text, |(at, _)| &text[..at])
}

/// A tag's value as Sentry takes it: one line, not too long.
fn tag(text: &str) -> String {
    first_chars(text.trim(), MAX_TAG_CHARS).replace(['\n', '\r'], " ")
}

/// What Sentry groups a report by: reports with the same words are one issue
/// (<https://docs.sentry.io/platforms/native/usage/sdk-fingerprinting/>).
fn fingerprint(id: &ReportId, crash: Option<&CrashSite>, has_dump: bool) -> Vec<String> {
    match crash {
        Some(crash) => vec![crash_type(crash.kind).to_string(), crash.place.clone()],
        // The dump's own stack says which crash it is, once Sentry has read it.
        None if has_dump => vec!["{{ default }}".to_string()],
        // Two people's words are not the same problem because they look alike.
        None => vec![id.as_str().to_string()],
    }
}

/// A crash's kind as Sentry shows it in an issue's title.
fn crash_type(kind: CrashKind) -> &'static str {
    match kind {
        CrashKind::GameCrash => "Game crash",
        CrashKind::GameFreeze => "Game freeze",
        CrashKind::StudioPanic => "Studio crash",
    }
}

/// The event as JSON. It names the versions, what the user picked and where a
/// crash was, and no user, PC, address or install.
fn event(
    id: &ReportId,
    details: &EventDetails<'_>,
    has_dump: bool,
    now: chrono::DateTime<chrono::Utc>,
) -> Value {
    let v = details.versions;
    let level = match details.kind {
        ReportKind::Problem => "error",
        ReportKind::Suggestion => "info",
    };
    let mut tags = json!({
        "report_id": id.short(),
        "kind": details.kind,
        "engine": tag(&v.engine),
        "hlae": tag(&v.hlae),
        "windows": tag(&v.windows),
    });
    if let Some(place) = details.place {
        tags["where"] = json!(place);
    }
    if let Some(crash) = details.crash {
        tags["crash"] = json!(tag(&crash.place));
        if let Some(issue) = crash.known_issue() {
            tags["known_crash"] = json!(issue);
        }
    }
    let mut event = json!({
        "event_id": id.as_str(),
        "timestamp": now.timestamp(),
        "platform": "native",
        "level": level,
        "logger": "report",
        "release": format!("dod-studio@{}", tag(&v.studio)),
        "environment": tag(&v.channel),
        "message": { "formatted": first_chars(details.text, MAX_MESSAGE_CHARS) },
        "tags": tags,
        "fingerprint": fingerprint(id, details.crash, has_dump),
    });
    if let Some(crash) = details.crash {
        // The issue's title: `Game crash: hw.dll+0x6c839 - The engine's ...`.
        // For a report with a dump, Sentry shows what it reads in the dump
        // instead; the fingerprint and the tags stay.
        let value = match crash.known {
            Some(known) => format!("{} - {known}", crash.place),
            None => crash.place.clone(),
        };
        event["exception"] = json!({
            "values": [{ "type": crash_type(crash.kind), "value": value }],
        });
    }
    event
}

fn push_item(out: &mut Vec<u8>, header: &Value, payload: &[u8]) {
    out.extend_from_slice(header.to_string().as_bytes());
    out.push(b'\n');
    out.extend_from_slice(payload);
    out.push(b'\n');
}

/// The envelope for one report, ready to post. It carries no time of sending:
/// Sentry would take a report that waited in the outbox for one from a PC
/// whose clock is behind.
pub fn build(
    id: &ReportId,
    details: &EventDetails<'_>,
    files: &[Attachment],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<u8> {
    let has_dump = files.iter().any(|f| f.kind == AttachmentKind::Minidump);
    let event = event(id, details, has_dump, now).to_string();
    let mut out = json!({ "event_id": id.as_str() }).to_string().into_bytes();
    out.push(b'\n');
    push_item(
        &mut out,
        &json!({ "type": "event", "length": event.len(), "content_type": "application/json" }),
        event.as_bytes(),
    );
    for file in files {
        let header = file.kind.header(&file.name, file.bytes.len());
        push_item(&mut out, &header, &file.bytes);
    }
    out
}

/// What an envelope says about its report, for the list of waiting ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeSummary {
    /// The first line of what the user wrote.
    pub title: String,
    pub written_unix_secs: i64,
}

/// Reads an envelope [`build`] wrote, or `None` when `bytes` isn't one.
pub fn summary(bytes: &[u8]) -> Option<EnvelopeSummary> {
    let mut lines = bytes.splitn(4, |&b| b == b'\n');
    let (_, _, event) = (lines.next()?, lines.next()?, lines.next()?);
    let event: Value = serde_json::from_slice(event).ok()?;
    let text = event["message"]["formatted"].as_str()?;
    let title = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(EnvelopeSummary {
        title: title.to_string(),
        written_unix_secs: event["timestamp"].as_i64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn versions() -> ReportVersions {
        ReportVersions {
            studio: "0.2.1-17".into(),
            channel: "experimental".into(),
            engine: "25th Anniversary".into(),
            hlae: "2.194.0".into(),
            windows: "Windows 11 Home (build 26300)".into(),
        }
    }

    fn built(text: &str, kind: ReportKind, files: &[Attachment]) -> (ReportId, Vec<u8>) {
        built_for(text, kind, files, None)
    }

    fn built_for(
        text: &str,
        kind: ReportKind,
        files: &[Attachment],
        crash: Option<&CrashSite>,
    ) -> (ReportId, Vec<u8>) {
        let id = ReportId::random();
        let versions = versions();
        let details = EventDetails {
            text,
            kind,
            place: (kind == ReportKind::Problem).then_some(ReportPlace::Game),
            versions: &versions,
            crash,
        };
        let now = chrono::Utc.with_ymd_and_hms(2026, 12, 25, 9, 0, 0).unwrap();
        let bytes = build(&id, &details, files, now);
        (id, bytes)
    }

    /// The items of an envelope: each header and its payload, read by the
    /// lengths as the relay reads them.
    fn items(bytes: &[u8]) -> (Value, Vec<(Value, Vec<u8>)>) {
        let line = |at: usize| {
            let end = at + bytes[at..].iter().position(|&b| b == b'\n').unwrap();
            (serde_json::from_slice(&bytes[at..end]).unwrap(), end + 1)
        };
        let (header, mut at) = line(0);
        let mut found = Vec::new();
        while at < bytes.len() {
            let (item, start): (Value, usize) = line(at);
            let end = start + item["length"].as_u64().unwrap() as usize;
            assert_eq!(bytes[end], b'\n');
            found.push((item, bytes[start..end].to_vec()));
            at = end + 1;
        }
        (header, found)
    }

    #[test]
    fn a_report_is_one_event_and_its_files_byte_for_byte() {
        let files = [
            Attachment {
                name: "dodstudio-report.zip".into(),
                bytes: b"PK\n\n\x00zip".to_vec(),
                kind: AttachmentKind::File,
            },
            Attachment {
                name: "crash_1.dmp".into(),
                bytes: b"MDMP\n".to_vec(),
                kind: AttachmentKind::Minidump,
            },
        ];
        let (id, bytes) = built("It froze\nOn dod_anzio", ReportKind::Problem, &files);
        let (header, items) = items(&bytes);
        assert_eq!(header, json!({ "event_id": id.as_str() }));
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].0["type"], "event");
        assert_eq!(items[1].0["attachment_type"], "event.attachment");
        assert_eq!(items[1].1, files[0].bytes);
        assert_eq!(items[2].0["attachment_type"], "event.minidump");
        assert_eq!(items[2].1, files[1].bytes);
    }

    #[test]
    fn the_event_holds_the_text_the_picks_and_the_versions_and_nothing_else() {
        let (id, bytes) = built("It froze", ReportKind::Problem, &[]);
        let event: Value = serde_json::from_slice(&items(&bytes).1[0].1).unwrap();
        assert_eq!(
            event,
            json!({
                "event_id": id.as_str(),
                "timestamp": 1_798_189_200,
                "platform": "native",
                "level": "error",
                "logger": "report",
                "release": "dod-studio@0.2.1-17",
                "environment": "experimental",
                "message": { "formatted": "It froze" },
                "tags": {
                    "report_id": id.short(),
                    "kind": "problem",
                    "engine": "25th Anniversary",
                    "hlae": "2.194.0",
                    "windows": "Windows 11 Home (build 26300)",
                    "where": "game",
                },
                "fingerprint": [id.as_str()],
            })
        );
    }

    fn event_for(files: &[Attachment], crash: Option<&CrashSite>) -> (ReportId, Value) {
        let (id, bytes) = built_for("It froze", ReportKind::Problem, files, crash);
        let event = serde_json::from_slice(&items(&bytes).1[0].1).unwrap();
        (id, event)
    }

    #[test]
    fn reports_of_one_crash_are_one_issue_named_after_it() {
        let known = crate::crash_maps::known_cause("hw.dll+0x6c839");
        assert!(known.is_some());
        let crash = CrashSite {
            kind: CrashKind::GameCrash,
            place: "hw.dll+0x6c839".into(),
            known,
        };
        let (first, event) = event_for(&[], Some(&crash));
        let (second, again) = event_for(&[], Some(&crash));
        assert_ne!(first, second);
        assert_eq!(event["fingerprint"], again["fingerprint"]);
        assert_eq!(
            event["fingerprint"],
            json!(["Game crash", "hw.dll+0x6c839"])
        );
        assert_eq!(event["tags"]["crash"], "hw.dll+0x6c839");
        assert_eq!(event["tags"]["known_crash"], "#384");
        let title = &event["exception"]["values"][0];
        assert_eq!(title["type"], "Game crash");
        let value = title["value"].as_str().unwrap();
        assert!(
            value.starts_with("hw.dll+0x6c839 - The engine's"),
            "{value}"
        );
        assert_eq!(event["message"]["formatted"], "It froze");
    }

    #[test]
    fn a_freeze_and_a_crash_at_one_place_are_two_issues() {
        let at = |kind| CrashSite {
            kind,
            place: "hw.dll+0x1".into(),
            known: None,
        };
        let (_, crash) = event_for(&[], Some(&at(CrashKind::GameCrash)));
        let (_, freeze) = event_for(&[], Some(&at(CrashKind::GameFreeze)));
        assert_ne!(crash["fingerprint"], freeze["fingerprint"]);
        assert_eq!(freeze["tags"]["known_crash"], Value::Null);
        assert_eq!(freeze["exception"]["values"][0]["value"], "hw.dll+0x1");
    }

    #[test]
    fn a_dump_of_an_unknown_crash_is_grouped_by_its_own_stack() {
        let dump = Attachment {
            name: "hl.exe.42.dmp".into(),
            bytes: b"MDMP".to_vec(),
            kind: AttachmentKind::Minidump,
        };
        let (_, event) = event_for(&[dump], None);
        assert_eq!(event["fingerprint"], json!(["{{ default }}"]));
        assert_eq!(event["exception"], Value::Null);
    }

    #[test]
    fn a_suggestion_has_no_place_and_is_not_an_error() {
        let (_, bytes) = built("A dark theme", ReportKind::Suggestion, &[]);
        let event: Value = serde_json::from_slice(&items(&bytes).1[0].1).unwrap();
        assert_eq!(event["level"], "info");
        assert_eq!(event["tags"]["where"], Value::Null);
    }

    #[test]
    fn a_long_text_is_cut_at_a_whole_character() {
        let (_, bytes) = built(&"é".repeat(9000), ReportKind::Problem, &[]);
        let event: Value = serde_json::from_slice(&items(&bytes).1[0].1).unwrap();
        let text = event["message"]["formatted"].as_str().unwrap();
        assert_eq!(text.chars().count(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn an_envelopes_summary_is_its_first_written_line_and_its_time() {
        let (_, bytes) = built("\n  It \"froze\"  \nmore", ReportKind::Problem, &[]);
        assert_eq!(
            summary(&bytes),
            Some(EnvelopeSummary {
                title: "It \"froze\"".into(),
                written_unix_secs: 1_798_189_200,
            })
        );
        assert_eq!(summary(b"not an envelope"), None);
        assert_eq!(summary(b"{}\n{}\n{}\n"), None);
    }

    #[test]
    fn only_32_lower_case_hex_digits_are_an_id() {
        let id = ReportId::random();
        assert_eq!(ReportId::parse(id.as_str()), Some(id.clone()));
        assert_eq!(id.short().len(), 8);
        for bad in ["", "..", "0123", &"G".repeat(32), &"A".repeat(32)] {
            assert_eq!(ReportId::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_size_limit_is_the_relays() {
        let relay = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../relay/src/relay.mjs");
        let source = std::fs::read_to_string(relay).unwrap();
        assert!(source.contains("export const MAX_REPORT_BYTES = 10 * 1024 * 1024;"));
        assert_eq!(MAX_ENVELOPE_BYTES, 10 * 1024 * 1024);
    }
}
