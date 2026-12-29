use super::*;
use crate::test_support::Scratch;
use crate::test_support::http_server::{headers, serve};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const NOTHING_LISTENS: &str = "http://127.0.0.1:1/latest";

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

const DAY: u64 = 24 * 60 * 60;
const NOW: u64 = 100 * DAY;

/// A server that answers every request with `body`, and how often it was asked.
fn github(body: &'static str) -> (String, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let url = serve(move |mut stream| {
        count.fetch_add(1, Ordering::SeqCst);
        headers(&mut stream, body.len());
        let _ = stream.write_all(body.as_bytes());
    });
    (url, asked)
}

#[test]
fn versions_compare_by_number_and_a_missing_part_is_zero() {
    let version = |text| Version::parse(text).unwrap();
    assert!(version("v2.192.10") > version("2.192.4.0+55ebb71"));
    assert!(version("2.195") > version("2.194.9"));
    assert_eq!(version("v2.194.0"), version("2.194.0.0"));
}

#[test]
fn text_that_is_not_only_numbers_is_no_version() {
    for text in [
        "",
        "v",
        "latest",
        "2.195.0-beta",
        "2..1",
        "2.1.0.0.1",
        "2.-1",
        " 2.1",
    ] {
        assert_eq!(Version::parse(text), None, "{text:?}");
    }
}

#[test]
fn a_version_reads_as_hlae_names_its_releases() {
    assert_eq!(Version::parse("2.194.0.0").unwrap().to_string(), "2.194.0");
    assert_eq!(
        Version::parse("2.194.0.3").unwrap().to_string(),
        "2.194.0.3"
    );
}

#[test]
fn a_tag_with_anything_after_its_numbers_never_reaches_an_address() {
    assert_eq!(newer_than("v99.0.0+/../../other", "2.194.0.0"), None);
    assert_eq!(newer_than("v99.0.0/../x", "2.194.0.0"), None);
}

#[test]
fn a_newer_release_names_both_versions_and_its_page() {
    let newer = newer_than("v99.1.0", "2.192.4.0+55ebb71").unwrap();
    assert_eq!(newer.latest, "99.1.0");
    assert_eq!(newer.installed, "2.192.4");
    assert_eq!(newer.tested, TESTED_VERSION);
    assert!(newer.untested);
    assert_eq!(
        newer.url,
        "https://github.com/advancedfx/advancedfx/releases/tag/v99.1.0"
    );
}

#[test]
fn a_release_as_new_as_the_tested_one_is_not_called_untested() {
    let newer = newer_than(&format!("v{TESTED_VERSION}"), "2.100.0.0").unwrap();
    assert!(!newer.untested);
}

#[test]
fn the_same_or_an_older_release_says_nothing() {
    assert_eq!(newer_than("v2.194.0", "2.194.0.0"), None);
    assert_eq!(newer_than("v2.193.0", "2.194.0.0"), None);
}

