// maps/map_wads.rs
// Does the game have every WAD file a map names? (#1592)
//
// A map's worldspawn `wad` key lists the texture WADs it was compiled with,
// `;`-separated, each either a bare name or the compiler's full path
// (`\half-life\dod\anjou2.wad`). The engine (`Mod_LoadTextures`, both
// `hw.dll` builds) opens them only when the map has a texture whose pixels
// are not in the BSP itself (a miptex with `offsets[0] == 0`), and only with
// `r_wadtextures 0`, the default. Then `TEX_InitFromWad` opens every WAD in
// the list, in turn, as `COM_FileBase(entry) + ".wad"` through the game's
// file system, and the first one it can't open is a Fatal Error ("WARNING:
// couldn't open anjou2.wad"). So a map whose textures are all embedded never
// needs its WADs (17 of the PRE install's maps list WADs nobody has and play),
// and a map with one outside texture needs every WAD it lists, even those it
// takes no texture from.
//
// The file system finds a bare name in the folders it searches: the game
// folder's `_addon` (Studio launches with `-addons`), the game folder, its
// `_downloads`, a `fallback_dir` its `liblist.gam` names, then `valve_addon`,
// `valve`, and the folder holding `hl.exe` (the `GAME`, `GAMEDOWNLOAD`,
// `GAME_FALLBACK`, `DEFAULTGAME` and `BASE` search paths). The `_hd`,
// `_lv` and language folders are left out: they are only searched with
// settings Studio doesn't rely on, so a WAD only there is called missing,
// and the fix puts a copy in `_addon`.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use dod::map_entities::{HEADER_SIZE, LUMP_ENTITIES, parse_entity_text};

use super::build_library::{find_build, library_dir};
use super::build_plan::{status_for_launch, users_slot_file};
use super::map_check::{MapReference, MapStatus, map_path, map_reference};
use crate::shared::paths::{game_folder, mod_dir};

/// The BSP lump holding the textures: a count, an offset per texture, then
/// each texture's 40-byte header (and its pixels, when embedded).
const LUMP_TEXTURES: usize = 2;
/// A miptex header: a 16-byte name, width, height, then four mip offsets.
const MIPTEX_HEADER_LEN: usize = 40;
const MIPTEX_FIRST_OFFSET_AT: usize = 24;
/// More textures than any map the engine loads holds; past it the lump is
/// not a texture lump at all.
const MAX_TEXTURES: usize = 4096;
/// `TEX_InitFromWad` skips these two names, which are the player's spray.
const SKIPPED_WADS: [&str; 2] = ["pldecal", "tempdecal"];

/// What a map file says about its WADs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MapWads {
    /// The files the engine opens, as `<name>.wad` in the map's spelling,
    /// each once.
    pub files: Vec<String>,
    /// Whether the engine opens them at all: the map has a texture whose
    /// pixels are not embedded.
    pub opened: bool,
}

/// The WAD file names the engine opens for a worldspawn `wad` value: each
/// `;`-separated entry's base name (no folders, no extension) plus `.wad`,
/// spray WADs left out, each name once whatever its case.
pub fn wad_file_names(wad_value: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    wad_value
        .split(';')
        .filter_map(|entry| {
            let file = entry.trim().rsplit(['\\', '/']).next()?;
            let base = match file.rfind('.') {
                Some(dot) => &file[..dot],
                None => file,
            };
            let skipped = SKIPPED_WADS.iter().any(|s| base.contains(s));
            (!base.is_empty() && !skipped).then(|| format!("{base}.wad"))
        })
        .filter(|name| seen.insert(name.to_ascii_lowercase()))
        .collect()
}

/// The worldspawn `wad` value in a map's entity text, `None` when it has none.
pub fn worldspawn_wad_value(entity_text: &str) -> Option<String> {
    let entities = parse_entity_text(entity_text).ok()?;
    let world = entities.iter().find(|e| e.classname() == "worldspawn")?;
    world.get("wad").map(str::to_string)
}

