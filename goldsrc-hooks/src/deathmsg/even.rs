//! `ds_hud_deathmsg layout even`: every kill-feed weapon icon in a box of
//! one height, full magazines and bipods shown, every line one step (#1022).
//!
//! ## Why an atlas of our own
//!
//! [`super::scale`]'s rect copy is what `CHudDeathNotice::Draw` lays each
//! line out by (the anchor, the advance after the icon, the line step), so a
//! 26-row rect for every icon gives every line one step. But the engine
//! samples the texture from that same rect (`Draw_SpriteFrameHoles`:
//! texture coordinates `(rect +- 0.5) / frame size`), and Valve's 256x256
//! `weapons<N>` sheets are packed too tight for that: 27 of the 35 modelled
//! icons can't grow to 26 rows without reading the icon below. So
//! `killfeed_icons.py --even` draws every icon into a box of its own in an
//! atlas of each HD style's own, `sprites/dodstudio_killfeed_<style>.spr`,
//! and writes a rect table beside it (`dodstudio_killfeed_<style>.txt`,
//! `name frame x y w h`). This module loads the pair [`sprite_names`] finds
//! first for the style in force,
//! gives each `hud.txt` sprite index its box by name (`gHUD.m_rgszSpriteNames`,
//! [`super::scale::sprite_names`]), and `scale`'s icon draw then draws that
//! box of the atlas where the game drew its own rect (`hud_sprites::
//! draw_holes_instead`), while `scale`'s copy gives the line the box's size.
//!
//! ## When it draws
//!
//! Only after `layout even`, and only while everything it needs is there;
//! otherwise the game's own boxes and spacing, exactly as with `layout
//! default` (the default):
//!
//! - the sprite and the table on disk, both valid: every number in them is
//!   bounds-checked here before the engine is handed the sprite;
//! - HD on (`ds_hd_enabled 1`), and every frame of the atlas uploaded with
//!   its HD file this session (`hud_sprite_edges::atlas_all_soft`). The
//!   sprite's own pixels are a placeholder (grey boxes), so with HD off, or
//!   no atlas built for the style, nothing of it shows;
//! - the atlas loaded since the HUD last loaded its sheets (a level load can
//!   hand the same handle to another sprite);
//! - the same files the engine was first handed this session under that
//!   sprite's name: it keeps that upload until it exits, so a rebuilt atlas
//!   needs a restart.
//!
//! ## Which atlas (#2086)
//!
//! In [`sprite_names`]' order, the first whose sprite is on disk and whose
//! every frame has its HD file as this session sees the sprite folders
//! ([`choose`]; one the engine was already handed this session keeps its
//! place): `dodstudio_killfeed_overrides` (an atlas frozen with
//! `killfeed_icons.py --to-overrides`: `overrides` wins over every style, as
//! for every HD type), then the style's own `dodstudio_killfeed_<style>`, then
//! `dodstudio_killfeed`, the one atlas shared by every style that builds
//! before #2086 wrote. An atlas whose frames the session can't see (built
//! while the game was open, its frames deleted) would go up stock and stay
//! so until the game exits, so the next one draws instead and the hook log
//! says so once. One sprite for every style went out of step with each
//! other style's frames whenever a build changed the boxes, and since the
//! engine keeps a sprite's first upload per name, a style switched to in a
//! session kept the first style's frames. With a sprite per style, a
//! `ds_hd_style` change loads that style's own sprite (followed through
//! `texture_hires::style_generation`), whose frames go up with that style's
//! HD files; the shared or overrides sprite, once uploaded, stays as it went
//! up.
//!
//! It is followed every frame from `deathmsg::poll`, on the engine's thread:
//! `ds_hd_enabled 0` gives the game's layout from the next frame. The files
//! are read once per level load, never per frame.
//!
//! ## The gap between the names and the icon
//!
//! `Draw` puts the icon 5 px after the killer's name (`add eax, 5`,
//! `client+0x2b092`) and the victim's name right after the icon's box, and
//! the tool trims every box to its icon's visible columns, so with
//! `gap default` each name sits as far from every icon's art as the game puts
//! it from a rifle's. `gap <px>` makes both spaces `px` screen pixels instead,
//! counted from the name's outline when one is drawn, and on the killer's
//! side from our font's drop shadow, so neither eats into it
//! ([`gap_extras`]). The killer's side goes into its
//! width and draw (`font`'s killer sites, only on a line whose icon is in the
//! atlas), the victim's into the box's advance ([`line_rect`]), so a line
//! with no killer gets only the victim's.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the loading is 32-bit only")
)]

use std::sync::RwLock;
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicPtr, AtomicU8, AtomicU32, AtomicUsize, Ordering,
};

use super::scale::WRect;
use crate::hud_sprite_edges::{ATLAS_MAX_FRAMES, ATLAS_NAME};
use crate::plural::counted;

/// The overrides atlas's style part: `dodstudio_hd\<type>\overrides` wins
/// over every style (`texture_hires`), and so does this atlas.
const OVERRIDES: &str = "overrides";
/// The longest style name with an atlas of its own: the engine names the
/// sprite's frames `"<path>_<n>"` in a 64-byte buffer, so
/// `sprites/dodstudio_killfeed_<style>.spr_31` must stay under 64
/// characters (`killfeed_icons.py`'s `OWN_STYLE_MAX`). A longer style has no
/// atlas of its own (the tool refuses to build one: shorten the name); only
/// the overrides atlas or an old shared one can draw for it.
pub(super) const OWN_STYLE_MAX: usize = 64 - 1 - "sprites/_.spr_".len() - ATLAS_NAME.len() - 2;
/// The table's header word and the one version this reads.
const TABLE_VERSION: u32 = 1;
/// `MAX_SPRITE_NAME_LENGTH`: each `m_rgszSpriteNames` entry is this many
/// bytes, `strncpy`'d, so a 24-character name has no terminator
/// (`CHud::VidInit`, `client+0x21d1b`).
pub(super) const SPRITE_NAME_LEN: usize = 24;
/// A frame side past this is not ours (and `texture_hires` replaces none).
const MAX_SIDE: u32 = 4096;
/// More table lines than this is not a kill-feed table (`hud.txt` has ~200
/// entries, 42 of them `d_*`).
const MAX_BOXES: usize = 1024;
/// Files past these sizes are refused unread: two 256x256 frames are 128 KB.
const MAX_SPRITE_BYTES: u64 = 32 << 20;
const MAX_TABLE_BYTES: u64 = 1 << 20;

