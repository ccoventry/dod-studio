//! Two settings for GameUI's windows -- the console, the demo player's VCR
//! bar, the events list, the Load Demo window, Options and the rest
//! (issue #408):
//!
//! - `ds_ui_resizable_windows 1`: every one of them can be resized by
//!   its edges and corners, like the console.
//! - `ds_ui_remember_layout 1`: each one comes back where it was
//!   last left, at the size it was left, after the game restarts.
//!
//! ## Why neither is a `.res` setting
//!
//! A vgui2 `Frame` is resizable only if its code says so: GameUI reads no
//! "sizeable" key from a `.res` file, and most dialogs' constructors call
//! `Frame::SetSizeable(false)`. The console is resizable because its own code
//! never does.
//!
//! Positions mostly hold for a session: the VCR bar stays where it was dragged
//! across `viewdemo`s, and the console keeps its place and size when closed
//! and reopened (tested live, pre-Anniversary, 2026-09-26). What is lost is
//! the next session, and the VCR bar's place once it is closed: reopened, by
//! `viewdemo <demo>` or a bare `viewdemo`, it comes back centred. The console
//! loads no `.res` at all, so the build-mode editor's Save writes a file
//! nothing reads, and the demo bar doesn't keep its saved position either.
//!
//! ## How
//!
//! Every few frames this walks the engine surface's popups (every `Frame` is
//! one) through vgui2's own interfaces -- `VGUI_Surface026`'s
//! `GetPopupCount`/`GetPopup` and `VGUI_Panel007`'s position, size, name and
//! `GetPanel` -- and keeps only GameUI `Frame`s: the panel's vftable lies in
//! `GameUI.dll` and its `IsSizeable` slot is `Frame`'s own.
//!
//! - **Resizable:** `Frame::SetSizeable(true)` on each one that isn't already,
//!   remembering which it changed, so turning the setting off puts them back.
//!   The controls inside a window made resizable this way follow its size
//!   (see [`fit`]): one that spans most of the window grows with it, as the
//!   Load Demo list does, and one within [`NEAR_EDGE`] of the right or bottom
//!   edge keeps its distance from that edge, as the buttons under the list
//!   and the VCR bar's time and stop button do. Their `.res`
//!   positions are the starting point, read when the window first appears.
//!   The frame's own title bar, close button and grips (unnamed) are left
//!   to `Frame`, and a window that was resizable already, like the console,
//!   lays itself out.
//! - **Remembered:** each time a window becomes visible, it is moved to where
//!   it was saved under its module and panel name (and resized, when it is
//!   resizable, by as much as it had been resized from its `.res` size, so
//!   another install's layout of the same window keeps its own rows, #1020)
//!   -- every time, not just the first, because the VCR bar comes
//!   back centred whenever it is closed and reopened, by `viewdemo <demo>` or
//!   a bare `viewdemo` (tested live). While it stays open its place is
//!   recorded, and written to `goldsrc_hooks_windows.txt` in the data folder (`data_folder`)
//!   a few seconds after it stops changing. A saved spot partly off screen after a resolution change
//!   is pulled back on.
//!
//! Only `Frame::SetSizeable` and `Frame::IsSizeable` are per-build addresses;
//! everything else goes through the vgui2 interfaces. Each DLL is named by PE
//! timestamp and image size, and anything else is refused.
//! `tools/verify_window_layout.py` checks every slot and address against both
//! movie installs. Both settings default to 1: they change only DoD Studio's
//! own window, nothing about what a demo looks or sounds like (#1740).

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only 32-bit code uses the addresses")
)]

use std::collections::BTreeMap;

use crate::names::console_name;
use crate::setting::Setting;

pub const RESIZABLE_NAME: &str = console_name!("ui_resizable_windows");
pub const REMEMBER_NAME: &str = console_name!("ui_remember_layout");

/// The two cvars, or their defaults (on) when they could not be
/// registered.
pub static RESIZABLE: Setting = Setting::new(RESIZABLE_NAME, true);
pub static REMEMBER: Setting = Setting::new(REMEMBER_NAME, true);

fn resizable() -> bool {
    RESIZABLE.on()
}

fn remember() -> bool {
    REMEMBER.on()
}

