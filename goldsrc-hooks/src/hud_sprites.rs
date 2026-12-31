//! `ds_map_hide_asset` for HUD sprites (#808): the sheets DoD's HUD draws
//! in 2D (`sprites/hud_icons.spr`, `clip_bullets.spr`, `hud_mgbarrels.spr`...)
//! and the icons `sprites/hud.txt` cuts out of them.
//!
//! The HUD never goes through `HUD_AddEntity`, an effect or a particle: it
//! loads a sheet with the engine's `SPR_Load`, picks it with `SPR_Set`, and
//! draws a rectangle of it with `SPR_Draw`, `SPR_DrawHoles` or
//! `SPR_DrawAdditive` (`cl_enginefunc_t` slots 0 and 4..7). `hud.txt` names
//! every icon with its sheet and rectangle, and DoD's HUD code finds icons by
//! those names (`GetSpriteIndex`), so a user can name one the same way:
//!
//! - `ds_map_hide_asset add sprites/hud_icons.spr`: everything drawn from
//!   that sheet.
//! - `ds_map_hide_asset add icon_bandage`: that one `hud.txt` entry.
//!
//! ## How
//!
//! Five pointers in `client.dll`'s own `gEngfuncs` copy are redirected here
//! (the pattern `engine::client_cmd::watch_client_commands` uses for `pfnClientCmd`: a
//! struct client.dll owns, not the engine's table). `SPR_Load` records which
//! handle is which path; `SPR_Set` remembers the handle the HUD picked and
//! whether its sheet is hidden; the three draws return early when the sheet
//! is hidden, or when the rectangle they were given is a hidden `hud.txt`
//! entry of that sheet. Several entries can share an origin (`number_0` and
//! `icon_mg_deploy` both start at 0,0 of `hud_icons`), so the whole
//! rectangle is the key, not the corner.
//!
//! The same hooks draw each player's crosshair from Studio's Players table
//! (#428): `SPR_Set` also notes whether the sheet is one of the crosshair's,
//! and a draw of it goes through `player_crosshair::swap`.
//!
//! And they keep the game from drawing a sprite it has already unloaded, which
//! crashes the engine (`hud_sprite_guard`, #2480).
//!
//! Installed from `engine/client_exports.rs` as soon as client.dll's `Initialize` has run,
//! before the HUD's first `VidInit` loads its sheets (a hook put in on the
//! first `add` would never see those loads and could not name a handle).
//! The slot numbers are checked against the binary by
//! `tools/verify_hud_sprite_slots.py`.
#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the hooks are 32-bit only")
)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::RwLock;
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicPtr, AtomicU8, AtomicU32, AtomicUsize, Ordering,
};

use crate::hide_asset::DrawnAs;

/// `cl_enginefunc_t` slots, in declaration order from the SDK's
/// `cdll_int.h` (`engine/sdk.rs` holds the same table from
/// `pfnRegisterVariable` on).
pub const ENGFUNCS_SLOT_SPR_LOAD: usize = 0;
pub const ENGFUNCS_SLOT_SPR_SET: usize = 4;
pub const ENGFUNCS_SLOT_SPR_DRAW: usize = 5;
pub const ENGFUNCS_SLOT_SPR_DRAW_HOLES: usize = 6;
pub const ENGFUNCS_SLOT_SPR_DRAW_ADDITIVE: usize = 7;

/// The engine's `wrect_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wrect {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

/// One `hud.txt` line: the sheet it comes from (as `SPR_Load` is given it,
/// `sprites/<sheet>.spr`) and its rectangle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudIcon {
    pub name: String,
    pub sheet: String,
    pub rect: Wrect,
}

/// Parses `hud.txt`: a count line, then `name resolution sheet x y w h` per
/// icon. Lines that don't fit are skipped, so a stray comment can't abort the
/// game under `panic = "abort"`.
pub fn parse_hud_txt(text: &str) -> Vec<HudIcon> {
    let mut icons = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.len() < 7 || words[0].starts_with("//") {
            continue;
        }
        let nums: Option<Vec<i32>> = words[3..7].iter().map(|w| w.parse().ok()).collect();
        let Some(nums) = nums else { continue };
        let (x, y, w, h) = (nums[0], nums[1], nums[2], nums[3]);
        icons.push(HudIcon {
            name: words[0].to_string(),
            sheet: format!("sprites/{}.spr", words[2]),
            rect: Wrect {
                left: x,
                right: x + w,
                top: y,
                bottom: y + h,
            },
        });
    }
    icons
}