/// The layout `layout` sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layout {
    /// The game's own boxes and spacing, with today's icons.
    Default,
    /// Every icon in its box of the atlas.
    Even,
}

/// One icon's box: a frame of the atlas and a rect in it (stock pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AtlasBox {
    pub frame: u32,
    pub rect: WRect,
}

/// The rect table: the atlas's frame count and each icon's box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Table {
    pub frames: u32,
    pub boxes: Vec<(String, AtlasBox)>,
}

/// What a `.spr` holds, as far as the atlas needs: each frame's size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SpriteInfo {
    pub frames: Vec<(u32, u32)>,
}

/// The argument after `layout`.
pub(super) fn parse_args(rest: &[String]) -> Result<Layout, String> {
    match rest {
        [arg] if arg.eq_ignore_ascii_case("even") => Ok(Layout::Even),
        [arg] if arg.eq_ignore_ascii_case("default") => Ok(Layout::Default),
        _ => Err("expected even or default".to_string()),
    }
}

/// Parses the rect table: `//` comments and blank lines skipped, then a
/// header `dodstudio_killfeed <version> <frames>`, then `name frame x y w h`
/// per icon. Anything off is an error naming its line, never a guess: a bad
/// table draws the game's layout, not a wrong one.
pub(super) fn parse_table(text: &str) -> Result<Table, String> {
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with("//"));
    let (at, header) = lines.next().ok_or("the table is empty")?;
    let words: Vec<&str> = header.split_whitespace().collect();
    let frames = match words.as_slice() {
        [word, version, frames] if *word == ATLAS_NAME => {
            if version.parse::<u32>().ok() != Some(TABLE_VERSION) {
                return Err(format!(
                    "line {at}: table version {version}, this DLL reads {TABLE_VERSION}"
                ));
            }
            frames
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=ATLAS_MAX_FRAMES).contains(n))
                .ok_or(format!(
                    "line {at}: {frames} frames, expected 1..={ATLAS_MAX_FRAMES}"
                ))?
        }
        _ => {
            return Err(format!(
                "line {at}: expected the header `{ATLAS_NAME} {TABLE_VERSION} <frames>`"
            ));
        }
    };
    let mut boxes: Vec<(String, AtlasBox)> = Vec::new();
    for (at, line) in lines {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [name, rest @ ..] = words.as_slice() else {
            continue;
        };
        let nums: Option<Vec<u32>> = rest.iter().map(|w| w.parse().ok()).collect();
        let Some([frame, x, y, w, h]) = nums.and_then(|n| <[u32; 5]>::try_from(n).ok()) else {
            return Err(format!("line {at}: expected `name frame x y w h`"));
        };
        if !is_icon_name(name) {
            return Err(format!("line {at}: {name:?} is not a d_* sprite name"));
        }
        if frame >= frames {
            return Err(format!("line {at}: frame {frame}, the table has {frames}"));
        }
        let past = |at: u32, len: u32| u64::from(at) + u64::from(len) > u64::from(MAX_SIDE);
        if w == 0 || h == 0 || past(x, w) || past(y, h) {
            return Err(format!(
                "line {at}: a {w}x{h} box at {x},{y} is out of bounds"
            ));
        }
        if boxes.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            return Err(format!("line {at}: {name} is listed twice"));
        }
        if boxes.len() == MAX_BOXES {
            return Err(format!("more than {MAX_BOXES} boxes"));
        }
        boxes.push((
            name.to_string(),
            AtlasBox {
                frame,
                rect: WRect {
                    left: x as i32,
                    right: (x + w) as i32,
                    top: y as i32,
                    bottom: (y + h) as i32,
                },
            },
        ));
    }
    if boxes.is_empty() {
        return Err("the table lists no icon".to_string());
    }
    Ok(Table { frames, boxes })
}

/// A `hud.txt` kill-feed name as the table may hold it: `d_`, then up to
/// what a 24-byte `m_rgszSpriteNames` entry holds, plain ASCII.
fn is_icon_name(name: &str) -> bool {
    name.len() > 2
        && name.len() <= SPRITE_NAME_LEN
        && name.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("d_"))
        && name.bytes().all(|b| b.is_ascii_graphic())
}

fn read_i32(bytes: &[u8], at: usize) -> Option<i32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Checks a `.spr` the way the engine will read it, before the engine reads
/// it: `IDSP` version 2, alpha-test (the format the HD path gives soft
/// edges), a 256-colour palette, 1..=[`ATLAS_MAX_FRAMES`] single frames whose
/// pixels lie inside the file.
pub(super) fn parse_sprite(bytes: &[u8]) -> Result<SpriteInfo, String> {
    if bytes.get(..4) != Some(b"IDSP") {
        return Err("not a Half-Life sprite (no IDSP)".to_string());
    }
    let field = |at: usize| read_i32(bytes, at).ok_or("the header is cut short");
    let version = field(4)?;
    if version != 2 {
        return Err(format!("sprite version {version}, expected 2"));
    }
    let format = field(12)?;
    if format != 3 {
        return Err(format!(
            "texture format {format}, expected 3 (alpha test, as the game's weapon sheets)"
        ));
    }
    let count = field(0x1c)?;
    if !(1..=ATLAS_MAX_FRAMES as i32).contains(&count) {
        return Err(format!("{count} frames, expected 1..={ATLAS_MAX_FRAMES}"));
    }
    let colours = bytes
        .get(0x28..0x2a)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .ok_or("the header is cut short")?;
    if colours != 256 {
        return Err(format!("{colours} palette colours, expected 256"));
    }
    let mut at = 0x2a + 256 * 3;
    let mut frames = Vec::new();
    for n in 0..count {
        let kind = field(at)?;
        if kind != 0 {
            return Err(format!("frame {n} is a group, expected single frames"));
        }
        let (w, h) = (field(at + 12)?, field(at + 16)?);
        if !(1..=MAX_SIDE as i32).contains(&w) || !(1..=MAX_SIDE as i32).contains(&h) {
            return Err(format!("frame {n} is {w}x{h}"));
        }
        at += 20;
        let end = at + (w as usize) * (h as usize);
        if end > bytes.len() {
            return Err(format!("frame {n}'s pixels run past the end of the file"));
        }
        frames.push((w as u32, h as u32));
        at = end;
    }
    Ok(SpriteInfo { frames })
}

