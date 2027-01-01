//! No text a log or a dump can hold makes the scrub, the mask or the cut panic: a
//! release build aborts on a panic, which would close Studio during Save
//! (#1621 review: a 3-byte character right before a driveless path did).

use super::cut_paths::cut_folder_paths;
use super::identity::Identity;
use super::mask::{mask_bytes, mask_contacts, mask_text};
use super::scrub::scrub_text;
use super::secrets::hide_secret_values;
use super::user_name::hide_user_name;

/// Pieces a path to a profile is made of, whole driveless paths, and
/// multi-byte characters of 2, 3 and 4 bytes to put around and between
/// them.
const FRAGMENTS: [&str; 48] = [
    "D:",
    "E:",
    "/",
    "\\",
    "\\\\",
    "Users",
    "users",
    "Profiles",
    "Name",
    "Jane",
    "Jane Someone",
    "%5C",
    "%2f",
    "%3A",
    "-",
    "--",
    "c--",
    "/mnt/",
    "/cygdrive/",
    "file:///",
    "?",
    "UNC",
    "é",
    "日",
    "😀",
    "“",
    "→",
    "：",
    ".dll",
    "BOX7",
    "@",
    " ",
    "\\Users\\Name\\",
    "/users/name/",
    "\\Profiles\\Jane\\",
    "/e/Jane/",
    "mail.example",
    "A_TOKEN=",
    "=",
    "\0",
    "\\AppData\\",
    "%40",
    "eyJabcdefghij.klmnopqrstuv",
    "Bearer abcdefghijklmnop",
    "Authorization: Basic ",
    "abcdefgh",
    "\\u0040",
    "\u{7}",
];

/// A small deterministic generator (an LCG), so a failure repeats.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize
    }
}

fn identities() -> Vec<Identity> {
    vec![
        Identity::from_profile(r"D:\Users\Name"),
        Identity {
            computer_name: Some("BOX7".to_string()),
            steam_logins: vec!["fraglord77".to_string()],
            ..Identity::from_profile(r"E:\Profiles\Jane Someone")
        },
        Identity::from_profile(r"E:\Jane"),
        Identity {
            home_short: Some("PROFIL~1".to_string()),
            ..Identity::from_profile(r"\\server\Profiles\Jane")
        },
        // A non-ASCII drive letter, and empty names where a name is set.
        Identity::from_profile(r"É:\Jane"),
        Identity {
            computer_name: Some(String::new()),
            short_name: Some(String::new()),
            steam_logins: vec![String::new()],
            ..Identity::from_profile(r"D:\Users\Name")
        },
    ]
}

/// The forms a dump can hold text in: 8-bit, UTF-16, UTF-16 at an odd
/// offset, cut short by 1 to 3 bytes, and with random bytes inserted.
fn dump_forms(text: &str, rng: &mut Lcg) -> Vec<Vec<u8>> {
    let narrow = text.as_bytes().to_vec();
    let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut odd = vec![0xAB];
    odd.extend(&utf16);
    let mut short = utf16.clone();
    short.truncate(short.len().saturating_sub(1 + rng.next() % 3));
    let mut noisy = narrow.clone();
    for _ in 0..1 + rng.next() % 4 {
        let at = rng.next() % (noisy.len() + 1);
        noisy.insert(at, rng.next() as u8);
    }
    vec![narrow, utf16, odd, short, noisy]
}

fn random_text(rng: &mut Lcg) -> String {
    let pieces = 1 + rng.next() % 12;
    (0..pieces)
        .map(|_| FRAGMENTS[rng.next() % FRAGMENTS.len()])
        .collect()
}

#[test]
fn the_scrub_and_the_user_name_pass_never_panic_on_multi_byte_text() {
    let mut rng = Lcg(1621);
    let identities = identities();
    for _ in 0..20_000 {
        let text = random_text(&mut rng);
        for identity in &identities {
            scrub_text(&text, identity);
            hide_user_name(&text, identity, |text| cut_folder_paths(&text));
        }
    }
}

/// What a path in a log line is made of and what can end one, besides
/// [`FRAGMENTS`].
const PATH_FRAGMENTS: [&str; 24] = [
    "\"",
    "\\\"",
    "'",
    "`",
    "”",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "..",
    ".",
    "~",
    "%TEMP%",
    "<user>",
    "<",
    "|",
    ".dem",
    ".mp4 clips",
    "3/40",
    "MB/s",
    "and/or",
    "https://",
];