/// Where the game's `hud.txt` is: the `-addons` folder's copy first (it
/// overrides `dod\`'s in the engine's search path), then the game folder's.
fn hud_txt_paths() -> Vec<std::path::PathBuf> {
    let root = crate::game_folder::game_root();
    vec![
        root.join(crate::game_folder::addon_name())
            .join("sprites")
            .join("hud.txt"),
        crate::game_folder::mod_dir()
            .join("sprites")
            .join("hud.txt"),
    ]
}

/// The icons of the game's `hud.txt`, read afresh each time (a console
/// command, not a per-frame path).
pub fn hud_icons() -> Vec<HudIcon> {
    for path in hud_txt_paths() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            return parse_hud_txt(&text);
        }
    }
    Vec::new()
}

/// The `hud.txt` entry called `name`, if there is one. The first entry wins
/// where a name repeats (the HUD's own lookup takes the first too).
pub fn lookup(name: &str) -> Option<HudIcon> {
    hud_icons()
        .into_iter()
        .find(|i| i.name.eq_ignore_ascii_case(name))
}

/// Whether a typed argument names a `hud.txt` icon rather than a file: no
/// folder separator and no extension.
pub fn looks_like_icon_name(arg: &str) -> bool {
    !arg.is_empty() && !arg.contains(['/', '\\', '.'])
}

/// The sheets `SPR_Set` has picked this session, in first-seen order (capped
/// so a stray loop can't grow it without bound), for `list`.
static DRAWN_SHEETS: RwLock<Vec<String>> = RwLock::new(Vec::new());
const DRAWN_CAP: usize = 64;

/// `list`'s report of what the HUD has drawn so far, with the `hud.txt`
/// names each sheet holds, so nobody has to open the file to find a name.
pub fn drawn_report() -> String {
    let sheets = match DRAWN_SHEETS.read() {
        Ok(s) if !s.is_empty() => s.clone(),
        _ => return String::new(),
    };
    let icons = hud_icons();
    let mut out =
        String::from("HUD sheets drawn so far (hide by sheet path, or by a hud.txt name):\n");
    for sheet in sheets {
        let names: Vec<&str> = icons
            .iter()
            .filter(|i| i.sheet.eq_ignore_ascii_case(&sheet))
            .map(|i| i.name.as_str())
            .collect();
        out.push_str(&format!(
            "  {sheet}: {}\n",
            if names.is_empty() {
                "(no hud.txt names)".to_string()
            } else {
                names.join(" ")
            }
        ));
    }
    out
}

fn note_drawn(sheet: &str) {
    if let Ok(list) = DRAWN_SHEETS.read()
        && (list.iter().any(|s| s == sheet) || list.len() >= DRAWN_CAP)
    {
        return;
    }
    if let Ok(mut list) = DRAWN_SHEETS.write()
        && !list.iter().any(|s| s == sheet)
        && list.len() < DRAWN_CAP
    {
        list.push(sheet.to_string());
    }
}

/// Sprite handle -> path, as `SPR_Load` handed them out. Handles are small
/// integers the engine reuses only across level changes (a `VidInit`), when
/// the HUD loads everything again and the map is rewritten.
static HANDLES: RwLock<Vec<(i32, String)>> = RwLock::new(Vec::new());

/// What `SPR_Set` picked last: the index into [`HANDLES`] (`usize::MAX` for
/// unknown), and whether none of it is drawn: the whole sheet is hidden, or
/// the game has unloaded it (`hud_sprite_guard`). Atomics, since the draws run
/// many times a frame.
static CURRENT: AtomicUsize = AtomicUsize::new(usize::MAX);
static CURRENT_HIDDEN: AtomicBool = AtomicBool::new(false);
/// The handle and colour `SPR_Set` was given last, and whether its sheet is
/// one of the crosshair's (`player_crosshair::Sheet`), so a swapped draw can
/// set the game's sprite back after it.
static CURRENT_HANDLE: AtomicI32 = AtomicI32::new(0);
static CURRENT_RGB: [AtomicI32; 3] = [const { AtomicI32::new(0) }; 3];
static CURRENT_SHEET: AtomicU8 = AtomicU8::new(0);
/// The `weapons<N>` number of the sheet `SPR_Set` picked last when it is a
/// kill-feed sheet uploaded with soft edges, whose `SPR_DrawHoles` then
/// blends and drops shared rows (`hud_sprite_edges.rs`, #841); 0 otherwise.
static CURRENT_SOFT: AtomicU32 = AtomicU32::new(0);

