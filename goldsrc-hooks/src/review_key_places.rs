//! Where each review key (`review_keys`) sits on the player's own keyboard,
//! what that key says, and whether it is down (#1799).
//!
//! ## What the engine does
//!
//! The engine numbers a key by where it sits, and names the place after the
//! letter an English (US) keyboard has there: 121 is the key right of T,
//! whatever it says. Measured on both builds with a German layout in, where Y
//! and Z have swapped places: the key that says Z came in as `y`, so it
//! answered Yes while the box said "Y Yes", and the key that says Y did
//! nothing. Windows' virtual-key codes go the other way, by what the key
//! says, so `GetAsyncKeyState` was asked about the other key and a real press
//! was logged as one a tool had posted.
//!
//! The keys that type a sign have their sign's number, as binds name them;
//! that it too goes by the English place is not measured.
//!
//! ## What this does
//!
//! It asks Windows what the keyboard layout has at each place
//! (`MapVirtualKeyExW`) and gives each review key the place that says its
//! letter. That works for any layout with no list of them here. A layout
//! with other letters (Russian, Greek) still has a virtual key for each
//! English one, at the place an English keyboard has it; the key then keeps
//! that place, and the box shows the letter that is typed there
//! ([`shown_letter`]).
//!
//! Everything past [`review_key`] knows a review key by its number on an
//! English keyboard ([`Key::code`]), so on one nothing changes.
//!
//! The layout belongs to a thread, and Windows switches it for the game's
//! window on the engine's thread. So [`follow_layout`] runs there, before a
//! key event is read and before the box is drawn, and rebuilds [`PLACES`]
//! only when the layout has changed. No other thread writes it, so the
//! engine's thread never waits to read it.

use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use lock_recover::{read_or_recover, write_or_recover};

use crate::review_keys::{KEY_DOWN_ARROW, KEY_PAGE_DOWN, KEY_PAGE_UP, KEY_UP_ARROW, Key, all_keys};

/// The engine's numbers of the keys that type a letter or a sign, row by
/// row, each with its first key's scan code; the rest of the row follows
/// it. A layout can put a letter on any of them: French has M where an
/// English keyboard has the semicolon. The extra key left of Z on European
/// keyboards (scan code 0x56) is left out: no English (US) keyboard has it,
/// and no layout is known to have one of the review's letters there.
const ROWS: [(u32, &[u8]); 4] = [
    (0x02, b"1234567890-="),
    (0x10, b"qwertyuiop[]"),
    (0x1e, b"asdfghjkl;'`"),
    (0x2b, b"\\zxcvbnm,./"),
];

/// Every place in [`ROWS`]: the engine's number and the scan code.
fn typing_places() -> impl Iterator<Item = (i32, u32)> {
    ROWS.iter().flat_map(|(first, keys)| {
        keys.iter()
            .zip(*first..)
            .map(|(&number, scan)| (i32::from(number), scan))
    })
}

/// What the keyboard layout says about a key: Windows' own answer
/// ([`WindowsLayout`]), or a made-up keyboard in the tests.
trait Layout {
    /// The virtual-key code at a scan code, 0 for none.
    fn virtual_key(&self, scan: u32) -> u32;
    /// What the key types with no Shift, Ctrl, Alt or Caps Lock.
    fn typed(&self, scan: u32, virtual_key: u32) -> Option<char>;
}

/// One review key on this keyboard.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    /// The review key: its number on an English keyboard ([`Key::code`]).
    code: i32,
    /// The engine's number for the key that is it here.
    number: i32,
    /// That key's virtual-key code.
    virtual_key: i32,
    /// What it says.
    label: String,
}

/// The virtual-key code of a review key that types nothing, or a space, and
/// so sits and reads the same on every layout: `VK_SPACE`, `VK_UP`,
/// `VK_DOWN`, `VK_PRIOR` and `VK_NEXT`.
fn fixed_virtual_key(code: i32) -> Option<i32> {
    match code {
        32 => Some(0x20),
        KEY_UP_ARROW => Some(0x26),
        KEY_DOWN_ARROW => Some(0x28),
        KEY_PAGE_UP => Some(0x21),
        KEY_PAGE_DOWN => Some(0x22),
        _ => None,
    }
}

