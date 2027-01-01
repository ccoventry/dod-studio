use super::*;
use crate::test_support::Scratch;

/// A mirror nothing answers on, so every fetch falls through to the PC.
const NO_MIRROR: &str = "https://127.0.0.1:9/dod/";

#[test]
fn the_url_is_the_wad_beside_the_game_folders_files() {
    assert_eq!(
        wad_url(crate::maps::DEFAULT_MIRROR, "anjou2.wad").unwrap(),
        "https://fastdl.ktpdod.com/dod/anjou2.wad"
    );
    // The mirror's names are lower case, whatever spelling the map uses.
    assert_eq!(
        wad_url(crate::maps::DEFAULT_MIRROR, "Anjou2.WAD").unwrap(),
        "https://fastdl.ktpdod.com/dod/anjou2.wad"
    );
}

/// [`fetch_wad_from`] for `name` on a local plain-http mirror, which
/// `wad_url` refuses (#2162).
fn fetch_from_local_mirror(
    name: &str,
    addon: &Path,
    sources: &WadSources,
    control: Control<'_>,
) -> Result<WadOutcome, FetchWadError> {
    let url = format!("{}{name}", sources.mirror);
    fetch_wad_from(url, name, addon, &sources.installs, control, &mut |_| {})
}

#[test]
fn a_mirror_that_is_not_https_is_refused() {
    assert_eq!(
        wad_url("http://x/dod/", "a.wad"),
        Err(FetchWadError::MirrorNotHttps)
    );
}

/// A mirror that answers every request with a 200 and a web page.
fn page_mirror() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            let body = b"<html>captive portal</html>";
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
    });
    format!("http://127.0.0.1:{port}/dod/")
}

#[test]
fn a_mirror_page_that_is_not_a_wad_falls_back_to_another_installs_copy() {
    let dir = Scratch::new("wad_fetch_portal");
    let other = dir.join("pre");
    std::fs::create_dir_all(other.join("dod")).unwrap();
    std::fs::write(other.join("dod").join("x.wad"), wad(b"good")).unwrap();
    let addon = dir.join("dod_addon");
    let sources = WadSources {
        mirror: page_mirror(),
        installs: vec![other.clone()],
    };
    let outcome =
        fetch_from_local_mirror("x.wad", &addon, &sources, Control::uncancellable()).unwrap();
    assert_eq!(
        outcome.source,
        WadSource::Copy(other.join("dod").join("x.wad"))
    );
    assert_eq!(std::fs::read(addon.join("x.wad")).unwrap(), wad(b"good"));
}

#[test]
fn a_wad_name_that_could_escape_the_url_or_the_folder_is_refused() {
    for bad in [
        "../x.wad", "a/b.wad", r"a\b.wad", "x.bsp", ".wad", "a b.wad", "",
    ] {
        assert!(!is_safe_wad_name(bad), "{bad}");
        assert!(wad_url(crate::maps::DEFAULT_MIRROR, bad).is_err(), "{bad}");
    }
    assert!(is_safe_wad_name("kami-platinum.wad"));
    assert!(is_safe_wad_name("De_Westwood_BTM2.WAD"));
}

/// A whole WAD with no lumps and `tail` after its header.
fn wad(tail: &[u8]) -> Vec<u8> {
    let mut bytes = b"WAD3".to_vec();
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&12i32.to_le_bytes());
    bytes.extend_from_slice(tail);
    bytes
}

/// A WAD with `lumps` directory entries, cut `short` bytes before its end.
fn cut_wad(lumps: i32, short: usize) -> Vec<u8> {
    let mut bytes = b"WAD2".to_vec();
    bytes.extend_from_slice(&lumps.to_le_bytes());
    bytes.extend_from_slice(&100i32.to_le_bytes());
    bytes.resize(100 + 32 * lumps as usize - short, 0);
    bytes
}

/// #1641 review: a WAD sent with no Content-Length and cut short reads as
/// complete, so the check looks for its lump directory inside the bytes.
#[test]
fn a_wad_cut_before_the_end_of_its_directory_is_not_a_wad() {
    assert!(is_wad(&cut_wad(3, 0)));
    assert!(!is_wad(&cut_wad(3, 1)));
    assert!(!is_wad(&cut_wad(3, 96)));
    assert!(!is_wad(b"WAD3"));
    let mut negative = wad(b"");
    negative[4] = 0xff;
    negative[7] = 0xff;
    assert!(!is_wad(&negative));
}

