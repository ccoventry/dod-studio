//! No text a log or a dump can hold makes the scrub or the mask panic: a
//! release build aborts on a panic, which would close Studio during Save
//! (#1621 review: a 3-byte character right before a driveless path did).

use super::identity::Identity;
use super::mask::mask_bytes;
use super::scrub::scrub_text;

/// Pieces a path to a profile is made of, whole driveless paths, and
/// multi-byte characters of 2, 3 and 4 bytes to put around and between
/// them.
const FRAGMENTS: [&str; 36] = [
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
    ]
}

fn random_text(rng: &mut Lcg) -> String {
    let pieces = 1 + rng.next() % 12;
    (0..pieces)
        .map(|_| FRAGMENTS[rng.next() % FRAGMENTS.len()])
        .collect()
}

#[test]
fn the_scrub_never_panics_on_multi_byte_text() {
    let mut rng = Lcg(1621);
    let identities = identities();
    for _ in 0..20_000 {
        let text = random_text(&mut rng);
        for identity in &identities {
            scrub_text(&text, identity);
        }
    }
}

#[test]
fn the_mask_never_panics_and_keeps_the_length() {
    let mut rng = Lcg(1691);
    let identities = identities();
    for _ in 0..5_000 {
        let text = random_text(&mut rng);
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for bytes in [text.into_bytes(), utf16] {
            for identity in &identities {
                let mut copy = bytes.clone();
                mask_bytes(&mut copy, identity);
                assert_eq!(copy.len(), bytes.len());
            }
        }
    }
}