/// Whether every box of `table` lies inside its frame of `sprite`, and the
/// two agree on the frame count.
pub(super) fn check_fit(table: &Table, sprite: &SpriteInfo) -> Result<(), String> {
    if sprite.frames.len() != table.frames as usize {
        return Err(format!(
            "the table says {}, the sprite has {}",
            counted(table.frames, "frame", "frames"),
            sprite.frames.len()
        ));
    }
    for (name, b) in &table.boxes {
        let (w, h) = sprite.frames[b.frame as usize];
        if b.rect.right > w as i32 || b.rect.bottom > h as i32 {
            return Err(format!(
                "{name}'s box runs past frame {}'s {w}x{h}",
                b.frame
            ));
        }
    }
    Ok(())
}

/// The atlases `layout even` may draw for style `style`, most wanted
/// first: the overrides one, the style's own (a style name the engine can't
/// name a sprite after has none), then the shared one (#2086).
pub(super) fn sprite_names(style: &str) -> Vec<String> {
    let mut names = vec![format!("{ATLAS_NAME}_{OVERRIDES}")];
    let own = !style.is_empty()
        && style.len() <= OWN_STYLE_MAX
        && !style.eq_ignore_ascii_case(OVERRIDES)
        && style
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if own {
        names.push(format!("{ATLAS_NAME}_{style}"));
    }
    names.push(ATLAS_NAME.to_string());
    names
}

/// The [`files_key`] the engine was first handed for sprite `name` this
/// session, from [`UPLOADED`]'s list; 0 for none yet.
pub(super) fn first_key(uploaded: &[(String, u64)], name: &str) -> u64 {
    uploaded
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map_or(0, |(_, k)| *k)
}

/// What a load read, as [`UPLOADED`] keeps it: FNV-1a 64 over the sprite's
/// bytes, then the table's, never 0.
pub(super) fn files_key(sprite: &[u8], table: &[u8]) -> u64 {
    let mut h = analysis::fnv1a::Fnv1a::new();
    h.update(sprite);
    h.update(table);
    h.finish().max(1)
}

/// Whether files read now (`now`) may be laid out over the upload the engine
/// kept from the files it was first handed (`first`, 0 for none yet).
pub(super) fn check_unchanged(first: u64, now: u64) -> Result<(), String> {
    if first == 0 || first == now {
        return Ok(());
    }
    Err("the atlas changed on disk since the game first loaded it, and the engine keeps that first one: restart the game".to_string())
}

/// The palette and each frame's pixels of a sprite [`parse_sprite`] accepted
/// as `info`: what `texture_hires` keys each frame's HD file by.
pub(super) fn frame_pixels<'a>(bytes: &'a [u8], info: &SpriteInfo) -> (&'a [u8], Vec<&'a [u8]>) {
    let palette = bytes.get(0x2a..0x2a + 256 * 3).unwrap_or_default();
    let mut at = 0x2a + 256 * 3;
    let mut pixels = Vec::with_capacity(info.frames.len());
    for &(w, h) in &info.frames {
        let start = at + 20;
        let end = start + (w as usize) * (h as usize);
        pixels.push(bytes.get(start..end).unwrap_or_default());
        at = end;
    }
    (palette, pixels)
}

/// One of [`sprite_names`]' atlases as a load found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub name: String,
    /// Its sprite is on disk.
    pub on_disk: bool,
    /// Every frame of its sprite has its HD file as this session sees the
    /// sprite folders (indexed once per style per session).
    pub hd_frames: bool,
}

/// Which of `found` (in [`sprite_names`]' order) to load, and the ones passed
/// over before it: the first on disk that the engine was handed already this
/// session (its frames stay as they first went up, so it keeps its place) or
/// whose frames all have their HD files. An atlas without them would go up
/// stock and stay so until the game exits, where the next one would draw:
/// built while the game was open, or its frames deleted (#2086). When none
/// has them, the first on disk, which then waits for HD files. `None`: no
/// atlas on disk.
pub(super) fn choose(found: &[Found], uploaded: &[(String, u64)]) -> Option<(usize, Vec<usize>)> {
    let mut passed = Vec::new();
    for (i, f) in found.iter().enumerate().filter(|(_, f)| f.on_disk) {
        if f.hd_frames || first_key(uploaded, &f.name) != 0 {
            return Some((i, passed));
        }
        passed.push(i);
    }
    passed.first().map(|&i| (i, Vec::new()))
}

/// The hook log's line for an atlas [`choose`] passed over: both causes,
/// each with its cure (#2093's round 3).
pub(super) fn passed_over_text(passed: &str, taken: &str) -> String {
    format!(
        "{passed} has no HD frames this session, using {taken} (built while the game was open: restart the game, \
         or switch ds_hd_style away and back; its frames deleted: build or freeze it again)"
    )
}

/// The passed-over atlas Studio is told of, from a load's passed-over
/// names: the first one and its [`crate::hud_sprite_edges::atlas_key`], or
/// `(0, "")` when none, as a load that finds no atlas stores too (#2093's
/// round 4).
pub(super) fn passed_state(passed: &[&str]) -> (u32, String) {
    match passed.first() {
        Some(name) => (crate::hud_sprite_edges::atlas_key(name), name.to_string()),
        None => (0, String::new()),
    }
}

/// The shared atlas's path, as the engine is given it.
pub(super) const SHARED_PATH: &str = "sprites/dodstudio_killfeed.spr";

/// Whether the even feed's icons are hidden by a `ds_map_hide_asset` rule
/// (`hidden`): one naming the atlas drawn (`loaded`) or the shared one's
/// path, so a saved rule for the shared path hides the even feed whatever
/// atlas draws it (#2086).
pub(super) fn atlas_hidden(loaded: &str, hidden: impl Fn(&str) -> bool) -> bool {
    hidden(loaded) || (!loaded.eq_ignore_ascii_case(SHARED_PATH) && hidden(SHARED_PATH))
}

/// The name in one `m_rgszSpriteNames` entry: up to its first NUL, or all
/// [`SPRITE_NAME_LEN`] bytes when `strncpy` left none.
fn entry_name(entry: &[u8]) -> &[u8] {
    let end = entry.iter().position(|&b| b == 0).unwrap_or(entry.len());
    &entry[..end]
}

/// Each sprite index's box: `names` is `count` [`SPRITE_NAME_LEN`]-byte
/// entries, as `CHud` holds them; an index whose name the table lists gets
/// that box (case aside, as `GetSpriteIndex` compares), every other `None`.
pub(super) fn boxes_by_index(names: &[u8], count: usize, table: &Table) -> Vec<Option<AtlasBox>> {
    (0..count)
        .map(|i| {
            let entry = names.get(i * SPRITE_NAME_LEN..(i + 1) * SPRITE_NAME_LEN)?;
            let name = entry_name(entry);
            table
                .boxes
                .iter()
                .find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name))
                .map(|(_, b)| *b)
        })
        .collect()
}