/// One DLL build: its identity.
pub struct DllBuild {
    pub name: &'static str,
    pub time_date_stamp: u32,
    pub size_of_image: u32,
}

/// One `GameUI.dll` build: its identity and `Frame`'s two sizeable methods.
pub struct GameUiBuild {
    pub name: &'static str,
    pub time_date_stamp: u32,
    pub size_of_image: u32,
    /// `Frame::SetSizeable(bool)`, `thiscall`.
    pub set_sizeable: usize,
    /// `Frame::IsSizeable()`, the function `Frame`'s vftable holds at
    /// [`FRAME_SLOT_IS_SIZEABLE`].
    pub is_sizeable: usize,
}

pub const GAMEUI_BUILDS: [GameUiBuild; 3] = [
    GameUiBuild {
        name: "pre-Anniversary",
        time_date_stamp: 0x5f28_cefc,
        size_of_image: 0xe_3000,
        set_sizeable: 0x4_c830,
        is_sizeable: 0x4_c860,
    },
    GameUiBuild {
        name: "25th Anniversary",
        time_date_stamp: 0x6704_99b2,
        size_of_image: 0xd_f000,
        set_sizeable: 0x5_5970,
        is_sizeable: 0x5_4520,
    },
    GameUiBuild {
        name: "pre-Anniversary 2017 (7561)",
        time_date_stamp: 0x595f_b3ff,
        size_of_image: 0xe_2000,
        set_sizeable: 0x4_c6c0,
        is_sizeable: 0x4_c6f0,
    },
];

pub const VGUI2_BUILDS: [DllBuild; 3] = [
    DllBuild {
        name: "pre-Anniversary",
        time_date_stamp: 0x5f28_cd68,
        size_of_image: 0x3_d000,
    },
    DllBuild {
        name: "25th Anniversary",
        time_date_stamp: 0x6704_91ca,
        size_of_image: 0x2_e000,
    },
    DllBuild {
        name: "pre-Anniversary 2017 (7561)",
        time_date_stamp: 0x595f_b20d,
        size_of_image: 0x3_d000,
    },
];

pub const HW_BUILDS: [DllBuild; 3] = [
    DllBuild {
        name: "pre-Anniversary",
        time_date_stamp: 0x5f3d_8dcc,
        size_of_image: 0x125_9000,
    },
    DllBuild {
        name: "25th Anniversary",
        time_date_stamp: 0x6704_93da,
        size_of_image: 0x14a_a000,
    },
    DllBuild {
        name: "pre-Anniversary 2017 (7561)",
        time_date_stamp: 0x595f_b268,
        size_of_image: 0x125_8000,
    },
];

/// `Frame`'s `IsSizeable` slot (`+0x2a0`).
const FRAME_SLOT_IS_SIZEABLE: usize = 168;
/// `IPanel` (`VGUI_Panel007`) slots.
const PANEL_SLOT_SET_POS: usize = 2;
const PANEL_SLOT_GET_POS: usize = 3;
const PANEL_SLOT_SET_SIZE: usize = 4;
const PANEL_SLOT_GET_SIZE: usize = 5;
const PANEL_SLOT_IS_VISIBLE: usize = 15;
const PANEL_SLOT_GET_CHILD_COUNT: usize = 17;
const PANEL_SLOT_GET_CHILD: usize = 18;
const PANEL_SLOT_GET_NAME: usize = 36;
const PANEL_SLOT_GET_PANEL: usize = 55;
const PANEL_SLOT_GET_MODULE_NAME: usize = 59;
/// `ISurface` (`VGUI_Surface026`) slots.
const SURFACE_SLOT_GET_SCREEN_SIZE: usize = 32;
const SURFACE_SLOT_GET_POPUP_COUNT: usize = 69;
const SURFACE_SLOT_GET_POPUP: usize = 70;

/// Walk the popups every this many frames.
const POLL_EVERY: u64 = 4;
/// Write the file once nothing has moved for this many walks (~2 s at 120 fps).
const SAVE_AFTER_STILL_POLLS: u64 = 60;
/// How much of a window must stay on screen after a restore.
const KEEP_ON_SCREEN: i32 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// How close to the far edge a control has to sit to stay with that edge.
/// Not "past the middle": that split the VCR bar's row of buttons in two,
/// sending the last two to the right on their own (tested live, 2026-10-01).
const NEAR_EDGE: i32 = 48;