#[test]
fn the_newest_release_is_read_and_kept_for_the_setup_page() {
    let dir = Scratch::new("hlae-release-read");
    let (url, _) = github(r#"{"tag_name": "v2.195.0", "name": "HLAE 2.195.0", "draft": false}"#);
    assert_eq!(
        look_if_due(&url, dir.path(), at(NOW)),
        Ok(Some("2.195.0".to_string()))
    );
    assert_eq!(
        read_last_look(dir.path()).unwrap(),
        LastLook {
            looked_at_unix_secs: NOW,
            latest_tag: Some("v2.195.0".to_string())
        }
    );
}

#[test]
fn github_is_asked_once_a_day_at_most() {
    let dir = Scratch::new("hlae-release-daily");
    let (url, asked) = github(r#"{"tag_name": "v2.195.0"}"#);
    let look = |secs| look_if_due(&url, dir.path(), at(secs)).unwrap();
    assert!(look(NOW).is_some());
    assert!(look(NOW + 1).is_none());
    assert!(look(NOW + DAY - 1).is_none());
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert!(look(NOW + DAY).is_some());
}

#[test]
fn a_failed_look_counts_as_the_days_one_and_keeps_the_last_answer() {
    let dir = Scratch::new("hlae-release-offline");
    let known = LastLook {
        looked_at_unix_secs: NOW - DAY,
        latest_tag: Some("v2.195.0".to_string()),
    };
    save_last_look(dir.path(), &known).unwrap();
    assert!(matches!(
        look_if_due(NOTHING_LISTENS, dir.path(), at(NOW)),
        Err(LookError::NoAnswer(_))
    ));
    assert_eq!(
        look_if_due(NOTHING_LISTENS, dir.path(), at(NOW + 60)),
        Ok(None)
    );
    assert_eq!(
        read_last_look(dir.path()).unwrap().latest_tag,
        known.latest_tag
    );
}

#[test]
fn a_look_dated_in_the_future_does_not_hold_the_next_one_back() {
    let look = LastLook {
        looked_at_unix_secs: NOW + 400 * DAY,
        latest_tag: None,
    };
    assert!(is_due(&look, NOW));
}

#[test]
fn github_is_not_asked_when_the_look_cannot_be_saved() {
    let dir = Scratch::new("hlae-release-unsaved");
    let (url, asked) = github(r#"{"tag_name": "v2.195.0"}"#);
    let missing = dir.path().join("no-such-folder");
    assert!(matches!(
        look_if_due(&url, &missing, at(NOW)),
        Err(LookError::NotAsked(_))
    ));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[test]
fn github_is_not_asked_when_the_last_look_cannot_be_read() {
    let dir = Scratch::new("hlae-release-unread");
    let (url, asked) = github(r#"{"tag_name": "v2.195.0"}"#);
    // A folder in the file's place: there, and not readable as a file.
    std::fs::create_dir(file(dir.path())).unwrap();
    assert!(matches!(
        look_if_due(&url, dir.path(), at(NOW)),
        Err(LookError::NotAsked(_))
    ));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[test]
fn a_file_that_holds_something_else_reads_as_never_looked() {
    let dir = Scratch::new("hlae-release-broken");
    std::fs::write(file(dir.path()), "{not json").unwrap();
    assert_eq!(read_last_look(dir.path()).unwrap(), LastLook::default());
}

#[test]
fn an_answer_that_cannot_be_saved_is_named_and_not_called_unasked() {
    let dir = Scratch::new("hlae-release-unkept");
    let look_file = file(dir.path());
    let url = serve(move |mut stream| {
        // Between the look's two saves, something else takes the file's place.
        std::fs::remove_file(&look_file).unwrap();
        std::fs::create_dir(&look_file).unwrap();
        let body = r#"{"tag_name": "v2.195.0"}"#;
        headers(&mut stream, body.len());
        let _ = stream.write_all(body.as_bytes());
    });
    let Err(LookError::NotKept(text)) = look_if_due(&url, dir.path(), at(NOW)) else {
        panic!("the answer could not be saved");
    };
    assert!(text.contains("2.195.0"), "{text}");
    assert!(!text.contains("not asked"), "{text}");
}

#[test]
fn looks_at_once_ask_github_once() {
    let (url, asked) = github(r#"{"tag_name": "v2.195.0"}"#);
    // Several folders: one round alone can pass by luck.
    for round in 1..=5 {
        let dir = Scratch::new(format!("hlae-release-at-once-{round}"));
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    look_if_due(&url, dir.path(), at(NOW)).unwrap()
                });
            }
        });
        assert_eq!(asked.load(Ordering::SeqCst), round);
    }
}

#[test]
fn a_reply_without_a_version_is_an_error() {
    let unreadable = |json| matches!(parse_latest(json), Err(LookError::Unreadable(_)));
    assert!(unreadable(r#"{"message": "API rate limit exceeded"}"#));
    assert!(unreadable(r#"{"tag_name": "nightly"}"#));
    assert!(unreadable("<html>"));
}

#[test]
fn the_tested_version_is_one_this_file_can_read() {
    assert!(Version::parse(TESTED_VERSION).is_some());
}

#[test]
fn an_hlae_that_is_not_there_gets_no_note() {
    let dir = Scratch::new("hlae-release-no-exe");
    let look = LastLook {
        looked_at_unix_secs: NOW,
        latest_tag: Some("v99.0.0".to_string()),
    };
    save_last_look(dir.path(), &look).unwrap();
    assert_eq!(
        newer_than_installed(dir.path(), &dir.path().join("HLAE.exe")),
        None
    );
}

/// The whole path on a real file: `cmd.exe` stands in for HLAE.exe.
#[cfg(windows)]
#[test]
fn an_older_installed_exe_gets_the_note() {
    let dir = Scratch::new("hlae-release-exe");
    let look = LastLook {
        looked_at_unix_secs: NOW,
        latest_tag: Some("v999.0.0".to_string()),
    };
    save_last_look(dir.path(), &look).unwrap();
    let root = std::env::var_os("SystemRoot").expect("SystemRoot is set on Windows");
    let cmd_exe = Path::new(&root).join("System32").join("cmd.exe");
    let newer = newer_than_installed(dir.path(), &cmd_exe).unwrap();
    assert_eq!(newer.latest, "999.0.0");
}