/// The rect `scale`'s copy holds for a line drawn from `b` at scale `s`: the
/// box's size scaled, its corner the box's, `after` px wider on the right
/// for the victim's side of the gap. The line layout reads only the size
/// (the icon's advance, so the victim's name moves right by `after`); the
/// draw reads the box itself from [`box_for`].
pub(super) fn line_rect(b: AtlasBox, s: f32, after: i32) -> WRect {
    let mut r = super::scale::scale_rect(b.rect, s);
    r.right += after.max(0);
    r
}

/// The space `Draw` leaves between the killer's name and the icon
/// (`add eax, 5` after the name's draw, `client+0x2b092`); it leaves none
/// between the icon and the victim's name.
pub(super) const GAME_GAP_BEFORE: i32 = 5;
/// The `gap` range, in screen pixels.
pub(super) const MAX_GAP: i32 = 64;
/// `gap default`.
const GAP_DEFAULT: i32 = -1;
/// The gap asked for, in screen px; [`GAP_DEFAULT`] for the game's spacing.
static GAP: AtomicI32 = AtomicI32::new(GAP_DEFAULT);

/// What the line adds to the game's spacing for `gap` (`None`: the game's):
/// (after the killer's name, after the icon), in screen px. `outline` is how
/// far the names' outline reaches past their text, and `shadow` how far a
/// drop shadow reaches right of it (the killer's side only: the victim's
/// shadow falls away from the icon); the gap is counted from those.
pub(super) fn gap_extras(gap: Option<i32>, outline: i32, shadow: i32) -> (i32, i32) {
    match gap {
        None => (0, 0),
        Some(g) => {
            let edge = g + outline.max(0);
            (edge + shadow.max(0) - GAME_GAP_BEFORE, edge)
        }
    }
}

/// The gap in force, `None` for the game's spacing.
fn gap() -> Option<i32> {
    Some(GAP.load(Ordering::Relaxed)).filter(|&g| g >= 0)
}

/// [`gap_extras`] for the gap and outline in force.
pub(super) fn extras() -> (i32, i32) {
    gap_extras(
        gap(),
        super::backdrop::outline().0,
        super::font::shadow_px(),
    )
}

/// The argument after `gap`: `0..=MAX_GAP` px, or `default` (`None`).
pub(super) fn parse_gap(rest: &[String]) -> Result<Option<i32>, String> {
    let [arg] = rest else {
        return Err(format!("expected 0..={MAX_GAP} (px) or default"));
    };
    if arg.eq_ignore_ascii_case("default") {
        return Ok(None);
    }
    match arg.parse::<i32>() {
        Ok(g) if (0..=MAX_GAP).contains(&g) => Ok(Some(g)),
        _ => Err(format!("expected 0..={MAX_GAP} (px) or default, got {arg}")),
    }
}

/// Makes `gap` the gap. The reply is what the console prints.
pub(super) fn set_gap(gap: Option<i32>) -> String {
    GAP.store(gap.unwrap_or(GAP_DEFAULT), Ordering::Relaxed);
    super::scale::refresh();
    let applies = if WANT_EVEN.load(Ordering::Relaxed) {
        ""
    } else {
        " (it applies with layout even)"
    };
    format!("{}{applies}", describe_gap())
}

/// What `status` says about the gap.
pub(super) fn describe_gap() -> String {
    match gap() {
        None => {
            format!("gap = default (the game's: {GAME_GAP_BEFORE} px before the icon, none after)")
        }
        Some(g) => format!("gap = {g} px each side of the icon"),
    }
}

/// Why the even layout isn't drawing, as `status` says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Wait {
    /// Drawing (or `layout default`).
    None = 0,
    /// The files are missing or bad: [`LOAD_ERROR`] says which.
    Files = 1,
    /// `ds_hd_enabled 0`.
    HdOff = 2,
    /// A frame went up without its HD file.
    NoHd = 3,
    /// No sprite index matched a table name, or the names aren't readable.
    NoNames = 4,
    /// The kill feed's draw isn't redirected (`scale` not installed) or the
    /// `SPR_*` hooks are missing.
    NoHooks = 5,
    /// More atlases went up this session than `hud_sprite_edges` notes HD
    /// frames for, so this one's can't be told.
    Slots = 6,
}

impl Wait {
    fn from_u8(v: u8) -> Wait {
        match v {
            1 => Wait::Files,
            2 => Wait::HdOff,
            3 => Wait::NoHd,
            4 => Wait::NoNames,
            5 => Wait::NoHooks,
            6 => Wait::Slots,
            _ => Wait::None,
        }
    }

    /// The reason's word on the events pipe (`layout_report`, #1339).
    fn code(self) -> &'static str {
        match self {
            Wait::None => "",
            Wait::Files => "files",
            Wait::HdOff => "hd_off",
            Wait::NoHd => "no_hd",
            Wait::NoNames => "no_names",
            Wait::NoHooks => "no_hooks",
            Wait::Slots => "slots",
        }
    }
}

/// The layout's state as `layout_report` follows it.
fn report_state(want_even: bool, wait: Wait) -> u8 {
    match (want_even, wait) {
        (false, _) => super::layout_report::DEFAULT,
        (true, Wait::None) => super::layout_report::DRAWING,
        (true, wait) => super::layout_report::WAITING + wait as u8,
    }
}

/// Tells Studio the state once it settles (`layout_report`), with a level
/// loaded: the engine names one, on either build. At the menu before the
/// first demo the layout can't draw at all, which is no news.
fn report_to_studio(state: u8) {
    let level = || crate::map_text::level_name().is_some();
    super::layout_report::follow(
        state,
        // A load that passes another atlas over is news even when it takes
        // the same one as before (#2093's round 3).
        LOADED_KEY.load(Ordering::Relaxed) ^ PASSED_KEY.load(Ordering::Relaxed),
        level,
        || {
            let wait = Wait::from_u8(WAIT.load(Ordering::Relaxed));
            (wait.code(), why_waiting())
        },
        || {
            let passed = LAST_PASSED.read().map(|p| p.clone()).unwrap_or_default();
            (atlas_name(), passed)
        },
    );
}