type SprLoadFn = unsafe extern "C" fn(*const c_char) -> i32;
type SprSetFn = unsafe extern "C" fn(i32, i32, i32, i32);
type SprDrawFn = unsafe extern "C" fn(i32, i32, i32, *const Wrect);

static REAL_SPR_LOAD: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static REAL_SPR_SET: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static REAL_SPR_DRAW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static REAL_SPR_DRAW_HOLES: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static REAL_SPR_DRAW_ADDITIVE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The `gEngfuncs` copy the hooks went into (0 = not installed).
static INSTALLED_AT: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_spr_load(name: *const c_char) -> i32 {
    let real = REAL_SPR_LOAD.load(Ordering::Acquire);
    if real.is_null() {
        return 0;
    }
    let real: SprLoadFn = unsafe { std::mem::transmute(real) };
    let handle = unsafe { real(name) };
    if handle != 0 && !name.is_null() {
        let path = unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned();
        // The HUD loads its sheets again at every level load, and handles
        // loaded for the crosshair may then name other sprites.
        if crate::player_crosshair::Sheet::of(&path) == crate::player_crosshair::Sheet::Custom {
            crate::player_crosshair::hud_reloaded();
        }
        // The kill feed's shared rows, from hud.txt, once (#841). A kill-feed
        // sheet loading is also the HUD loading its sheets again, which the
        // even layout's atlas follows (#1022).
        if crate::hud_sprite_edges::sheet_of_path(&path).is_some() {
            crate::hud_sprite_edges::load_trims(hud_icons);
            HUD_LOADS.fetch_add(1, Ordering::Relaxed);
        }
        if let Ok(mut map) = HANDLES.write() {
            match map.iter_mut().find(|(h, _)| *h == handle) {
                Some(entry) => entry.1 = path,
                None => map.push((handle, path)),
            }
        }
    }
    handle
}

unsafe extern "C" fn hook_spr_set(handle: i32, r: i32, g: i32, b: i32) {
    use crate::player_crosshair::Sheet;
    let (index, hidden, unloaded, sheet, soft) = match HANDLES.read() {
        Ok(map) => match map.iter().position(|(h, _)| *h == handle) {
            Some(i) => {
                let path = &map[i].1;
                note_drawn(path);
                (
                    i,
                    crate::hide_asset::should_hide(path, DrawnAs::HudSprite),
                    crate::hud_sprite_guard::unloaded(handle, path),
                    Sheet::of(path),
                    crate::hud_sprite_edges::soft_sheet(path),
                )
            }
            None => (usize::MAX, false, false, Sheet::Other, 0),
        },
        Err(_) => (usize::MAX, false, false, Sheet::Other, 0),
    };
    CURRENT.store(index, Ordering::Relaxed);
    CURRENT_SOFT.store(soft, Ordering::Relaxed);
    CURRENT_HIDDEN.store(hidden || unloaded, Ordering::Relaxed);
    CURRENT_HANDLE.store(handle, Ordering::Relaxed);
    for (slot, value) in CURRENT_RGB.iter().zip([r, g, b]) {
        slot.store(value, Ordering::Relaxed);
    }
    CURRENT_SHEET.store(sheet as u8, Ordering::Relaxed);
    if unloaded {
        // The engine's SPR_Set reads the model without looking (#2480).
        return;
    }
    let real = REAL_SPR_SET.load(Ordering::Acquire);
    if !real.is_null() {
        let real: SprSetFn = unsafe { std::mem::transmute(real) };
        unsafe { real(handle, r, g, b) };
    }
}