/// The place of `key` on `layout`.
fn place_of(key: &Key, layout: &impl Layout) -> Place {
    let english = |virtual_key| Place {
        code: key.code,
        number: key.code,
        virtual_key,
        label: key.label.to_string(),
    };
    if let Some(virtual_key) = fixed_virtual_key(key.code) {
        return english(virtual_key);
    }
    // Windows' code for a letter is its upper-case ASCII code.
    let letter = key.label.bytes().next().unwrap_or_default();
    let says_it = |&(_, scan): &(i32, u32)| layout.virtual_key(scan) == u32::from(letter);
    let own = typing_places().find(|&(number, _)| number == key.code);
    let Some((number, scan)) = own
        .filter(says_it)
        .or_else(|| typing_places().find(says_it))
        // No key with this letter: the English place it is. With another
        // review key there too, the first of the two in the box's order
        // answers, and the box shows the same key for both.
        .or(own)
    else {
        return english(i32::from(letter));
    };
    let virtual_key = match layout.virtual_key(scan) {
        0 => u32::from(letter),
        found => found,
    };
    Place {
        number,
        label: layout
            .typed(scan, virtual_key)
            .and_then(shown_letter)
            .unwrap_or_else(|| key.label.to_string()),
        ..english(virtual_key as i32)
    }
}

/// The last character the box shows as it is: the end of the Cyrillic
/// letters, after Latin and Greek.
const LAST_SHOWN: char = '\u{52f}';

/// A typed character as the box shows it: a letter in upper case, as it is
/// printed on the key. `None` for one that isn't a letter, or that the
/// engine's font can't be counted on to have (Tahoma past Latin-1,
/// docs/goldsrc_death_notices.md section 6) or draws from right to left; the
/// English letter then stands for it.
fn shown_letter(typed: char) -> Option<String> {
    let upper = typed.to_uppercase().to_string();
    (typed.is_alphabetic() && upper.chars().all(|c| c <= LAST_SHOWN)).then_some(upper)
}

/// Every review key's place on `layout`, in [`all_keys`]' order.
fn places_on(layout: &impl Layout) -> Vec<Place> {
    all_keys().map(|key| place_of(key, layout)).collect()
}

/// The review keys on the keyboard as it is now; empty until the first
/// [`follow_layout`], when every key is where an English keyboard has it.
static PLACES: RwLock<Vec<Place>> = RwLock::new(Vec::new());
/// The keyboard layout [`PLACES`] was built for, 0 before the first.
static LAYOUT: AtomicUsize = AtomicUsize::new(0);

/// The review key ([`Key::code`]) that the engine's key `number` is on this
/// keyboard, or `None` for a key that isn't the review's.
pub(crate) fn review_key(number: i32) -> Option<i32> {
    review_key_in(&read_or_recover(&PLACES), number)
}

fn review_key_in(places: &[Place], number: i32) -> Option<i32> {
    if places.is_empty() {
        return all_keys().map(|k| k.code).find(|&code| code == number);
    }
    places.iter().find(|p| p.number == number).map(|p| p.code)
}

/// What the key that is review key `key` says on this keyboard.
pub(crate) fn label(key: &Key) -> String {
    read_or_recover(&PLACES)
        .iter()
        .find(|p| p.code == key.code)
        .map_or_else(|| key.label.to_string(), |p| p.label.clone())
}

/// The Windows virtual-key code of the key that is review key `code`, or
/// `None` for a number that is no review key's.
fn virtual_key(code: i32) -> Option<i32> {
    let places = read_or_recover(&PLACES);
    if let Some(place) = places.iter().find(|p| p.code == code) {
        return Some(place.virtual_key);
    }
    let key = all_keys().find(|k| k.code == code)?;
    fixed_virtual_key(code).or_else(|| key.label.bytes().next().map(i32::from))
}

/// The hook log's line for a new layout: each letter that isn't where an
/// English keyboard has it, or that the box shows as another.
fn layout_line(layout: usize, places: &[Place]) -> String {
    let moved: Vec<String> = all_keys()
        .zip(places)
        .filter(|(key, place)| place.number != key.code || place.label != key.label)
        .map(|(key, place)| {
            let at = u8::try_from(place.number).map_or('?', char::from);
            format!(
                "{} is the English {}, shown as {}",
                key.label,
                at.to_ascii_uppercase(),
                place.label
            )
        })
        .collect();
    let what = if moved.is_empty() {
        "every key is where an English keyboard has it".to_string()
    } else {
        moved.join("; ")
    };
    format!("review_keys: keyboard layout {layout:08x}: {what} (#1799)")
}