/// The layout asked for: 1 for `even`.
static WANT_EVEN: AtomicBool = AtomicBool::new(false);
/// Whether the even layout draws this frame. Written by [`poll`] and the
/// command, read per icon; all on the engine's thread.
static READY: AtomicBool = AtomicBool::new(false);
/// Why not, while [`WANT_EVEN`] and not [`READY`].
static WAIT: AtomicU8 = AtomicU8::new(0);
/// Moves whenever the boxes by index change, so `scale` rebuilds its copy;
/// [`key`] is 0 while not ready.
static MAP_GENERATION: AtomicU32 = AtomicU32::new(0);
/// The atlas's handle and the `hud_sprites::hud_generation` it was loaded
/// in (`u32::MAX`: never).
static HANDLE: AtomicI32 = AtomicI32::new(0);
static LOADED_IN: AtomicU32 = AtomicU32::new(u32::MAX);
/// The loaded sprite's frame count.
static FRAMES: AtomicU32 = AtomicU32::new(0);
/// The boxes by sprite index, a leaked `[Option<AtlasBox>]`, and what it was
/// made from: the names array and its count (0 before).
static MAP: AtomicUsize = AtomicUsize::new(0);
static MAP_LEN: AtomicUsize = AtomicUsize::new(0);
static MAP_NAMES: AtomicUsize = AtomicUsize::new(0);
static MAP_TABLE: AtomicU32 = AtomicU32::new(0);
/// How many indices got a box, for `status`.
static MATCHED: AtomicUsize = AtomicUsize::new(0);
/// The butt stroke's variants (#1088): the sprite index of `d_garandbutt`
/// (`usize::MAX`: none) and a leaked `[AtlasBox; VARIANTS]` in
/// [`super::butt::VARIANT_NAMES`]' order (0: the table has no full set).
static BUTT_INDEX: AtomicUsize = AtomicUsize::new(usize::MAX);
static BUTT_BOXES: AtomicUsize = AtomicUsize::new(0);
/// The table loaded with the atlas, and a count that moves at each load.
/// Read and written at a load or a names change, never per frame.
static TABLE: RwLock<Option<Table>> = RwLock::new(None);
static TABLE_LOADS: AtomicU32 = AtomicU32::new(0);
/// What went wrong at the last load, for `status`.
static LOAD_ERROR: RwLock<String> = RwLock::new(String::new());
/// Per sprite name, [`files_key`] of the sprite and table the engine was
/// first handed this session. The engine keeps a sprite's first upload, HD
/// frames included, until it exits, so files rebuilt since would lay the
/// old pixels out by the new boxes: a load that finds other files is
/// refused. Read and written at a load only.
static UPLOADED: RwLock<Vec<(String, u64)>> = RwLock::new(Vec::new());
/// The atlas's path as the engine was given it (or, after a failed load,
/// the one tried), a leaked `String`; null before the first load or when no
/// atlas was found ([`sprite_path`] then gives [`SHARED_PATH`]). Read per
/// icon drawn.
static SPRITE: AtomicPtr<String> = AtomicPtr::new(std::ptr::null_mut());
/// The paths leaked for [`SPRITE`], so a path loaded again reuses its own.
static SPRITE_PATHS: RwLock<Vec<&'static String>> = RwLock::new(Vec::new());
/// The loaded atlas's [`crate::hud_sprite_edges::atlas_key`], for
/// [`waiting`]'s HD check.
static LOADED_KEY: AtomicU32 = AtomicU32::new(0);
/// `texture_hires::style_generation` when the style was last checked
/// (`u32::MAX`: never), and the style the atlas was last loaded for.
static STYLE_SEEN: AtomicU32 = AtomicU32::new(u32::MAX);
static LOADED_FOR: RwLock<String> = RwLock::new(String::new());
/// The atlas names [`choose`] passed over this session and said so in the
/// hook log: said once per name. Read and written at a load only.
static PASSED_OVER: RwLock<Vec<String>> = RwLock::new(Vec::new());
/// The atlas the last load passed over (empty: none), for Studio's
/// `KILLFEED_LAYOUT` line, and its [`crate::hud_sprite_edges::atlas_key`]
/// (0: none), so a load that passes one over is sent again. Written at a
/// load, read at a send; both on the engine's thread.
static LAST_PASSED: RwLock<String> = RwLock::new(String::new());
static PASSED_KEY: AtomicU32 = AtomicU32::new(0);

/// Whether the even layout draws this frame.
pub(super) fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

/// What `scale` keys its copy on: 0 while the even layout isn't drawing,
/// else a number that moves with the boxes.
pub(super) fn key() -> u32 {
    if ready() {
        MAP_GENERATION.load(Ordering::Relaxed) | 1
    } else {
        0
    }
}

/// The box sprite index `index` draws from while the even layout draws.
pub(super) fn box_for(index: usize) -> Option<AtlasBox> {
    if !ready() {
        return None;
    }
    let (ptr, len) = (MAP.load(Ordering::Acquire), MAP_LEN.load(Ordering::Acquire));
    if ptr == 0 || index >= len {
        return None;
    }
    // Safety: a leaked `[Option<AtlasBox>; len]`, never freed.
    unsafe { *(ptr as *const Option<AtlasBox>).add(index) }
}

/// The box the line `Draw` is drawing takes its icon from: sprite index
/// `index`'s, or for a butt stroke the variant [`super::butt`] noted for the
/// line at `slot_offset` (the line-start stub's `edi`). Every variant has
/// the same size as `d_garandbutt`'s box (checked at load), so the line the
/// game laid out fits whichever is drawn.
pub(super) fn line_box(index: usize, slot_offset: i32) -> Option<AtlasBox> {
    let own = box_for(index)?;
    let boxes = BUTT_BOXES.load(Ordering::Acquire);
    if index != BUTT_INDEX.load(Ordering::Relaxed) || boxes == 0 {
        return Some(own);
    }
    #[cfg(target_arch = "x86")]
    if let Some(v) = super::butt::line_variant(slot_offset) {
        // Safety: a leaked `[AtlasBox; VARIANTS]`, never freed; `v` is
        // kept below VARIANTS.
        return Some(unsafe { *(boxes as *const AtlasBox).add(v.min(super::butt::VARIANTS - 1)) });
    }
    let _ = slot_offset;
    Some(own)
}