/// Whether the draw about to happen is of something hidden: the whole sheet
/// (or one the game has unloaded), or this rectangle of it as a hidden
/// `hud.txt` entry.
fn skip_draw(prc: *const Wrect) -> bool {
    if CURRENT_HIDDEN.load(Ordering::Relaxed) {
        return true;
    }
    if prc.is_null() || !crate::hide_asset::has_hud_icons() {
        return false;
    }
    let index = CURRENT.load(Ordering::Relaxed);
    let rect = unsafe { *prc };
    match HANDLES.read() {
        Ok(map) => map
            .get(index)
            .is_some_and(|(_, path)| crate::hide_asset::should_hide_hud_icon(path, &rect)),
        Err(_) => false,
    }
}

/// One of the three draws, through to the engine, under the crosshair's zoom
/// when it is one of the crosshair's (`crosshair_scale`), over its border when
/// it has one (`crosshair_outline`).
///
/// # Safety
///
/// `prc` is the rect the game passed, null or valid for the call.
unsafe fn draw_through(slot: &AtomicPtr<c_void>, frame: i32, x: i32, y: i32, prc: *const Wrect) {
    let real = slot.load(Ordering::Acquire);
    if real.is_null() {
        return;
    }
    let real: SprDrawFn = unsafe { std::mem::transmute(real) };
    let sheet = crate::player_crosshair::Sheet::from_u8(CURRENT_SHEET.load(Ordering::Relaxed));
    // The swap is decided once, before the zoom: the zoom fits the rect that
    // is drawn, the table's tile when it replaces the game's.
    let swap = if REAL_SPR_SET.load(Ordering::Acquire).is_null() {
        None
    } else {
        unsafe { crate::player_crosshair::swap(sheet, prc, x, y) }
    };
    let drawn = match swap {
        Some((_, rect, nx, ny)) => Some((nx, ny, rect)),
        // Safety: the game's rect, null or valid for the call.
        None => (!prc.is_null()).then(|| (x, y, unsafe { *prc })),
    };
    let zoom = drawn.and_then(|(dx, dy, rect)| unsafe {
        crate::crosshair_scale::zoom(sheet, prc, dx, dy, &rect)
    });
    if std::ptr::eq(slot, &REAL_SPR_DRAW_HOLES)
        && let Some(zoom) = zoom
        && let Some(outline) = unsafe { crate::crosshair_outline::of_draw(sheet, prc) }
    {
        // Safety: a HUD draw, on the engine's GL thread.
        unsafe {
            crate::crosshair_outline::draw(outline, zoom, |tint| {
                draw_sprite(real, swap, frame, x, y, prc, Some(tint))
            })
        };
    }
    let draw = || unsafe { draw_sprite(real, swap, frame, x, y, prc, None) };
    if let Some(zoom) = zoom
        // Safety: a HUD draw, on the engine's GL thread.
        && unsafe { zoom.run(draw) }
    {
        return;
    }
    draw();
}

/// The crosshair's own draw as the Players table says (`swap`, from
/// `player_crosshair::swap`: the table's sprite set for this one draw, then
/// the game's set back), anything else as asked. `tint` draws it in that
/// colour instead of the game's, for this one draw too.
///
/// # Safety
///
/// As [`draw_through`].
unsafe fn draw_sprite(
    real: SprDrawFn,
    swap: Option<(i32, Wrect, i32, i32)>,
    frame: i32,
    x: i32,
    y: i32,
    prc: *const Wrect,
    tint: Option<[i32; 3]>,
) {
    let set = REAL_SPR_SET.load(Ordering::Acquire);
    if set.is_null() {
        unsafe { real(frame, x, y, prc) };
        return;
    }
    let set: SprSetFn = unsafe { std::mem::transmute(set) };
    let [r, g, b] = CURRENT_RGB.each_ref().map(|c| c.load(Ordering::Relaxed));
    let [tr, tg, tb] = tint.unwrap_or([r, g, b]);
    let game = CURRENT_HANDLE.load(Ordering::Relaxed);
    if let Some((handle, rect, nx, ny)) = swap {
        unsafe {
            set(handle, tr, tg, tb);
            real(0, nx, ny, &rect);
            set(game, r, g, b);
        }
        return;
    }
    if tint.is_none() {
        unsafe { real(frame, x, y, prc) };
        return;
    }
    unsafe {
        set(game, tr, tg, tb);
        real(frame, x, y, prc);
        set(game, r, g, b);
    }
}