/// Where a control goes along one axis when its window is `now` long instead
/// of the `design` length its `.res` laid it out for. One that spans at least
/// half the window stretches, keeping both margins; one within [`NEAR_EDGE`]
/// of the far edge, and nearer it than the near one, keeps its distance from
/// it; the rest stay put. Never shorter than one pixel.
fn fit_axis(start: i32, len: i32, design: i32, now: i32) -> (i32, i32) {
    let grow = now - design;
    let far = design - (start + len);
    if len * 2 >= design {
        (start, (len + grow).max(1))
    } else if far <= NEAR_EDGE && far < start {
        (start + grow, len)
    } else {
        (start, len)
    }
}

/// [`fit_axis`] on both axes: `child`, laid out for a `design` window, in a
/// window now `now` in size. Positions are relative to the window.
fn fit(child: Rect, design: (i32, i32), now: (i32, i32)) -> Rect {
    let (x, w) = fit_axis(child.x, child.w, design.0, now.0);
    let (y, h) = fit_axis(child.y, child.h, design.1, now.1);
    Rect { x, y, w, h }
}

/// `Frame`'s own pieces -- title bar, caption buttons, resize grips -- which
/// `Frame::PerformLayout` places itself. In GameUI they have no name at all
/// (listed live on both builds, 2026-10-01), while every control a `.res`
/// creates is named; `frame_*` is what newer vgui2 calls them.
fn frame_part(name: &str) -> bool {
    name.is_empty() || name.starts_with("frame_")
}

/// One window's saved place, and the size its `.res` laid it out for when it
/// was saved.
///
/// The file is shared by every install, and the same window can have a
/// different layout in each: PRE's demo bar is 128 tall (the user's own
/// `DemoPlayerDialog.res`), POST's is 96. Its size alone, saved on one and
/// put back on the other, squashed PRE's bar by 32 px, and the fit then moved
/// the button row onto the time slider's and hid the time under it (#1020).
/// So the size is put back as a change from the design, not as it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Saved {
    at: Rect,
    /// `None` on lines written before #1020, and for windows that lay
    /// themselves out (the console), whose design isn't recorded. DoD
    /// Studio's window says its own (`studio_panel::designed_size`).
    design: Option<(i32, i32)>,
}

/// The default size of DoD Studio's window until #899, and
/// since.
const STUDIO_SIZES: [(i32, i32); 2] = [(560, 320), (560, 560)];

/// `saved` for DoD Studio's window, which had no design in its line before
/// #899: it was saved from the default size of then, or from the player's own
/// layout, which `design` still is.
fn studio_saved(saved: Saved, design: Option<(i32, i32)>) -> Saved {
    let [before, now] = STUDIO_SIZES;
    let from = if design == Some(now) {
        Some(before)
    } else {
        design
    };
    Saved {
        design: saved.design.or(from),
        ..saved
    }
}

/// The size to give a window being put back at `saved`, whose `.res` laid it
/// out for `design` this time (`None` when its design isn't recorded):
/// the design plus however much it had been resized from the design it was
/// saved with. A line that doesn't say what that design was gives no size
/// when this window's design is known, since it may come from another layout;
/// the window keeps its own, and the next save records it properly.
fn restored_size(saved: Saved, design: Option<(i32, i32)>) -> Option<(i32, i32)> {
    match (saved.design, design) {
        (Some((dw, dh)), Some((w, h))) => {
            Some(((w + saved.at.w - dw).max(1), (h + saved.at.h - dh).max(1)))
        }
        (None, Some(_)) => None,
        (_, None) => Some((saved.at.w, saved.at.h)),
    }
}

/// The top and the height of a window put back `tall` pixels tall at `saved`,
/// on a screen `screen_tall` tall: one that would pass the bottom moves up,
/// and is no taller than the screen. One that already passed it when it was
/// saved keeps passing it by as much, so only what it grew by moves it.
fn above_the_bottom(tall: i32, saved: Rect, screen_tall: i32) -> (i32, i32) {
    let past = (saved.y + saved.h - screen_tall).max(0);
    if saved.y + tall <= screen_tall + past {
        return (saved.y, tall);
    }
    let tall = tall.min(screen_tall);
    ((screen_tall + past - tall).min(saved.y), tall)
}