/// The butt stroke's variant boxes, in [`super::butt::VARIANT_NAMES`]'
/// order, when the table has them all in one size; else `None`, and every
/// butt stroke draws `d_garandbutt`'s own box. An atlas built before the
/// British heads (#1089) lacks those two: their lines draw the US head, as
/// before.
pub(super) fn butt_boxes(table: &Table) -> Option<[AtlasBox; super::butt::VARIANTS]> {
    use super::butt::{Head, VARIANT_NAMES, variant_index};
    let find = |name: &str| {
        table
            .boxes
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, b)| *b)
    };
    let mut boxes = [find(VARIANT_NAMES[0].0)?; super::butt::VARIANTS];
    for (slot, &(name, rifle, head)) in boxes.iter_mut().zip(VARIANT_NAMES.iter()) {
        *slot = match (find(name), head) {
            (Some(b), _) => b,
            (None, Head::British) => find(VARIANT_NAMES[variant_index(rifle, Head::Us)].0)?,
            (None, _) => return None,
        };
    }
    let size = |b: &AtlasBox| (b.rect.right - b.rect.left, b.rect.bottom - b.rect.top);
    boxes
        .iter()
        .all(|b| size(b) == size(&boxes[0]))
        .then_some(boxes)
}

/// The sprite index whose `m_rgszSpriteNames` entry is `name`, as
/// [`boxes_by_index`] reads the entries.
pub(super) fn index_of(names: &[u8], count: usize, name: &str) -> Option<usize> {
    (0..count).find(|&i| {
        names
            .get(i * SPRITE_NAME_LEN..(i + 1) * SPRITE_NAME_LEN)
            .is_some_and(|e| entry_name(e).eq_ignore_ascii_case(name.as_bytes()))
    })
}

/// Whether `layout even` is asked for, drawing or not yet: the `DeathMsg`
/// handler then notes butt strokes for [`line_box`].
pub(super) fn wanted() -> bool {
    WANT_EVEN.load(Ordering::Relaxed)
}

/// The atlas's handle, while the even layout draws.
pub(super) fn handle() -> i32 {
    HANDLE.load(Ordering::Relaxed)
}

/// The loaded atlas's path as the engine is given it, for the draw and
/// `ds_map_hide_asset`.
pub(super) fn sprite_path() -> &'static str {
    let p = SPRITE.load(Ordering::Acquire);
    if p.is_null() {
        return SHARED_PATH;
    }
    // Safety: a leaked `String`, never freed or changed.
    unsafe { (*p).as_str() }
}

/// The atlas the last load drew or tried, as a sprite name
/// (`dodstudio_killfeed_ultrasharp`); empty when none was found.
fn atlas_name() -> String {
    if SPRITE.load(Ordering::Acquire).is_null() {
        return String::new();
    }
    let path = sprite_path();
    path.strip_prefix("sprites/")
        .and_then(|p| p.strip_suffix(".spr"))
        .unwrap_or(path)
        .to_string()
}

/// [`SPRITE`] set to `path`, leaking it once per distinct path.
#[cfg(target_arch = "x86")]
fn set_sprite_path(path: &str) {
    let found = SPRITE_PATHS
        .read()
        .ok()
        .and_then(|v| v.iter().find(|p| p.as_str() == path).copied());
    let leaked: &'static String = found.unwrap_or_else(|| {
        let p: &'static String = Box::leak(Box::new(path.to_string()));
        if let Ok(mut v) = SPRITE_PATHS.write() {
            v.push(p);
        }
        p
    });
    SPRITE.store(leaked as *const String as *mut String, Ordering::Release);
}

/// What `status` says about the layout.
pub(super) fn describe() -> String {
    if !WANT_EVEN.load(Ordering::Relaxed) {
        return "layout = default".to_string();
    }
    if ready() {
        return format!(
            "layout = even ({} icons from {})",
            MATCHED.load(Ordering::Relaxed),
            sprite_path()
        );
    }
    format!(
        "layout = even, waiting: {} -- the game's layout until then",
        why_waiting()
    )
}

fn why_waiting() -> String {
    match Wait::from_u8(WAIT.load(Ordering::Relaxed)) {
        Wait::None => "not loaded yet".to_string(),
        Wait::Files => LOAD_ERROR
            .read()
            .map(|e| e.clone())
            .unwrap_or_else(|_| "the atlas didn't load".to_string()),
        Wait::HdOff => "HD is off (ds_hd_enabled 0)".to_string(),
        Wait::NoHd => format!(
            "the atlas ({}) went up without its HD files: none for this ds_hd_style in dodstudio_hd\\sprites (run killfeed_icons.py --even), or HD was off when it first loaded (restart the game)",
            sprite_path()
        ),
        Wait::NoNames => {
            "no kill-feed icon of the game's hud.txt is in the atlas's table".to_string()
        }
        Wait::NoHooks => "the kill feed's icon draw isn't hooked".to_string(),
        Wait::Slots => format!(
            "more kill-feed atlases went up this session than the hook keeps track of, so {}'s HD frames can't be told: restart the game",
            sprite_path()
        ),
    }
}

/// Makes `layout` the layout. The reply is what the console prints.
pub(super) fn apply(layout: Layout) -> Result<String, String> {
    match layout {
        Layout::Default => {
            WANT_EVEN.store(false, Ordering::Relaxed);
            READY.store(false, Ordering::Relaxed);
            WAIT.store(Wait::None as u8, Ordering::Relaxed);
            super::scale::refresh();
            Ok("layout = default, the game's own boxes and spacing".to_string())
        }
        Layout::Even => even_on(),
    }
}

/// `layout even`: the kill feed's operands and text calls ours (so a line
/// steps by the box and the names centre on it at scale 1 with no font
/// too), then the atlas loaded and followed.
#[cfg(target_arch = "x86")]
fn even_on() -> Result<String, String> {
    super::scale::ensure_installed().map_err(|why| format!("cannot lay the feed out: {why}"))?;
    super::font::ensure_installed().map_err(|why| format!("cannot centre the names: {why}"))?;
    WANT_EVEN.store(true, Ordering::Relaxed);
    // Typed again: the files are read again too, so a fixed table or a
    // first-time build counts. A rebuild of an atlas the engine already
    // uploaded is refused there (`UPLOADED`).
    LOADED_IN.store(u32::MAX, Ordering::Relaxed);
    poll();
    super::scale::refresh();
    Ok(if ready() {
        format!(
            "layout = even: every kill-feed icon in a box of one height ({} icons), from the next frame. `layout default` puts the game's back.",
            MATCHED.load(Ordering::Relaxed)
        )
    } else {
        format!(
            "layout = even, but the game's layout shows until this is fixed: {}",
            why_waiting()
        )
    })
}

#[cfg(not(target_arch = "x86"))]
fn even_on() -> Result<String, String> {
    Err("only in the 32-bit game".to_string())
}