unsafe extern "C" fn hook_spr_draw(frame: i32, x: i32, y: i32, prc: *const Wrect) {
    if skip_draw(prc) {
        return;
    }
    unsafe { draw_through(&REAL_SPR_DRAW, frame, x, y, prc) };
}

unsafe extern "C" fn hook_spr_draw_holes(frame: i32, x: i32, y: i32, prc: *const Wrect) {
    if skip_draw(prc) {
        return;
    }
    let soft = CURRENT_SOFT.load(Ordering::Relaxed);
    if soft != 0 {
        // A kill-feed icon without the rows the icon below it owns; same
        // top, so it draws at the same place.
        // Safety: `prc` is the game's rect, null or valid for the call.
        let trimmed =
            (!prc.is_null()).then(|| crate::hud_sprite_edges::trimmed(soft, unsafe { &*prc }));
        let rect = trimmed.flatten();
        let prc = rect.as_ref().map_or(prc, |r| r as *const Wrect);
        // Safety: a HUD draw, on the engine's GL thread.
        unsafe {
            crate::hud_sprite_edges::draw_blended(|| {
                draw_through(&REAL_SPR_DRAW_HOLES, frame, x, y, prc)
            })
        };
        return;
    }
    unsafe { draw_through(&REAL_SPR_DRAW_HOLES, frame, x, y, prc) };
}

unsafe extern "C" fn hook_spr_draw_additive(frame: i32, x: i32, y: i32, prc: *const Wrect) {
    if skip_draw(prc) {
        return;
    }
    unsafe { draw_through(&REAL_SPR_DRAW_ADDITIVE, frame, x, y, prc) };
}

/// How many `weapons<N>` sheet loads [`hook_spr_load`] has seen: it moves at
/// every level load, when the HUD loads its sheets again and handles loaded
/// before may name other sprites.
static HUD_LOADS: AtomicU32 = AtomicU32::new(0);

/// [`HUD_LOADS`], for a module that keeps a handle of its own.
pub fn hud_generation() -> u32 {
    HUD_LOADS.load(Ordering::Relaxed)
}

/// Whether the five `SPR_*` hooks are in.
pub fn installed() -> bool {
    INSTALLED_AT.load(Ordering::Acquire) != 0
        && !REAL_SPR_SET.load(Ordering::Acquire).is_null()
        && !REAL_SPR_DRAW_HOLES.load(Ordering::Acquire).is_null()
}

/// Draws `rect` of frame `frame` of sprite `handle` with the engine's
/// `SPR_DrawHoles`, in place of the draw of `game_rect` the game asked for
/// with the sprite it set last (the kill feed's even layout draws its own
/// atlas, #1022): nothing when that draw would be hidden
/// (`ds_map_hide_asset`, by the game's sheet or icon, or by `sheet`, the
/// stand-in's path), blended as a soft sheet's draw when `blend`, and the
/// game's sprite and colour set back after. Returns `false`, drawing
/// nothing, when the hooks aren't in or the engine has unloaded `handle`
/// (`hud_sprite_guard`).
///
/// # Safety
///
/// Only from a HUD draw, on the engine's thread with its GL context current.
pub unsafe fn draw_holes_instead(
    handle: i32,
    sheet: &str,
    frame: i32,
    (x, y): (i32, i32),
    rect: &Wrect,
    game_rect: &Wrect,
    blend: bool,
) -> bool {
    let (set, draw) = (
        REAL_SPR_SET.load(Ordering::Acquire),
        REAL_SPR_DRAW_HOLES.load(Ordering::Acquire),
    );
    if set.is_null() || draw.is_null() {
        return false;
    }
    if skip_draw(game_rect) || crate::hide_asset::should_hide(sheet, DrawnAs::HudSprite) {
        return true;
    }
    if crate::hud_sprite_guard::unloaded(handle, sheet) {
        return false;
    }
    let set: SprSetFn = unsafe { std::mem::transmute(set) };
    let draw: SprDrawFn = unsafe { std::mem::transmute(draw) };
    let [r, g, b] = CURRENT_RGB.each_ref().map(|c| c.load(Ordering::Relaxed));
    // Safety: the engine's own calls, from a HUD draw.
    unsafe {
        set(handle, r, g, b);
        if blend {
            crate::hud_sprite_edges::draw_blended(|| draw(frame, x, y, rect));
        } else {
            draw(frame, x, y, rect);
        }
        set(CURRENT_HANDLE.load(Ordering::Relaxed), r, g, b);
    }
    true
}