/// `module/name<TAB>x y w h [design_w design_h]`, one window per line.
fn parse(text: &str) -> BTreeMap<String, Saved> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let Some((key, numbers)) = line.split_once('\t') else {
            continue;
        };
        let n: Vec<i32> = numbers
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        let (at, design) = match n[..] {
            [x, y, w, h] => (Rect { x, y, w, h }, None),
            [x, y, w, h, dw, dh] if dw > 0 && dh > 0 => (Rect { x, y, w, h }, Some((dw, dh))),
            _ => continue,
        };
        if at.w > 0 && at.h > 0 {
            out.insert(key.to_string(), Saved { at, design });
        }
    }
    out
}

fn render(saved: &BTreeMap<String, Saved>) -> String {
    saved
        .iter()
        .map(|(key, s)| {
            let r = s.at;
            match s.design {
                Some((dw, dh)) => format!("{key}\t{} {} {} {} {dw} {dh}\n", r.x, r.y, r.w, r.h),
                None => format!("{key}\t{} {} {} {}\n", r.x, r.y, r.w, r.h),
            }
        })
        .collect()
}

/// `saved`, moved (never resized) so at least [`KEEP_ON_SCREEN`] pixels of it
/// are on a `screen_w` x `screen_h` screen, title bar included.
fn on_screen(saved: Rect, screen_w: i32, screen_h: i32) -> Rect {
    let keep_w = KEEP_ON_SCREEN.min(saved.w);
    Rect {
        x: saved.x.clamp(keep_w - saved.w, (screen_w - keep_w).max(0)),
        y: saved.y.clamp(0, (screen_h - KEEP_ON_SCREEN).max(0)),
        ..saved
    }
}

fn layout_path() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    let dir = crate::data_folder::data_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("goldsrc_hooks_windows.txt"))
}