/// Follows what the even layout needs, every frame from `deathmsg::poll`,
/// before `scale` syncs its copy. One load per level load at most; a frame
/// with nothing changed costs a few atomics.
pub(super) fn poll() {
    if !WANT_EVEN.load(Ordering::Relaxed) {
        READY.store(false, Ordering::Relaxed);
        report_to_studio(report_state(false, Wait::None));
        return;
    }
    #[cfg(target_arch = "x86")]
    {
        let generation = crate::hud_sprites::hud_generation();
        if LOADED_IN.load(Ordering::Relaxed) != generation || style_changed() {
            LOADED_IN.store(generation, Ordering::Relaxed);
            load();
        }
        map_indices();
    }
    let wait = waiting();
    WAIT.store(wait as u8, Ordering::Relaxed);
    READY.store(wait == Wait::None, Ordering::Relaxed);
    report_to_studio(report_state(true, wait));
}

/// What still keeps the even layout from drawing, cheapest checks first.
fn waiting() -> Wait {
    if HANDLE.load(Ordering::Relaxed) == 0 {
        return Wait::Files;
    }
    if !crate::texture_hires::enabled() {
        return Wait::HdOff;
    }
    let key = LOADED_KEY.load(Ordering::Relaxed);
    if !crate::hud_sprite_edges::atlas_all_soft(key, FRAMES.load(Ordering::Relaxed)) {
        return if crate::hud_sprite_edges::atlas_untracked(key) {
            Wait::Slots
        } else {
            Wait::NoHd
        };
    }
    if !crate::hud_sprites::installed() || !super::scale::installed() {
        return Wait::NoHooks;
    }
    if MATCHED.load(Ordering::Relaxed) == 0 {
        return Wait::NoNames;
    }
    Wait::None
}

#[cfg(target_arch = "x86")]
fn report(message: &str) {
    unsafe { crate::debug::report(&format!("deathmsg layout: {message}")) };
}

/// Whether the style in force changed since the atlas was loaded for it: a
/// generation read per frame, the style itself only when that moved.
#[cfg(target_arch = "x86")]
fn style_changed() -> bool {
    let generation = crate::texture_hires::style_generation();
    if STYLE_SEEN.swap(generation, Ordering::Relaxed) == generation {
        return false;
    }
    let style = crate::texture_hires::style_in_force();
    LOADED_FOR
        .read()
        .is_ok_and(|s| !s.is_empty() && *s != style)
}

/// Where the engine finds an atlas: the `-addons` folder's `sprites` first
/// when the game runs with it, then the game folder's.
#[cfg(target_arch = "x86")]
fn atlas_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if crate::texture_hires::addons_on() {
        dirs.push(
            crate::game_folder::game_root()
                .join(crate::game_folder::addon_name())
                .join("sprites"),
        );
    }
    dirs.push(crate::game_folder::mod_dir().join("sprites"));
    dirs
}

/// Each of [`sprite_names`] for `style` as found on disk: its sprite's file
/// (the first of [`atlas_dirs`] holding it) and whether every frame of it has
/// its HD file as this session sees the folders.
#[cfg(target_arch = "x86")]
fn find(names: &[String], dirs: &[std::path::PathBuf]) -> Vec<(Found, Option<std::path::PathBuf>)> {
    names
        .iter()
        .map(|n| {
            let spr = dirs
                .iter()
                .map(|d| d.join(format!("{n}.spr")))
                .find(|p| p.is_file());
            let found = Found {
                name: n.clone(),
                on_disk: spr.is_some(),
                hd_frames: spr.as_deref().is_some_and(|p| hd_frames_listed(p, n)),
            };
            (found, spr)
        })
        .collect()
}

/// Whether every frame of the sprite at `spr`, uploaded as `name`, has its
/// HD file in the sprite folders this session indexed
/// (`texture_hires::sprite_frame_listed`). An unreadable sprite has none.
#[cfg(target_arch = "x86")]
fn hd_frames_listed(spr: &std::path::Path, name: &str) -> bool {
    let Ok(bytes) = read_capped(spr, MAX_SPRITE_BYTES) else {
        return false;
    };
    let Ok(info) = parse_sprite(&bytes) else {
        return false;
    };
    let (palette, pixels) = frame_pixels(&bytes, &info);
    pixels
        .iter()
        .enumerate()
        .all(|(n, px)| crate::texture_hires::sprite_frame_listed(name, n, px, palette))
}

/// What `status` says when no atlas for `style` is on disk.
#[cfg(target_arch = "x86")]
fn no_atlas(style: &str, names: &[String], dirs: &[std::path::PathBuf]) -> String {
    format!(
        "no kill-feed atlas for the {style} HD style (sprites\\{}) in {} (build it with killfeed_icons.py --even)",
        names
            .iter()
            .map(|n| format!("{n}.spr"))
            .collect::<Vec<_>>()
            .join(", "),
        dirs.iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(" or ")
    )
}

/// Says once per atlas name per session that `passed` was passed over for
/// `taken`: its frames have no HD files this session (built while the game
/// was open, or deleted), so it would go up stock and stay so.
#[cfg(target_arch = "x86")]
fn note_passed_over(passed: &str, taken: &str) {
    let new = PASSED_OVER.write().is_ok_and(|mut v| {
        let new = !v.iter().any(|n| n.eq_ignore_ascii_case(passed));
        if new {
            v.push(passed.to_string());
        }
        new
    });
    if new {
        report(&passed_over_text(passed, taken));
    }
}

/// Reads a file of at most `max` bytes.
#[cfg(target_arch = "x86")]
fn read_capped(path: &std::path::Path, max: u64) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if len > max {
        return Err(format!(
            "{} is {len} bytes, more than {max}",
            path.display()
        ));
    }
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What a load handed the engine.
#[cfg(target_arch = "x86")]
struct Loaded {
    handle: i32,
    table: Table,
    frames: u32,
    style: String,
    name: String,
}