/// Loads a sprite with the engine's own `SPR_Load` for the crosshair
/// (`player_crosshair`) and the kill feed's even-layout atlas
/// (`deathmsg::even`), past [`hook_spr_load`] so loading `customXHair.spr`
/// for a row doesn't count as the HUD reloading. 0 when the hooks aren't in
/// or the engine refused it. Called from `HUD_Frame`, on the game's thread.
pub fn load_sprite(path: &str) -> i32 {
    let real = REAL_SPR_LOAD.load(Ordering::Acquire);
    let Ok(name) = std::ffi::CString::new(path) else {
        return 0;
    };
    if real.is_null() {
        return 0;
    }
    let real: SprLoadFn = unsafe { std::mem::transmute(real) };
    // The engine keeps its own copy of the name.
    unsafe { real(name.as_ptr()) }
}

/// Points each of `hooks`' slots at its hook with `patch`, which answers what
/// the slot held, and keeps that as the engine's own. A slot that held the
/// hook already, from an [`install`] that couldn't do them all, keeps what it
/// had: taken for the engine's, our own function would call itself until the
/// game's stack is gone (#2273). Returns how many slots hold their hook.
#[cfg(any(test, target_arch = "x86"))]
fn hook_slots<E: std::fmt::Display>(
    hooks: &[(usize, &AtomicPtr<c_void>, *mut c_void)],
    mut patch: impl FnMut(usize, *mut c_void) -> Result<*mut c_void, E>,
) -> usize {
    let mut done = 0;
    for &(slot, real, hook) in hooks {
        match patch(slot, hook) {
            Ok(was) => {
                if was != hook {
                    real.store(was, Ordering::Release);
                }
                done += 1;
            }
            Err(why) => unsafe {
                crate::debug::report(&format!("hud_sprites: slot {slot} not hooked -- {why}"))
            },
        }
    }
    done
}

/// Redirects the five `SPR_*` pointers in client.dll's `gEngfuncs` copy
/// here. Once per copy; a second call is free.
#[cfg(target_arch = "x86")]
pub fn install() {
    let Some(gengfuncs) = crate::engine::client_gengfuncs() else {
        unsafe {
            crate::debug::report(
                "hud_sprites: client.dll's gEngfuncs copy not found yet; HUD sprites not hidden",
            )
        };
        crate::hud_sprite_guard::report_not_installed("client.dll's gEngfuncs copy not found yet");
        return;
    };
    if INSTALLED_AT.load(Ordering::Acquire) == gengfuncs as usize {
        return;
    }
    let hooks: [(usize, &AtomicPtr<c_void>, *mut c_void); 5] = [
        (
            ENGFUNCS_SLOT_SPR_LOAD,
            &REAL_SPR_LOAD,
            hook_spr_load as *mut c_void,
        ),
        (
            ENGFUNCS_SLOT_SPR_SET,
            &REAL_SPR_SET,
            hook_spr_set as *mut c_void,
        ),
        (
            ENGFUNCS_SLOT_SPR_DRAW,
            &REAL_SPR_DRAW,
            hook_spr_draw as *mut c_void,
        ),
        (
            ENGFUNCS_SLOT_SPR_DRAW_HOLES,
            &REAL_SPR_DRAW_HOLES,
            hook_spr_draw_holes as *mut c_void,
        ),
        (
            ENGFUNCS_SLOT_SPR_DRAW_ADDITIVE,
            &REAL_SPR_DRAW_ADDITIVE,
            hook_spr_draw_additive as *mut c_void,
        ),
    ];
    // Safety: the live copy.
    let done = hook_slots(&hooks, |slot, hook| unsafe {
        crate::engine::patch_gengfuncs_slot(gengfuncs, slot, hook)
    });
    if done == hooks.len() {
        INSTALLED_AT.store(gengfuncs as usize, Ordering::Release);
        // Only with all five in: the guard goes by the numbers `SPR_Load`
        // gave, and a skipped `SPR_Set` relies on the draws after it being
        // dropped too.
        // Safety: the live copy.
        unsafe { crate::hud_sprite_guard::install(gengfuncs) };
    } else {
        crate::hud_sprite_guard::report_not_installed("not every SPR_* hook went in");
    }
    unsafe {
        crate::debug::report(&format!(
            "hud_sprites: {done} of 5 SPR_* pointers in gEngfuncs at {gengfuncs:p} now go through ds_map_hide_asset (#808)"
        ))
    };
}