/// Looks up the review keys' places again when the keyboard layout has
/// changed since the last call; otherwise one Windows query and one atomic
/// swap. Only on the engine's thread, whose layout the game's window has, and
/// not while a taken key is held (`review_keys::follow_layout`).
pub(crate) fn follow_layout() {
    // Safety: a plain query, of the calling thread's layout.
    let layout = unsafe { GetKeyboardLayout(0) };
    if layout == 0 || LAYOUT.swap(layout, Ordering::Relaxed) == layout {
        return;
    }
    let places = places_on(&WindowsLayout(layout));
    let line = layout_line(layout, &places);
    *write_or_recover(&PLACES) = places;
    unsafe { crate::debug::report(&line) };
}

/// A keyboard layout Windows has loaded (an `HKL`).
struct WindowsLayout(usize);

/// `MapVirtualKeyExW`'s "scan code to virtual-key code".
const MAPVK_VSC_TO_VK: u32 = 1;
/// `ToUnicodeEx`'s "leave the keyboard's own state alone": without it a dead
/// key looked up here would put its accent on the next letter typed. Windows
/// before 10 version 1607 ignores it; only the review's own letters are looked
/// up, and only when the layout changes.
const LEAVE_STATE_ALONE: u32 = 1 << 2;

impl Layout for WindowsLayout {
    fn virtual_key(&self, scan: u32) -> u32 {
        // Safety: a plain query.
        unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK, self.0) }
    }

    fn typed(&self, scan: u32, virtual_key: u32) -> Option<char> {
        let no_key_down = [0u8; 256];
        let mut typed = [0u16; 8];
        // Safety: the state is the 256 bytes the call reads, and it writes at
        // most the buffer's length, which it is given.
        let count = unsafe {
            ToUnicodeEx(
                virtual_key,
                scan,
                no_key_down.as_ptr(),
                typed.as_mut_ptr(),
                typed.len() as i32,
                LEAVE_STATE_ALONE,
                self.0,
            )
        };
        // Below 0 for a dead key, 0 for nothing; two and more characters are
        // no single letter.
        if count != 1 {
            return None;
        }
        char::from_u32(u32::from(typed[0]))
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetKeyboardLayout(thread: u32) -> usize;
    fn MapVirtualKeyExW(code: u32, map_type: u32, layout: usize) -> u32;
    fn ToUnicodeEx(
        virtual_key: u32,
        scan: u32,
        key_state: *const u8,
        typed: *mut u16,
        typed_len: i32,
        flags: u32,
        layout: usize,
    ) -> i32;
}

/// Whether review key `key` is down on the keyboard now, whichever window has
/// it. A key with no virtual-key code counts as down, so its held bit waits
/// for its release as before. Each query also clears the key's pressed-since
/// bit ([`is_pressed`]); a key enters `review_keys::UNSEEN_UP` only after two
/// of these found it up, so the press that took it no longer reads as a new
/// one there.
pub(crate) fn is_down(key: i32) -> bool {
    // Safety: a plain query; the high bit is set while the key is down.
    virtual_key(key).is_none_or(|vk| unsafe { GetAsyncKeyState(vk) } < 0)
}

/// Whether review key `key` is down on the keyboard now or was pressed since
/// the last query of it: `GetAsyncKeyState`'s low bit, so a real tap let go
/// before the engine handled its down still counts (#1758). A key a tool
/// posts to the window sets neither. Windows documents the low bit as shared:
/// another program's query of the key can take it first, and then a tap that
/// fits between two frames is swallowed once (#1799). A key with no
/// virtual-key code counts as pressed, so it never enters a posted hold.
pub(crate) fn is_pressed(key: i32) -> bool {
    // Safety: a plain query.
    virtual_key(key).is_none_or(|vk| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8001 != 0)
}

#[cfg(test)]
#[path = "review_key_places_tests.rs"]
pub(crate) mod tests;
