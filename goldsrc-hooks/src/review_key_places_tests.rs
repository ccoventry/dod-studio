use super::*;
use crate::review_keys::{FORM_KEY, KEYS_LIST, XRAY_KEY};

/// A keyboard written out as its rows: what each key types, and the letter
/// Windows' virtual-key code names, which is the same but on a keyboard with
/// other letters.
struct Keyboard {
    typed: [&'static str; 4],
    named: [&'static str; 4],
}

impl Keyboard {
    fn latin(rows: [&'static str; 4]) -> Self {
        Keyboard {
            typed: rows,
            named: rows,
        }
    }

    /// The character `rows` have at a scan code, as [`ROWS`] numbers them.
    fn at(rows: &[&'static str; 4], scan: u32) -> Option<char> {
        ROWS.iter().zip(rows).find_map(|((first, _), row)| {
            row.chars()
                .nth(usize::try_from(scan.checked_sub(*first)?).ok()?)
        })
    }
}

impl Layout for Keyboard {
    fn virtual_key(&self, scan: u32) -> u32 {
        match Self::at(&self.named, scan) {
            Some(c) if c.is_ascii_alphanumeric() => u32::from(c.to_ascii_uppercase()),
            // A sign or an accented letter has one of the OEM codes.
            Some(_) => 0xba,
            None => 0,
        }
    }

    fn typed(&self, scan: u32, _virtual_key: u32) -> Option<char> {
        Self::at(&self.typed, scan)
    }
}

const ENGLISH: [&str; 4] = [
    "1234567890-=",
    "qwertyuiop[]",
    "asdfghjkl;'`",
    "\\zxcvbnm,./",
];

fn german() -> Keyboard {
    Keyboard::latin([
        "1234567890ß\u{b4}",
        "qwertzuiopü+",
        "asdfghjklöä^",
        "#yxcvbnm,.-",
    ])
}

fn french() -> Keyboard {
    Keyboard::latin([
        "&é\"'(-è_çà)=",
        "azertyuiop^$",
        "qsdfghjklmù²",
        "*wxcvbn,;:!",
    ])
}

fn dvorak() -> Keyboard {
    Keyboard::latin([
        "1234567890[]",
        "',.pyfgcrl/=",
        "aoeuidhtns-`",
        "\\;qjkxbmwvz",
    ])
}

fn russian() -> Keyboard {
    Keyboard {
        typed: [
            "1234567890-=",
            "йцукенгшщзхъ",
            "фывапролджэё",
            "\\ячсмитьбю.",
        ],
        named: ENGLISH,
    }
}

/// While it lives, the review keys are where the test put them; then they
/// are looked up afresh. Only for a test that holds `review_keys_tests`'
/// lock on the statics. The other tests read the labels and virtual keys
/// meanwhile, which are the same on an English and a German keyboard.
pub(crate) struct InUse;

impl InUse {
    fn new(keyboard: &Keyboard) -> Self {
        // The PC's own layout counts as taken in, so nothing looks it up.
        LAYOUT.store(unsafe { GetKeyboardLayout(0) }, Ordering::Relaxed);
        *write_or_recover(&PLACES) = places_on(keyboard);
        InUse
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        LAYOUT.store(0, Ordering::Relaxed);
        write_or_recover(&PLACES).clear();
    }
}

pub(crate) fn german_in_use() -> InUse {
    InUse::new(&german())
}

pub(crate) fn english_in_use() -> InUse {
    InUse::new(&Keyboard::latin(ENGLISH))
}

/// Makes the PC's layout one the review hasn't seen.
pub(crate) fn switch_layout() {
    LAYOUT.store(0, Ordering::Relaxed);
}

/// Whether the PC's layout has been looked up since [`switch_layout`].
pub(crate) fn layout_taken_in() -> bool {
    LAYOUT.load(Ordering::Relaxed) != 0
}

/// The engine's number of the key that is review key `letter`.
fn number_of(places: &[Place], letter: u8) -> char {
    let place = places.iter().find(|p| p.code == i32::from(letter));
    char::from(u8::try_from(place.expect("a review key").number).expect("a typing key"))
}

fn label_of(places: &[Place], letter: u8) -> &str {
    let place = places.iter().find(|p| p.code == i32::from(letter));
    &place.expect("a review key").label
}

fn letters() -> impl Iterator<Item = &'static Key> {
    all_keys().filter(|k| fixed_virtual_key(k.code).is_none())
}

#[test]
fn an_english_keyboard_has_every_key_where_the_engine_says() {
    let places = places_on(&Keyboard::latin(ENGLISH));
    for (key, place) in all_keys().zip(&places) {
        assert_eq!((place.code, place.number), (key.code, key.code));
        assert_eq!(place.label, key.label);
        assert_eq!(review_key_in(&places, key.code), Some(key.code));
    }
    // Every other number is the game's.
    for number in -1..=255 {
        let ours = all_keys().any(|k| k.code == number);
        assert_eq!(review_key_in(&places, number).is_some(), ours, "{number}");
    }
}

#[test]
fn before_the_first_look_at_the_layout_the_keys_are_the_english_ones() {
    for number in -1..=255 {
        let ours = all_keys().any(|k| k.code == number);
        assert_eq!(review_key_in(&[], number), ours.then_some(number));
    }
}

#[test]
fn on_a_german_keyboard_yes_is_the_key_that_says_y() {
    let places = places_on(&german());
    // It sits where an English keyboard has Z.
    assert_eq!(
        review_key_in(&places, i32::from(b'z')),
        Some(i32::from(b'y'))
    );
    assert_eq!(label_of(&places, b'y'), "Y");
    // The key that says Z sits at the English Y, and is the game's.
    assert_eq!(review_key_in(&places, i32::from(b'y')), None);
    // Nothing else moves.
    for key in letters().filter(|k| k.label != "Y") {
        assert_eq!(review_key_in(&places, key.code), Some(key.code));
    }
}

#[test]
fn on_a_french_keyboard_maybe_is_the_key_that_says_m() {
    let places = places_on(&french());
    // It sits at the English semicolon; the English M types a comma.
    assert_eq!(number_of(&places, b'm'), ';');
    assert_eq!(review_key_in(&places, i32::from(b'm')), None);
    // A, Q, W and Z change places in French, and none is a review key.
    for key in letters().filter(|k| k.label != "M") {
        assert_eq!(review_key_in(&places, key.code), Some(key.code));
    }
}

#[test]
fn every_latin_keyboard_has_each_letter_on_the_key_that_says_it() {
    for keyboard in [german(), french(), dvorak()] {
        let places = places_on(&keyboard);
        for key in letters() {
            let number = number_of(&places, u8::try_from(key.code).expect("a letter"));
            let scan = typing_places()
                .find(|&(n, _)| n == number as i32)
                .expect("a typing key")
                .1;
            let says = Keyboard::at(&keyboard.typed, scan).expect("a letter");
            assert_eq!(says.to_ascii_uppercase().to_string(), key.label);
        }
    }
}

#[test]
fn no_two_review_keys_share_a_key() {
    for keyboard in [german(), french(), dvorak(), russian()] {
        let places = places_on(&keyboard);
        for (i, a) in places.iter().enumerate() {
            assert!(places[i + 1..].iter().all(|b| b.number != a.number));
        }
    }
}

#[test]
fn a_russian_keyboard_keeps_the_english_places_and_shows_its_own_letters() {
    let places = places_on(&russian());
    for key in letters() {
        assert_eq!(review_key_in(&places, key.code), Some(key.code));
    }
    let shown: Vec<&str> = KEYS_LIST
        .iter()
        .chain([&FORM_KEY, &XRAY_KEY])
        .zip(&places)
        .map(|(_, p)| p.label.as_str())
        .collect();
    assert_eq!(shown, ["Н", "Ь", "Т", "К", "И", "Space", "Ы", "У", "Ч"]);
}

#[test]
fn a_layout_that_answers_nothing_leaves_the_english_keys() {
    let places = places_on(&Keyboard::latin(["", "", "", ""]));
    for (key, place) in all_keys().zip(&places) {
        assert_eq!(place.number, key.code);
        assert_eq!(place.label, key.label);
    }
}

#[test]
fn a_letter_no_key_has_stays_at_its_english_place_as_the_key_there() {
    // No N anywhere, and Y where an English keyboard has N.
    let odd = Keyboard::latin([
        "1234567890-=",
        "qwert.uiop[]",
        "asdfghjkl;'`",
        "\\zxcvbym,./",
    ]);
    let places = places_on(&odd);
    assert_eq!(number_of(&places, b'n'), 'n');
    assert_eq!(label_of(&places, b'n'), "Y");
    let no = places.iter().find(|p| p.code == i32::from(b'n'));
    assert_eq!(no.map(|p| p.virtual_key), Some(i32::from(b'Y')));
    // One key, one answer: the first in the box's order.
    assert_eq!(
        review_key_in(&places, i32::from(b'n')),
        Some(i32::from(b'y'))
    );
}

#[test]
fn the_keyboard_is_asked_about_the_key_with_the_letter() {
    // Windows names a letter by its upper-case ASCII code, wherever it sits.
    for keyboard in [Keyboard::latin(ENGLISH), german(), french(), russian()] {
        for (key, place) in all_keys().zip(places_on(&keyboard)) {
            let english = fixed_virtual_key(key.code).unwrap_or(i32::from(key.label.as_bytes()[0]));
            assert_eq!(place.virtual_key, english, "{}", key.label);
        }
    }
}

#[test]
fn the_keys_that_type_nothing_have_their_own_codes() {
    assert_eq!(virtual_key(i32::from(b' ')), Some(0x20));
    assert_eq!(virtual_key(KEY_UP_ARROW), Some(0x26));
    assert_eq!(virtual_key(KEY_DOWN_ARROW), Some(0x28));
    assert_eq!(virtual_key(KEY_PAGE_UP), Some(0x21));
    assert_eq!(virtual_key(KEY_PAGE_DOWN), Some(0x22));
    assert_eq!(virtual_key(i32::from(b'y')), Some(i32::from(b'Y')));
    assert_eq!(virtual_key(27), None);
    assert_eq!(virtual_key(-1), None);
}

#[test]
fn a_key_that_is_no_review_key_counts_as_down() {
    assert!(is_down(27));
}

#[test]
fn only_a_letter_the_font_has_is_shown_as_typed() {
    assert_eq!(shown_letter('y').as_deref(), Some("Y"));
    assert_eq!(shown_letter('н').as_deref(), Some("Н"));
    assert_eq!(shown_letter('υ').as_deref(), Some("Υ"));
    // A sign, Hebrew and Georgian fall back to the English letter.
    for other in [';', 'ט', 'ყ'] {
        assert_eq!(shown_letter(other), None, "{other}");
    }
}

#[test]
fn the_log_names_only_the_keys_that_moved_or_read_otherwise() {
    let line = |keyboard: Keyboard| layout_line(0x0407_0407, &places_on(&keyboard));
    assert_eq!(
        line(german()),
        "review_keys: keyboard layout 04070407: Y is the English Z, shown as Y (#1799)"
    );
    assert_eq!(
        line(Keyboard::latin(ENGLISH)),
        "review_keys: keyboard layout 04070407: every key is where an English keyboard has it (#1799)"
    );
    assert!(line(russian()).contains("M is the English M, shown as Ь; "));
}

/// Whether this is CI's own Windows, whose list of layouts a test may add
/// to; a player's PC keeps its own.
fn on_ci() -> bool {
    std::env::var_os("GITHUB_ACTIONS").is_some()
}

/// Pins [`ROWS`]' scan codes to Windows' own table, where the PC's keyboard
/// is an English (US) one, whatever its input language; CI must have one.
#[test]
fn windows_agrees_on_where_an_english_keyboard_has_the_keys() {
    let layout = unsafe { GetKeyboardLayout(0) };
    // The high word is the keyboard, the low one the language.
    if (layout >> 16) & 0xffff != 0x0409 {
        assert!(!on_ci(), "CI's layout is {layout:08x}");
        return;
    }
    let windows = WindowsLayout(layout);
    for (number, scan) in typing_places() {
        let typed = windows.typed(scan, windows.virtual_key(scan));
        assert_eq!(typed.map(|c| c as i32), Some(number), "scan code {scan:#x}");
    }
    assert_eq!(places_on(&windows), places_on(&Keyboard::latin(ENGLISH)));
}

/// Windows' own German, French and Russian against the keyboards written out
/// above. Loading a layout adds it to the session's list, so only on CI.
#[test]
fn windows_own_layouts_give_the_places_these_tests_assume() {
    if !on_ci() {
        return;
    }
    /// `KLF_NOTELLSHELL`: no layout is made the one in use.
    const DO_NOT_TELL_THE_SHELL: u32 = 0x80;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn LoadKeyboardLayoutW(name: *const u16, flags: u32) -> usize;
        fn UnloadKeyboardLayout(layout: usize) -> i32;
    }
    for (name, keyboard) in [
        ("00000407", german()),
        ("0000040c", french()),
        ("00000419", russian()),
    ] {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // Safety: a zero-ended string; the handle goes back below.
        let layout = unsafe { LoadKeyboardLayoutW(wide.as_ptr(), DO_NOT_TELL_THE_SHELL) };
        assert_ne!(layout, 0, "{name}");
        let places = places_on(&WindowsLayout(layout));
        unsafe { UnloadKeyboardLayout(layout) };
        assert_eq!(places, places_on(&keyboard), "{name}");
    }
}