#[cfg(not(target_arch = "x86"))]
pub fn install() {}

#[cfg(test)]
mod tests {
    use super::*;

    const HUD: &str = "4\n\
        number_0\t\t\t640\t\thud_icons \t \t0\t0\t20\t25\t\n\
        icon_bandage\t\t\t640\t\thud_icons  \t\t65      0      \t64      64\n\
        clip_garand_full  \t\t640\t\tclip_bullets   \t\t0   \t183   \t57  \t48\n\
        // a comment\n\
        broken line here\n";

    /// #2273: with one slot refused, the next try hooks that one and keeps
    /// the engine's functions the first try found in the others.
    #[test]
    fn a_second_try_keeps_the_engines_own_functions() {
        let at = |address: usize| address as *mut c_void;
        let reals = [const { AtomicPtr::new(std::ptr::null_mut()) }; 2];
        let hooks = [(0, &reals[0], at(0x100)), (1, &reals[1], at(0x101))];
        let mut table = [at(0x10), at(0x11)];
        let mut refused = Some(1);
        let mut patch = |slot: usize, hook| {
            if refused.take_if(|refused| *refused == slot).is_some() {
                return Err("refused");
            }
            Ok(std::mem::replace(&mut table[slot], hook))
        };
        assert_eq!(hook_slots(&hooks, &mut patch), 1);
        assert_eq!(hook_slots(&hooks, &mut patch), 2);
        assert_eq!(table, [at(0x100), at(0x101)]);
        let kept = reals.each_ref().map(|real| real.load(Ordering::Acquire));
        assert_eq!(kept, [at(0x10), at(0x11)]);
    }

    #[test]
    fn hud_txt_lines_become_sheet_paths_and_rectangles() {
        let icons = parse_hud_txt(HUD);
        assert_eq!(icons.len(), 3);
        assert_eq!(icons[1].name, "icon_bandage");
        assert_eq!(icons[1].sheet, "sprites/hud_icons.spr");
        assert_eq!(
            icons[1].rect,
            Wrect {
                left: 65,
                right: 129,
                top: 0,
                bottom: 64
            }
        );
        assert_eq!(icons[2].sheet, "sprites/clip_bullets.spr");
        assert_eq!(icons[2].rect.bottom, 231);
    }

    #[test]
    fn two_icons_at_one_corner_differ_by_their_size() {
        let icons = parse_hud_txt(
            "2\nnumber_0 640 hud_icons 0 0 20 25\nicon_mg_deploy 640 hud_icons 0 0 64 64\n",
        );
        assert_ne!(icons[0].rect, icons[1].rect);
        assert_eq!(
            (icons[0].rect.left, icons[0].rect.top),
            (icons[1].rect.left, icons[1].rect.top)
        );
    }

    const UNLOADED: i32 = 9001;
    const LOADED: i32 = 9002;
    const NEVER_HANDED_OUT: i32 = 9003;
    const RECT: Wrect = Wrect {
        left: 0,
        right: 8,
        top: 0,
        bottom: 8,
    };

    static ENGINE_SETS: RwLock<Vec<i32>> = RwLock::new(Vec::new());
    static ENGINE_DRAWS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn engine_set(handle: i32, _: i32, _: i32, _: i32) {
        ENGINE_SETS.write().unwrap().push(handle);
    }
    unsafe extern "C" fn engine_draw(_: i32, _: i32, _: i32, _: *const Wrect) {
        ENGINE_DRAWS.fetch_add(1, Ordering::Relaxed);
    }
    /// The engine's list after a load emptied it: only [`LOADED`] has a model.
    unsafe extern "C" fn engine_sprite(handle: i32) -> *const c_void {
        if handle == LOADED {
            std::ptr::dangling()
        } else {
            std::ptr::null()
        }
    }

    /// Stand-ins behind the real hooks, taken out again when dropped.
    struct Engine(
        #[allow(dead_code, reason = "held for its Drop")] crate::hud_sprite_guard::TestEngine,
    );