#[cfg(target_arch = "x86")]
mod hook {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, HashSet};
    use std::ffi::{CStr, c_char, c_void};

    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    use super::*;

    type Vpanel = u32;
    type CreateInterfaceFn = unsafe extern "C" fn(*const c_char, *mut i32) -> *mut c_void;
    // A `bool` comes back in `al`; read all of `eax` and keep the low byte.
    type BoolOfPanelFn = unsafe extern "thiscall" fn(*mut c_void, Vpanel) -> u32;
    type XyFn = unsafe extern "thiscall" fn(*mut c_void, Vpanel, i32, i32);
    type GetXyFn = unsafe extern "thiscall" fn(*mut c_void, Vpanel, *mut i32, *mut i32);
    type StrOfPanelFn = unsafe extern "thiscall" fn(*mut c_void, Vpanel) -> *const c_char;
    type GetPanelFn =
        unsafe extern "thiscall" fn(*mut c_void, Vpanel, *const c_char) -> *mut c_void;
    type CountFn = unsafe extern "thiscall" fn(*mut c_void) -> i32;
    type CountOfPanelFn = unsafe extern "thiscall" fn(*mut c_void, Vpanel) -> i32;
    type ChildFn = unsafe extern "thiscall" fn(*mut c_void, Vpanel, i32) -> Vpanel;
    type PopupFn = unsafe extern "thiscall" fn(*mut c_void, i32) -> Vpanel;
    type ScreenFn = unsafe extern "thiscall" fn(*mut c_void, *mut i32, *mut i32);
    type SetSizeableFn = unsafe extern "thiscall" fn(*mut c_void, u32);
    type IsSizeableFn = unsafe extern "thiscall" fn(*mut c_void) -> u32;

    struct Api {
        panel: *mut c_void,
        surface: *mut c_void,
        gameui: (usize, usize),
        set_sizeable: usize,
        is_sizeable: usize,
        /// Which builds were recognised, for the log.
        builds: String,
    }

    struct Window {
        key: String,
        /// Put back since it last became visible. Cleared while it is hidden:
        /// the VCR bar comes back centred every time it is reopened (tested
        /// live), so each showing needs restoring, not just the first.
        restored: bool,
        /// Set when this module made it resizable, so turning the setting off
        /// can put it back.
        made_sizeable: bool,
        /// The window's size and its controls' places as its `.res` laid them
        /// out, read the first time it is seen open after being made
        /// resizable, before anything resizes it.
        design: Option<Design>,
    }

    struct Design {
        size: (i32, i32),
        children: Vec<(Vpanel, Rect)>,
    }

    enum Install {
        Waiting,
        Ready(Api),
        Refused,
    }

    struct State {
        install: Install,
        frame: u64,
        saved: Option<BTreeMap<String, Saved>>,
        windows: BTreeMap<Vpanel, Window>,
        changed_at: Option<u64>,
    }

    thread_local! {
        // Only the engine's main thread polls, so no lock is needed.
        static STATE: RefCell<State> = const {
            RefCell::new(State {
                install: Install::Waiting,
                frame: 0,
                saved: None,
                windows: BTreeMap::new(),
                changed_at: None,
            })
        };
    }

    unsafe fn slot<F: Copy>(object: *mut c_void, index: usize) -> F {
        unsafe {
            let vftable = *(object as *const *const usize);
            std::mem::transmute_copy(&*vftable.add(index))
        }
    }

    fn module(name: &CStr) -> Option<usize> {
        let handle = unsafe { GetModuleHandleA(name.as_ptr() as *const u8) };
        (!handle.is_null()).then_some(handle as usize)
    }

    /// The build name of the loaded module, from `table` by its identity.
    fn identified(
        base: usize,
        table: &[(&'static str, u32, u32)],
        dll: &str,
    ) -> Result<&'static str, String> {
        // Safety: a module handle the loader gave us.
        let identity = unsafe { crate::pe::image_identity(base as *mut u8) };
        table
            .iter()
            .find(|(_, stamp, size)| identity == Some((*stamp, *size)))
            .map(|(name, _, _)| *name)
            .ok_or_else(|| crate::pe::unknown_build(dll, identity))
    }

    fn interface(module: usize, name: &CStr) -> Option<*mut c_void> {
        let create =
            unsafe { GetProcAddress(module as _, c"CreateInterface".as_ptr() as *const u8) }?;
        // Safety: the interface factory's signature, on a checked build.
        let create: CreateInterfaceFn = unsafe { std::mem::transmute(create) };
        let object = unsafe { create(name.as_ptr(), std::ptr::null_mut()) };
        (!object.is_null()).then_some(object)
    }

    fn install() -> Option<Result<Api, String>> {
        let (gameui, vgui2, hw) = (
            module(c"GameUI.dll")?,
            module(c"vgui2.dll")?,
            module(c"hw.dll")?,
        );
        Some((|| {
            let ids = |table: &[DllBuild]| -> Vec<(&'static str, u32, u32)> {
                table
                    .iter()
                    .map(|b| (b.name, b.time_date_stamp, b.size_of_image))
                    .collect()
            };
            let ui_name = identified(
                gameui,
                &GAMEUI_BUILDS
                    .iter()
                    .map(|b| (b.name, b.time_date_stamp, b.size_of_image))
                    .collect::<Vec<_>>(),
                "GameUI.dll",
            )?;
            let ui = GAMEUI_BUILDS
                .iter()
                .find(|b| b.name == ui_name)
                .ok_or("GameUI.dll's build is missing from the table")?;
            let vgui2_name = identified(vgui2, &ids(&VGUI2_BUILDS), "vgui2.dll")?;
            let hw_name = identified(hw, &ids(&HW_BUILDS), "hw.dll")?;
            let panel =
                interface(vgui2, c"VGUI_Panel007").ok_or("no VGUI_Panel007 from vgui2.dll")?;
            let surface =
                interface(hw, c"VGUI_Surface026").ok_or("no VGUI_Surface026 from hw.dll")?;
            // Safety: a module handle the loader gave us.
            let size = unsafe { crate::pe::image_identity(gameui as *mut u8) }
                .map_or(0, |(_, size)| size as usize);
            Ok(Api {
                panel,
                surface,
                gameui: (gameui, gameui + size),
                set_sizeable: gameui + ui.set_sizeable,
                is_sizeable: gameui + ui.is_sizeable,
                builds: format!("{ui_name} GameUI, {vgui2_name} vgui2, {hw_name} engine"),
            })
        })())
    }

    fn text(raw: *const c_char) -> String {
        if raw.is_null() {
            String::new()
        } else {
            // Safety: a NUL-terminated string the panel system owns.
            unsafe { CStr::from_ptr(raw) }
                .to_string_lossy()
                .into_owned()
        }
    }

    impl Api {
        /// The GameUI `Frame` behind `vp`, or `None` for any other popup.
        unsafe fn frame(&self, vp: Vpanel) -> Option<*mut c_void> {
            unsafe {
                let module: StrOfPanelFn = slot(self.panel, PANEL_SLOT_GET_MODULE_NAME);
                let get_panel: GetPanelFn = slot(self.panel, PANEL_SLOT_GET_PANEL);
                let object = get_panel(self.panel, vp, module(self.panel, vp));
                if object.is_null() {
                    return None;
                }
                // DoD Studio's own window is a GameUI Frame with a copied
                // vftable, so the range check below would turn it away.
                if object as usize == crate::studio_panel::object() {
                    return Some(object);
                }
                let vftable = *(object as *const usize);
                if vftable < self.gameui.0
                    || vftable + (FRAME_SLOT_IS_SIZEABLE + 1) * 4 > self.gameui.1
                {
                    return None;
                }
                let is_sizeable = *((vftable + FRAME_SLOT_IS_SIZEABLE * 4) as *const usize);
                (is_sizeable == self.is_sizeable).then_some(object)
            }
        }

        unsafe fn sizeable(&self, frame: *mut c_void) -> bool {
            let is_sizeable: IsSizeableFn = unsafe { std::mem::transmute(self.is_sizeable) };
            unsafe { is_sizeable(frame) & 0xff != 0 }
        }

        unsafe fn set_sizeable(&self, frame: *mut c_void, on: bool) {
            let set: SetSizeableFn = unsafe { std::mem::transmute(self.set_sizeable) };
            unsafe { set(frame, on as u32) };
        }

        unsafe fn rect(&self, vp: Vpanel) -> Rect {
            let (mut r, mut w, mut h) = (
                Rect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                },
                0,
                0,
            );
            unsafe {
                let get_pos: GetXyFn = slot(self.panel, PANEL_SLOT_GET_POS);
                let get_size: GetXyFn = slot(self.panel, PANEL_SLOT_GET_SIZE);
                get_pos(self.panel, vp, &mut r.x, &mut r.y);
                get_size(self.panel, vp, &mut w, &mut h);
            }
            Rect { w, h, ..r }
        }

        /// The window's own controls and where they are now, `Frame`'s
        /// pieces left out.
        unsafe fn design(&self, vp: Vpanel) -> Design {
            unsafe {
                let count: CountOfPanelFn = slot(self.panel, PANEL_SLOT_GET_CHILD_COUNT);
                let child: ChildFn = slot(self.panel, PANEL_SLOT_GET_CHILD);
                let name: StrOfPanelFn = slot(self.panel, PANEL_SLOT_GET_NAME);
                let frame = self.rect(vp);
                let children = (0..count(self.panel, vp).clamp(0, 256))
                    .map(|i| child(self.panel, vp, i))
                    .filter(|&c| c != 0 && !frame_part(&text(name(self.panel, c))))
                    .map(|c| (c, self.rect(c)))
                    .collect();
                Design {
                    size: (frame.w, frame.h),
                    children,
                }
            }
        }

        /// Moves and sizes the controls in `design` for the window's size now.
        /// Writes only what differs, so a window left alone costs reads.
        unsafe fn fit_children(&self, vp: Vpanel, design: &Design) {
            unsafe {
                let set_pos: XyFn = slot(self.panel, PANEL_SLOT_SET_POS);
                let set_size: XyFn = slot(self.panel, PANEL_SLOT_SET_SIZE);
                let frame = self.rect(vp);
                for &(child, was) in &design.children {
                    let want = fit(was, design.size, (frame.w, frame.h));
                    let now = self.rect(child);
                    if (now.x, now.y) != (want.x, want.y) {
                        set_pos(self.panel, child, want.x, want.y);
                    }
                    if (now.w, now.h) != (want.w, want.h) {
                        set_size(self.panel, child, want.w, want.h);
                    }
                }
            }
        }
    }

    fn walk(state: &mut State, api: &Api) {
        let (resizable, remember) = (resizable(), remember());
        if !resizable && !remember && state.windows.values().all(|w| !w.made_sizeable) {
            state.windows.clear();
            return;
        }
        if remember && state.saved.is_none() {
            let text = layout_path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .unwrap_or_default();
            state.saved = Some(parse(&text));
        }
        let mut present = HashSet::new();
        // Safety: slots of interfaces checked by tools/verify_window_layout.py
        // on exactly these builds; every panel comes from the surface itself.
        unsafe {
            let count: CountFn = slot(api.surface, SURFACE_SLOT_GET_POPUP_COUNT);
            let popup: PopupFn = slot(api.surface, SURFACE_SLOT_GET_POPUP);
            let visible: BoolOfPanelFn = slot(api.panel, PANEL_SLOT_IS_VISIBLE);
            let name: StrOfPanelFn = slot(api.panel, PANEL_SLOT_GET_NAME);
            let module: StrOfPanelFn = slot(api.panel, PANEL_SLOT_GET_MODULE_NAME);
            let set_pos: XyFn = slot(api.panel, PANEL_SLOT_SET_POS);
            let set_size: XyFn = slot(api.panel, PANEL_SLOT_SET_SIZE);
            let screen: ScreenFn = slot(api.surface, SURFACE_SLOT_GET_SCREEN_SIZE);

            for i in 0..count(api.surface).clamp(0, 256) {
                let vp = popup(api.surface, i);
                if vp == 0 {
                    continue;
                }
                let Some(frame) = api.frame(vp) else {
                    continue;
                };
                present.insert(vp);
                // Parked off screen while the DoD Studio window stands in for
                // it: that place is not one to save or restore.
                if vp == crate::studio_panel::parked_bar() {
                    continue;
                }
                let window = state.windows.entry(vp).or_insert_with(|| Window {
                    key: format!(
                        "{}/{}",
                        text(module(api.panel, vp)),
                        text(name(api.panel, vp))
                    ),
                    restored: false,
                    made_sizeable: false,
                    design: None,
                });

                if resizable && !api.sizeable(frame) {
                    api.set_sizeable(frame, true);
                    window.made_sizeable = true;
                } else if !resizable && window.made_sizeable {
                    api.set_sizeable(frame, false);
                    window.made_sizeable = false;
                }

                if visible(api.panel, vp) & 0xff == 0 {
                    window.restored = false;
                    continue;
                }
                if window.made_sizeable {
                    match &window.design {
                        None => {
                            let design = api.design(vp);
                            crate::debug::report(&format!(
                                "window_layout: {} -- {} control(s) follow its size",
                                window.key,
                                design.children.len()
                            ));
                            window.design = Some(design);
                        }
                        Some(design) => api.fit_children(vp, design),
                    }
                }
                if !remember {
                    continue;
                }
                let Some(saved) = state.saved.as_mut() else {
                    continue;
                };
                let ours = (frame as usize == crate::studio_panel::object())
                    .then(crate::studio_panel::designed_size)
                    .flatten();
                let designed = ours.or(window.design.as_ref().map(|d| d.size));
                if !window.restored {
                    window.restored = true;
                    if let Some(&want) = saved.get(&window.key) {
                        let (mut sw, mut sh) = (0, 0);
                        screen(api.surface, &mut sw, &mut sh);
                        let mut at = on_screen(want.at, sw, sh);
                        let want = if ours.is_some() {
                            studio_saved(want, ours)
                        } else {
                            want
                        };
                        let mut size =
                            restored_size(want, designed).filter(|_| api.sizeable(frame));
                        if ours.is_some()
                            && let Some((_, tall)) = &mut size
                        {
                            (at.y, *tall) = above_the_bottom(*tall, at, sh);
                        }
                        if let Some((w, h)) = size {
                            set_size(api.panel, vp, w, h);
                            if let Some(design) = &window.design {
                                api.fit_children(vp, design);
                            }
                        }
                        set_pos(api.panel, vp, at.x, at.y);
                        let size = match size {
                            Some((w, h)) => format!("{w}x{h}"),
                            None => "at its own size".to_string(),
                        };
                        crate::debug::report(&format!(
                            "window_layout: put {} back at {},{} {size}",
                            window.key, at.x, at.y
                        ));
                    }
                    continue;
                }
                let now = Saved {
                    at: api.rect(vp),
                    design: designed,
                };
                if now.at.w > 0 && now.at.h > 0 && saved.get(&window.key) != Some(&now) {
                    saved.insert(window.key.clone(), now);
                    state.changed_at = Some(state.frame);
                }
            }
        }
        state.windows.retain(|vp, _| present.contains(vp));

        if let Some(at) = state.changed_at
            && state.frame >= at + SAVE_AFTER_STILL_POLLS * POLL_EVERY
        {
            state.changed_at = None;
            if let (Some(path), Some(saved)) = (layout_path(), state.saved.as_ref()) {
                let written = std::fs::write(&path, render(saved)).is_ok();
                unsafe {
                    crate::debug::report(&format!(
                        "window_layout: {} {} window position(s) to {}",
                        if written { "saved" } else { "could not save" },
                        saved.len(),
                        path.display()
                    ))
                };
            }
        }
    }

    pub(super) fn remembered_number(key: &str) -> Option<i32> {
        STATE.with(|cell| {
            let state = cell.try_borrow().ok()?;
            state.saved.as_ref()?.get(key).and_then(number)
        })
    }

    pub(super) fn remember_number(key: &str, n: i32) {
        STATE.with(|cell| {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return;
            };
            let frame = state.frame;
            // Nothing read yet, or `ds_ui_remember_layout 0`.
            if !remember() {
                return;
            }
            let Some(saved) = state.saved.as_mut() else {
                return;
            };
            saved.insert(key.to_string(), number_line(n));
            state.changed_at = Some(frame);
        });
    }

    pub(super) fn poll() {
        STATE.with(|cell| {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return;
            };
            state.frame += 1;
            if state.frame % POLL_EVERY != 0 {
                return;
            }
            if let Install::Waiting = state.install {
                match install() {
                    None => return, // a DLL isn't loaded yet
                    Some(Ok(api)) => {
                        unsafe {
                            crate::debug::report(&format!(
                                "window_layout: ready ({}) -- {RESIZABLE_NAME} and {REMEMBER_NAME} (#408)",
                                api.builds
                            ))
                        };
                        state.install = Install::Ready(api);
                    }
                    Some(Err(why)) => {
                        unsafe {
                            crate::debug::report(&format!("window_layout: not installed -- {why}"))
                        };
                        state.install = Install::Refused;
                    }
                }
            }
            // Taken out and put back so `walk` can borrow the rest of the state.
            let install = std::mem::replace(&mut state.install, Install::Waiting);
            if let Install::Ready(api) = &install {
                walk(&mut state, api);
            }
            state.install = install;
        });
    }
}