/// Whether any texture in a texture lump has its pixels outside the BSP.
/// `lump_start` is the lump's count and offsets; `header_at(offset)` reads
/// the 40-byte header at an offset into the lump, `None` past its end.
fn has_outside_texture(
    lump_start: &[u8],
    mut header_at: impl FnMut(usize) -> Option<[u8; MIPTEX_HEADER_LEN]>,
) -> bool {
    let count = read_i32(lump_start, 0).unwrap_or(0).max(0) as usize;
    (0..count.min(MAX_TEXTURES)).any(|i| {
        let Some(offset) = read_i32(lump_start, 4 + i * 4) else {
            return false;
        };
        // -1 marks an unused slot.
        let Ok(offset) = usize::try_from(offset) else {
            return false;
        };
        header_at(offset)
            .is_some_and(|h| read_i32(&h, MIPTEX_FIRST_OFFSET_AT).is_some_and(|first| first == 0))
    })
}

fn read_i32(bytes: &[u8], at: usize) -> Option<i32> {
    let b = bytes.get(at..at + 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// A map file's WADs, reading only its header, its entity lump and its
/// textures' headers: a map that embeds its textures can be tens of MB.
pub fn read_map_wads(map: &Path) -> Result<MapWads, String> {
    let label = |e: std::io::Error| crate::messages::map_wads::could_not_read(map.display(), e);
    let mut file = std::fs::File::open(map).map_err(label)?;
    let mut header = vec![0u8; HEADER_SIZE];
    file.read_exact(&mut header).map_err(label)?;
    let span = |index: usize| -> (u64, usize) {
        let offset = read_i32(&header, 4 + index * 8).unwrap_or(0).max(0) as u64;
        let length = read_i32(&header, 8 + index * 8).unwrap_or(0).max(0) as usize;
        (offset, length)
    };

    let (entities_at, entities_len) = span(LUMP_ENTITIES);
    let entities = read_at(&mut file, entities_at, entities_len).map_err(label)?;
    let text = dod::map_entities::text_up_to_nul(&entities);
    let files = worldspawn_wad_value(&text)
        .map(|v| wad_file_names(&v))
        .unwrap_or_default();
    if files.is_empty() {
        return Ok(MapWads::default());
    }

    let (textures_at, textures_len) = span(LUMP_TEXTURES);
    let start_len = textures_len.min(4 + MAX_TEXTURES * 4);
    let lump_start = read_at(&mut file, textures_at, start_len).map_err(label)?;
    let opened = has_outside_texture(&lump_start, |offset| {
        if offset + MIPTEX_HEADER_LEN > textures_len {
            return None;
        }
        let bytes = read_at(&mut file, textures_at + offset as u64, MIPTEX_HEADER_LEN).ok()?;
        bytes.try_into().ok()
    });
    Ok(MapWads { files, opened })
}

/// Up to `len` bytes at `offset`: fewer when the file ends first. `len` comes
/// from the file's own header, so memory is reserved only for what the file
/// can hold: a file that isn't a BSP can claim gigabytes (#1594 review).
fn read_at(file: &mut std::fs::File, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
    let size = file.metadata()?.len();
    let room = usize::try_from(size.saturating_sub(offset)).unwrap_or(usize::MAX);
    file.seek(SeekFrom::Start(offset))?;
    let mut out = Vec::with_capacity(len.min(room));
    file.take(len as u64).read_to_end(&mut out)?;
    Ok(out)
}

/// The folders the game's file system finds a bare file name in, for the
/// install whose `hl.exe` is in `game_root` started with `-game
/// <game_folder> -addons`, in the engine's order. Folders that don't exist
/// are listed too: they hold nothing.
pub fn wad_search_dirs(game_root: &Path, game_folder: &str) -> Vec<PathBuf> {
    let mut dirs = vec![
        game_root.join(format!("{game_folder}_addon")),
        game_root.join(game_folder),
        game_root.join(format!("{game_folder}_downloads")),
    ];
    if let Some(fallback) = liblist_fallback_dir(&game_root.join(game_folder)) {
        dirs.push(game_root.join(format!("{fallback}_addon")));
        dirs.push(game_root.join(&fallback));
    }
    dirs.push(game_root.join("valve_addon"));
    dirs.push(game_root.join("valve"));
    dirs.push(game_root.to_path_buf());
    dirs
}

/// The `fallback_dir` a game folder's `liblist.gam` names, when it names a
/// plain folder name.
fn liblist_fallback_dir(game_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(game_dir.join("liblist.gam")).ok()?;
    text.lines().find_map(|line| {
        let mut parts = line.split('"');
        let key = parts.next()?.trim();
        let value = parts.next()?.trim();
        let plain = !value.is_empty() && !value.contains(['\\', '/', '.', ':']);
        (key.eq_ignore_ascii_case("fallback_dir") && plain).then(|| value.to_string())
    })
}

/// The `.wad` files in `dirs`, lower-cased: the names a lookup compares
/// against, whatever case the map or the folder spells them in.
pub fn wads_in(dirs: &[PathBuf]) -> HashSet<String> {
    dirs.iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase())
        .filter(|name| name.ends_with(".wad"))
        .collect()
}

/// The WADs of `wads` the game stops on: none when it never opens them,
/// else each one `present` (from [`wads_in`]) lacks, in the map's order.
pub fn missing_wads(wads: &MapWads, present: &HashSet<String>) -> Vec<String> {
    if !wads.opened {
        return Vec::new();
    }
    wads.files
        .iter()
        .filter(|name| !present.contains(&name.to_ascii_lowercase()))
        .cloned()
        .collect()
}

/// The map file a launch from Studio plays for a demo whose map check
/// answered `status`: the user's own file in `<game folder>_addon\maps`,
/// the library build Studio puts in place, or the installed map. `None` when
/// there is none to play.
pub fn launch_map_file(
    reference: &MapReference,
    status: &MapStatus,
    game_root: &Path,
) -> Option<PathBuf> {
    if let Some(slot) = users_slot_file(game_root, &reference.map_name) {
        return Some(slot);
    }
    if let MapStatus::FromLibrary { checksum } = status {
        return find_build(&library_dir(game_root), &reference.map_name, *checksum);
    }
    let installed = map_path(&mod_dir(game_root).join("maps"), &reference.map_name);
    installed.is_file().then_some(installed)
}

/// The WADs the game stops on for the map in `map_file`, given the WADs
/// `present` in its search path. An unreadable map has none to report here:
/// the map check reports it.
pub fn missing_for_map_file(map_file: &Path, present: &HashSet<String>) -> Vec<String> {
    read_map_wads(map_file)
        .map(|wads| missing_wads(&wads, present))
        .unwrap_or_default()
}

/// One demo whose map a launch would stop on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoMissingWads {
    pub demo: PathBuf,
    pub map_name: String,
    pub wads: Vec<String>,
}

/// The demos of `demos` whose map is missing a WAD, for a launch of the
/// install in `game_root`. Each map is read once however many demos want
/// it; a demo whose header or map can't be read is left out (the map check
/// reports those).
pub fn demos_missing_wads(demos: &[PathBuf], game_root: &Path) -> Vec<DemoMissingWads> {
    let present = wads_in(&wad_search_dirs(game_root, &game_folder()));
    let mut by_map: HashMap<(String, Option<u32>), Vec<String>> = HashMap::new();
    demos
        .iter()
        .filter_map(|demo| {
            let reference = map_reference(demo).ok()?;
            let key = (reference.map_name.clone(), reference.expected_checksum);
            let wads = by_map
                .entry(key)
                .or_insert_with(|| {
                    let status = status_for_launch(&reference, game_root);
                    launch_map_file(&reference, &status, game_root)
                        .map(|file| missing_for_map_file(&file, &present))
                        .unwrap_or_default()
                })
                .clone();
            (!wads.is_empty()).then(|| DemoMissingWads {
                demo: demo.clone(),
                map_name: reference.map_name,
                wads,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "map_wads_tests.rs"]
mod tests;