    impl Engine {
        /// `guard`: whether the hook can ask which sprites have a model.
        fn new(guard: bool) -> Engine {
            let engine = crate::hud_sprite_guard::TestEngine::new(if guard {
                engine_sprite as *mut c_void
            } else {
                std::ptr::null_mut()
            });
            *HANDLES.write().unwrap() = vec![
                (UNLOADED, "sprites/test_tnt.spr".to_string()),
                (LOADED, "sprites/test_hud.spr".to_string()),
            ];
            Self::put(engine_set as *mut c_void, engine_draw as *mut c_void);
            Self::reset();
            Engine(engine)
        }

        fn put(set: *mut c_void, draw: *mut c_void) {
            REAL_SPR_SET.store(set, Ordering::Release);
            for slot in [
                &REAL_SPR_DRAW,
                &REAL_SPR_DRAW_HOLES,
                &REAL_SPR_DRAW_ADDITIVE,
            ] {
                slot.store(draw, Ordering::Release);
            }
        }

        fn reset() {
            ENGINE_SETS.write().unwrap().clear();
            ENGINE_DRAWS.store(0, Ordering::Relaxed);
        }

        /// What reached the engine since the last look: the sprites set, and
        /// how many draws.
        fn saw(&self) -> (Vec<i32>, u32) {
            let saw = (
                ENGINE_SETS.read().unwrap().clone(),
                ENGINE_DRAWS.load(Ordering::Relaxed),
            );
            Self::reset();
            saw
        }

        /// The game picks `handle` and draws it with each of the three draws.
        fn draw_all(&self, handle: i32) -> (Vec<i32>, u32) {
            // Safety: stand-ins for the engine's functions, and a live rect.
            unsafe {
                hook_spr_set(handle, 255, 255, 255);
                hook_spr_draw(0, 0, 0, &RECT);
                hook_spr_draw_holes(0, 0, 0, &RECT);
                hook_spr_draw_additive(0, 0, 0, &RECT);
            }
            self.saw()
        }
    }

    impl Drop for Engine {
        fn drop(&mut self) {
            Self::put(std::ptr::null_mut(), std::ptr::null_mut());
            HANDLES.write().unwrap().clear();
        }
    }

    /// #2480: the item icon a player carries, drawn by its old number after a
    /// demo load emptied the engine's sprite list.
    #[test]
    fn a_sprite_the_game_has_unloaded_never_reaches_the_engine() {
        let engine = Engine::new(true);
        assert_eq!(engine.draw_all(UNLOADED), (vec![], 0), "skipped whole");
        assert_eq!(
            engine.draw_all(LOADED),
            (vec![LOADED], 3),
            "the next one draws"
        );
        assert_eq!(
            engine.draw_all(NEVER_HANDED_OUT),
            (vec![NEVER_HANDED_OUT], 3),
            "a number SPR_Load never gave is left to the engine"
        );
    }

    #[test]
    fn without_the_guard_every_sprite_goes_to_the_engine() {
        let engine = Engine::new(false);
        assert_eq!(engine.draw_all(UNLOADED), (vec![UNLOADED], 3));
    }

    /// The kill feed's even layout draws its atlas by a number from before
    /// the load too, in place of a game icon that has its model again.
    #[test]
    fn an_unloaded_stand_in_leaves_the_draw_to_the_game() {
        let engine = Engine::new(true);
        // Safety: as in `draw_all`.
        let draw = |handle| unsafe {
            hook_spr_set(LOADED, 255, 255, 255);
            engine.saw();
            draw_holes_instead(handle, "sprites/a.spr", 0, (0, 0), &RECT, &RECT, false)
        };
        assert!(!draw(UNLOADED), "the caller falls back to the game's icon");
        assert_eq!(engine.saw(), (vec![], 0));
        assert!(draw(LOADED));
        assert_eq!(engine.saw(), (vec![LOADED, LOADED], 1));
    }

    #[test]
    fn an_icon_name_has_no_folder_or_extension() {
        assert!(looks_like_icon_name("icon_bandage"));
        assert!(!looks_like_icon_name("sprites/hud_icons.spr"));
        assert!(!looks_like_icon_name("hud_icons.spr"));
        assert!(!looks_like_icon_name(""));
    }
}