/// Picks the atlas for the style in force ([`choose`]) and hands it to the
/// engine ([`hand_over`]).
#[cfg(target_arch = "x86")]
fn pick_and_load() -> Result<Loaded, String> {
    if !crate::hud_sprites::installed() {
        return Err("the HUD's sprite hooks aren't in".to_string());
    }
    let style = crate::texture_hires::style_in_force();
    if let Ok(mut s) = LOADED_FOR.write() {
        *s = style.clone();
    }
    let names = sprite_names(&style);
    let dirs = atlas_dirs();
    let found = find(&names, &dirs);
    let only: Vec<Found> = found.iter().map(|(f, _)| f.clone()).collect();
    let uploaded = UPLOADED.read().map(|u| u.clone()).unwrap_or_default();
    let Some((at, passed)) = choose(&only, &uploaded) else {
        SPRITE.store(std::ptr::null_mut(), Ordering::Release);
        LOADED_KEY.store(0, Ordering::Relaxed);
        store_passed(passed_state(&[]));
        return Err(no_atlas(&style, &names, &dirs));
    };
    let name = only[at].name.clone();
    for &i in &passed {
        note_passed_over(&only[i].name, &name);
    }
    let passed_names: Vec<&str> = passed.iter().map(|&i| only[i].name.as_str()).collect();
    store_passed(passed_state(&passed_names));
    let path = format!("sprites/{name}.spr");
    // Named before the files are read, so a `waiting` report says which
    // atlas it tried.
    set_sprite_path(&path);
    LOADED_KEY.store(crate::hud_sprite_edges::atlas_key(&name), Ordering::Relaxed);
    let spr = found[at].1.clone().ok_or("the atlas went missing")?;
    let (handle, table, frames) = hand_over(&spr, &name, &path)?;
    Ok(Loaded {
        handle,
        table,
        frames,
        style,
        name,
    })
}

/// Keeps a load's [`passed_state`] for the next send to Studio.
fn store_passed((key, name): (u32, String)) {
    PASSED_KEY.store(key, Ordering::Relaxed);
    if let Ok(mut p) = LAST_PASSED.write() {
        *p = name;
    }
}

/// Reads and checks the sprite at `spr` and its table, refuses files other
/// than the ones the engine was first handed under `name` this session, and
/// has the engine load `path`. (handle, table, frame count)
#[cfg(target_arch = "x86")]
fn hand_over(spr: &std::path::Path, name: &str, path: &str) -> Result<(i32, Table, u32), String> {
    let txt = spr.with_extension("txt");
    let spr_bytes = read_capped(spr, MAX_SPRITE_BYTES)?;
    let sprite = parse_sprite(&spr_bytes).map_err(|why| format!("{}: {why}", spr.display()))?;
    let bytes = read_capped(&txt, MAX_TABLE_BYTES)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{} is not text", txt.display()))?;
    let table = parse_table(text).map_err(|why| format!("{}: {why}", txt.display()))?;
    check_fit(&table, &sprite).map_err(|why| format!("{}: {why}", txt.display()))?;
    let key = files_key(&spr_bytes, &bytes);
    let first = UPLOADED.read().map_or(0, |u| first_key(&u, name));
    check_unchanged(first, key)?;
    let handle = crate::hud_sprites::load_sprite(path);
    if handle == 0 {
        return Err(format!("the engine did not load {path}"));
    }
    if first == 0
        && let Ok(mut u) = UPLOADED.write()
    {
        u.push((name.to_string(), key));
    }
    Ok((handle, table, sprite.frames.len() as u32))
}

/// Loads the atlas for the style in force. Clears the handle on any
/// failure, which keeps the game's layout.
#[cfg(target_arch = "x86")]
fn load() {
    HANDLE.store(0, Ordering::Relaxed);
    match pick_and_load() {
        Ok(Loaded {
            handle,
            table,
            frames,
            style,
            name,
        }) => {
            report(&format!(
                "sprites/{name}.spr loaded as handle {handle} for the {style} HD style: {} in {}",
                counted(table.boxes.len(), "box", "boxes"),
                counted(frames, "frame", "frames")
            ));
            if let Ok(mut t) = TABLE.write() {
                *t = Some(table);
            }
            TABLE_LOADS.fetch_add(1, Ordering::Relaxed);
            FRAMES.store(frames, Ordering::Relaxed);
            HANDLE.store(handle, Ordering::Relaxed);
            if let Ok(mut e) = LOAD_ERROR.write() {
                e.clear();
            }
        }
        Err(why) => {
            report(&format!("{why}; the game's layout stays"));
            if let Ok(mut e) = LOAD_ERROR.write() {
                *e = why;
            }
        }
    }
}

/// Rebuilds the boxes by index when the names array, its count or the table
/// changed since the last build.
#[cfg(target_arch = "x86")]
fn map_indices() {
    let Some((names, count)) = super::scale::sprite_names() else {
        return;
    };
    let table_loads = TABLE_LOADS.load(Ordering::Relaxed);
    if MAP_NAMES.load(Ordering::Relaxed) == names
        && MAP_LEN.load(Ordering::Relaxed) == count
        && MAP_TABLE.load(Ordering::Relaxed) == table_loads
        && MAP.load(Ordering::Relaxed) != 0
    {
        return;
    }
    let Ok(guard) = TABLE.read() else {
        return;
    };
    let Some(table) = guard.as_ref() else {
        return;
    };
    let span = count * SPRITE_NAME_LEN;
    if names == 0 || count == 0 || !crate::crash::readable(names, span) {
        return;
    }
    // Safety: `CHud`'s `new[24 * m_iSpriteCount]` names array, checked
    // readable over exactly that span.
    let bytes = unsafe { std::slice::from_raw_parts(names as *const u8, span) };
    let map = boxes_by_index(bytes, count, table);
    let matched = map.iter().flatten().count();
    let butt = butt_boxes(table);
    BUTT_INDEX.store(
        index_of(bytes, count, super::butt::VARIANT_NAMES[0].0).unwrap_or(usize::MAX),
        Ordering::Relaxed,
    );
    // Leaked like the map, at most once per level load.
    BUTT_BOXES.store(
        butt.map_or(0, |b| Box::leak(Box::new(b)).as_ptr() as usize),
        Ordering::Release,
    );
    let ptr = Box::leak(map.into_boxed_slice()).as_ptr() as usize;
    // The old map is leaked rather than freed: one per level load at most,
    // and nothing then reads freed memory.
    MAP.store(ptr, Ordering::Release);
    MAP_LEN.store(count, Ordering::Release);
    MAP_NAMES.store(names, Ordering::Relaxed);
    MAP_TABLE.store(table_loads, Ordering::Relaxed);
    MATCHED.store(matched, Ordering::Relaxed);
    MAP_GENERATION.fetch_add(2, Ordering::Relaxed);
    report(&format!(
        "{matched} of the HUD's {count} sprites draw from the atlas{}",
        if butt.is_some() {
            ", the butt stroke per line (rifle and head)"
        } else {
            ""
        }
    ));
}

#[cfg(test)]
#[path = "even_tests.rs"]
mod tests;