#[test]
fn only_a_wad2_or_wad3_header_is_a_wad() {
    assert!(is_wad(&wad(b"")));
    assert!(is_wad(&cut_wad(0, 0)));
    assert!(!is_wad(b"<html>"));
    assert!(!is_wad(b""));
}

#[test]
fn an_install_with_the_wad_is_found_in_its_dod_folders_first() {
    let dir = Scratch::new("wad_fetch_find");
    let pre = dir.join("pre");
    for folder in ["cstrike", "dod_movies"] {
        std::fs::create_dir_all(pre.join(folder)).unwrap();
        std::fs::write(pre.join(folder).join("Anjou2.WAD"), b"WAD3").unwrap();
    }
    let empty = dir.join("stock");
    std::fs::create_dir_all(empty.join("dod")).unwrap();

    assert_eq!(
        find_wad_on_pc("anjou2.wad", &[empty.clone(), pre.clone()]),
        Some(pre.join("dod_movies").join("Anjou2.WAD"))
    );
    assert_eq!(find_wad_on_pc("other.wad", &[empty, pre]), None);
}

#[test]
fn a_wad_no_install_has_and_no_mirror_serves_is_not_found_and_nothing_is_written() {
    let dir = Scratch::new("wad_fetch_none");
    let addon = dir.join("dod_addon");
    let sources = WadSources {
        mirror: NO_MIRROR.into(),
        installs: vec![dir.join("nowhere")],
    };
    let err = fetch_wad(
        "gone.wad",
        &addon,
        &sources,
        Control::uncancellable(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, FetchWadError::NotFound { .. }), "{err:?}");
    assert!(!addon.exists());
}

#[test]
fn a_wad_another_install_has_is_copied_into_the_addon_folder_with_its_progress() {
    let dir = Scratch::new("wad_fetch_copy");
    let other = dir.join("pre");
    std::fs::create_dir_all(other.join("dod")).unwrap();
    let mut body = wad(b"");
    body.resize(200_000, 7);
    std::fs::write(other.join("dod").join("anjou2.wad"), &body).unwrap();
    let addon = dir.join("post").join("dod_addon");
    let sources = WadSources {
        mirror: NO_MIRROR.into(),
        installs: vec![other.clone()],
    };

    let mut copied = 0;
    let outcome = fetch_wad(
        "anjou2.wad",
        &addon,
        &sources,
        Control::uncancellable(),
        &mut |step| {
            if let WadStep::Copied { chunk, total } = step {
                assert_eq!(total, Some(200_000));
                copied += chunk;
            }
        },
    )
    .unwrap();

    assert_eq!(copied, 200_000);
    assert_eq!(
        outcome.source,
        WadSource::Copy(other.join("dod").join("anjou2.wad"))
    );
    assert_eq!(std::fs::read(addon.join("anjou2.wad")).unwrap(), body);
    assert!(!addon.join("anjou2.wad.part").exists());
}

#[test]
fn a_file_without_a_wad_header_is_not_installed() {
    let dir = Scratch::new("wad_fetch_not_wad");
    let other = dir.join("pre");
    std::fs::create_dir_all(other.join("dod")).unwrap();
    std::fs::write(other.join("dod").join("x.wad"), b"<html>not found</html>").unwrap();
    let addon = dir.join("dod_addon");
    let sources = WadSources {
        mirror: NO_MIRROR.into(),
        installs: vec![other],
    };
    let err = fetch_wad(
        "x.wad",
        &addon,
        &sources,
        Control::uncancellable(),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, FetchWadError::NotAWad { .. }), "{err:?}");
    assert!(!addon.join("x.wad").exists());
}