/// A number kept beside the windows' places, under a name that is no window's,
/// as a line of the same shape: an older hook then keeps it in the file.
fn number_line(n: i32) -> Saved {
    let at = Rect {
        x: n,
        y: 0,
        w: 1,
        h: 1,
    };
    Saved { at, design: None }
}

#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit window remembers a number")
)]
fn number(saved: &Saved) -> Option<i32> {
    (saved.design.is_none() && (saved.at.w, saved.at.h) == (1, 1)).then_some(saved.at.x)
}

/// The number [`remember_number`] kept under `key`.
#[cfg(target_arch = "x86")]
pub(crate) fn remembered_number(key: &str) -> Option<i32> {
    hook::remembered_number(key)
}

/// Keeps `n` under `key` for the next session, while `ds_ui_remember_layout`
/// is on.
#[cfg(target_arch = "x86")]
pub(crate) fn remember_number(key: &str, n: i32) {
    hook::remember_number(key, n);
}

/// Walks GameUI's windows every few frames, from `commands::poll`. Waits for
/// `GameUI.dll`, `vgui2.dll` and `hw.dll`, and costs a cvar read or two while
/// both settings are off.
pub fn poll() {
    #[cfg(target_arch = "x86")]
    hook::poll();
}

#[cfg(test)]
#[path = "window_layout_tests.rs"]
mod tests;