#[test]
fn the_folder_cut_never_panics() {
    let mut rng = Lcg(2147);
    for _ in 0..100_000 {
        let pieces = 1 + rng.next() % 12;
        let text: String = (0..pieces)
            .map(|_| {
                let at = rng.next() % (FRAGMENTS.len() + PATH_FRAGMENTS.len());
                FRAGMENTS
                    .get(at)
                    .unwrap_or_else(|| &PATH_FRAGMENTS[at - FRAGMENTS.len()])
            })
            .copied()
            .collect();
        cut_folder_paths(&text);
    }
}

/// Pieces a folder's name can be made of.
const FOLDER_FRAGMENTS: [&str; 14] = [
    "Jane", " ", "'s", "(x)", "[2026]", "{a}", ", ", ".mp4", ".", "é", "3", " MB", " and", "-",
];

#[test]
fn no_folder_of_a_quoted_path_is_left() {
    let mut rng = Lcg(934);
    for _ in 0..50_000 {
        let folder = |rng: &mut Lcg| -> String {
            let pieces = rng.next() % 5;
            let name: String = (0..pieces)
                .map(|_| FOLDER_FRAGMENTS[rng.next() % FOLDER_FRAGMENTS.len()])
                .collect();
            format!("F{name}F")
        };
        let separator = ["\\", "/", "\\\\"][rng.next() % 3];
        let folders = [folder(&mut rng), folder(&mut rng)].join(separator);
        let line = format!("Saved \"D:{separator}{folders}{separator}take 1.mp4\" in 2 s");
        assert_eq!(
            cut_folder_paths(&line),
            "Saved \"take 1.mp4\" in 2 s",
            "{line}"
        );
    }
}

#[test]
fn the_mask_never_panics_and_keeps_the_length() {
    let mut rng = Lcg(1691);
    let identities = identities();
    for _ in 0..5_000 {
        let text = random_text(&mut rng);
        for bytes in dump_forms(&text, &mut rng) {
            for identity in &identities {
                let mut copy = bytes.clone();
                mask_bytes(&mut copy, identity);
                assert_eq!(copy.len(), bytes.len());
            }
        }
    }
}

/// Pieces of a log line that names a setting: secret names, the quotes,
/// escapes, `=` and `:` around a value, and multi-byte characters.
const SETTING_FRAGMENTS: [&str; 22] = [
    "password",
    "rcon_password",
    "_pw",
    "key",
    "pass",
    "secret",
    "\"",
    "\\\"",
    "\\",
    "=",
    ":",
    " ",
    "\t",
    "\n",
    ";",
    "abc",
    "username=",
    "@",
    "user ",
    "é",
    "日",
    "😀",
];

#[test]
fn the_password_blanking_and_the_text_mask_never_panic() {
    // A panic while saving a report aborts Studio in a release build
    // (#2156 review).
    let mut rng = Lcg(2156);
    let identities = identities();
    for _ in 0..20_000 {
        let pieces = 1 + rng.next() % 12;
        let text: String = (0..pieces)
            .map(|_| {
                if rng.next().is_multiple_of(2) {
                    SETTING_FRAGMENTS[rng.next() % SETTING_FRAGMENTS.len()]
                } else {
                    FRAGMENTS[rng.next() % FRAGMENTS.len()]
                }
            })
            .collect();
        let blanked = mask_contacts(hide_secret_values(&text));
        for identity in &identities {
            mask_text(blanked.clone(), identity);
        }
    }
}

/// The same for a path without quotes, whose end is a guess: numbers at
/// either end of a name, but no file's extension.
#[test]
fn no_folder_of_a_path_without_quotes_is_left() {
    const PIECES: [&str; 12] = [
        "Jane", "'s", "(x)", "[2026]", "{a}", ", ", ".", "é", "3", " MB", "-", " 8",
    ];
    let mut rng = Lcg(2025);
    for _ in 0..50_000 {
        let folder = |rng: &mut Lcg| -> String {
            let pieces = rng.next() % 5;
            let name: String = (0..pieces)
                .map(|_| PIECES[rng.next() % PIECES.len()])
                .collect();
            let end = ["F", "2025", "8"];
            format!("{}{name}{}", end[rng.next() % 3], end[rng.next() % 3])
        };
        let folders = [folder(&mut rng), folder(&mut rng)].join("\\");
        let line = format!("Saved D:\\{folders}\\take 1.mp4 in 2 s");
        assert_eq!(cut_folder_paths(&line), "Saved take 1.mp4 in 2 s", "{line}");
    }
}