#[test]
fn a_wad_already_in_the_addon_folder_is_left_alone() {
    let dir = Scratch::new("wad_fetch_there");
    let addon = dir.join("dod_addon");
    std::fs::create_dir_all(&addon).unwrap();
    std::fs::write(addon.join("ANJOU2.wad"), b"mine").unwrap();
    let sources = WadSources {
        mirror: NO_MIRROR.into(),
        installs: vec![],
    };
    let outcome = fetch_wad(
        "anjou2.wad",
        &addon,
        &sources,
        Control::uncancellable(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.source, WadSource::AlreadyThere);
    assert_eq!(std::fs::read(addon.join("ANJOU2.wad")).unwrap(), b"mine");
}

#[test]
fn fetching_several_wads_answers_each_in_order() {
    let dir = Scratch::new("wad_fetch_several");
    let other = dir.join("pre");
    std::fs::create_dir_all(other.join("dod")).unwrap();
    std::fs::write(other.join("dod").join("a.wad"), wad(b"a")).unwrap();
    let addon = dir.join("dod_addon");
    let sources = WadSources {
        mirror: NO_MIRROR.into(),
        installs: vec![other],
    };
    let mut indexes = Vec::new();
    let results = fetch_wads(
        &["a.wad".into(), "gone.wad".into()],
        &addon,
        &sources,
        Control::uncancellable(),
        &mut |index, _| indexes.push(index),
    );
    assert!(results[0].is_ok());
    assert!(results[1].is_err());
    assert!(
        indexes.iter().all(|i| *i == 0),
        "only a.wad had chunks: {indexes:?}"
    );
}

/// A mirror that answers with headers, then sends nothing and keeps the
/// connection open: the stall #1616 froze Get WADs on.
fn stalled_mirror() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut request = [0u8; 2048];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: 4000000\r\nConnection: close\r\n\r\nWAD3"
                );
                std::thread::sleep(std::time::Duration::from_secs(10));
            });
        }
    });
    format!("http://127.0.0.1:{port}/dod/")
}

fn short_stall(is_cancelled: &dyn Fn() -> bool) -> Control<'_> {
    Control {
        stall: std::time::Duration::from_millis(300),
        is_cancelled,
    }
}

#[test]
fn a_mirror_that_stalls_is_given_up_and_another_installs_copy_is_used() {
    let dir = Scratch::new("wad_fetch_stall");
    let other = dir.join("pre");
    std::fs::create_dir_all(other.join("dod")).unwrap();
    std::fs::write(other.join("dod").join("x.wad"), wad(b"good")).unwrap();
    let addon = dir.join("dod_addon");
    let sources = WadSources {
        mirror: stalled_mirror(),
        installs: vec![other.clone()],
    };
    let started = std::time::Instant::now();
    let outcome =
        fetch_from_local_mirror("x.wad", &addon, &sources, short_stall(&|| false)).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(
        outcome.source,
        WadSource::Copy(other.join("dod").join("x.wad"))
    );
    assert_eq!(std::fs::read(addon.join("x.wad")).unwrap(), wad(b"good"));
}

#[test]
fn a_mirror_that_stalls_and_no_install_has_it_says_it_stalled() {
    let dir = Scratch::new("wad_fetch_stall_none");
    let addon = dir.join("dod_addon");
    let sources = WadSources {
        mirror: stalled_mirror(),
        installs: vec![],
    };
    let err =
        fetch_from_local_mirror("x.wad", &addon, &sources, short_stall(&|| false)).unwrap_err();
    assert!(matches!(err, FetchWadError::NotFound { .. }), "{err:?}");
    assert!(err.to_string().contains("sent nothing"), "{err}");
    assert!(!addon.join("x.wad").exists());
}

#[test]
fn a_cancel_mid_stall_stops_without_trying_the_installs_or_writing() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = Scratch::new("wad_fetch_cancel");
    let other = dir.join("pre");
    std::fs::create_dir_all(other.join("dod")).unwrap();
    std::fs::write(other.join("dod").join("x.wad"), wad(b"good")).unwrap();
    let addon = dir.join("dod_addon");
    // An https mirror, as `wad_url` asks (#2162), whose server never answers
    // the TLS hello, so the fetch stalls before any reply.
    let silent = crate::test_support::http_server::serve(crate::test_support::http_server::hold);
    let sources = WadSources {
        mirror: silent
            .replace("http://", "https://")
            .replace("/file.bin", "/dod/"),
        installs: vec![other],
    };
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let flip = std::sync::Arc::clone(&cancel);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        flip.store(true, Ordering::SeqCst);
    });
    let is_cancelled = || cancel.load(Ordering::SeqCst);
    let control = Control {
        stall: std::time::Duration::from_secs(30),
        is_cancelled: &is_cancelled,
    };
    let started = std::time::Instant::now();
    let results = fetch_wads(
        &["x.wad".into(), "y.wad".into()],
        &addon,
        &sources,
        control,
        &mut |_, _| {},
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Err(FetchWadError::Cancelled))),
        "{results:?}"
    );
    assert!(!addon.join("x.wad").exists());
}
