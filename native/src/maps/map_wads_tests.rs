use super::*;
use crate::test_support::Scratch;

/// A v30 BSP with `entities` as lump 0 and a texture lump holding one
/// miptex per entry of `embedded`: `true` gives it pixel offsets, `false`
/// leaves them 0 (its pixels are in a WAD).
fn bsp(entities: &str, embedded: &[bool]) -> Vec<u8> {
    let mut ents = entities.as_bytes().to_vec();
    ents.push(0);

    let count = embedded.len();
    let mut textures = (count as i32).to_le_bytes().to_vec();
    let first = 4 + count * 4;
    for i in 0..count {
        textures.extend_from_slice(&((first + i * MIPTEX_HEADER_LEN) as i32).to_le_bytes());
    }
    for (i, has_pixels) in embedded.iter().enumerate() {
        let mut header = [0u8; MIPTEX_HEADER_LEN];
        header[..5].copy_from_slice(format!("tex{i:02}").as_bytes());
        header[16..20].copy_from_slice(&16u32.to_le_bytes());
        header[20..24].copy_from_slice(&16u32.to_le_bytes());
        if *has_pixels {
            header[24..28].copy_from_slice(&40u32.to_le_bytes());
        }
        textures.extend_from_slice(&header);
    }

    let mut out = vec![0u8; HEADER_SIZE];
    out[..4].copy_from_slice(&30i32.to_le_bytes());
    for (index, lump) in [(0usize, ents), (LUMP_TEXTURES, textures)] {
        let offset = out.len();
        out[4 + index * 8..8 + index * 8].copy_from_slice(&(offset as i32).to_le_bytes());
        out[8 + index * 8..12 + index * 8].copy_from_slice(&(lump.len() as i32).to_le_bytes());
        out.extend_from_slice(&lump);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
    out
}

fn worldspawn(wad: &str) -> String {
    format!("{{\n\"classname\" \"worldspawn\"\n\"wad\" \"{wad}\"\n}}\n")
}

#[test]
fn a_wad_value_names_each_file_by_its_base_name() {
    // Both spellings the compilers write: a full path and a bare name.
    assert_eq!(
        wad_file_names(r"\half-life\dod\anjou2.wad;C:\maps\wads\kami-pack1.wad;dod_anzio.wad;"),
        ["anjou2.wad", "kami-pack1.wad", "dod_anzio.wad"]
    );
}

#[test]
fn a_wad_value_with_forward_slashes_and_no_extension_still_names_the_file() {
    assert_eq!(
        wad_file_names("/sierra/half-life/valve/halflife"),
        ["halflife.wad"]
    );
}

#[test]
fn empty_entries_spray_wads_and_repeats_are_left_out() {
    // TEX_InitFromWad skips pldecal and tempdecal; one file named twice in
    // two cases is opened once.
    assert_eq!(
        wad_file_names(";;pldecal.wad; tempdecal.wad ;Anjou.wad;anjou.WAD;"),
        ["Anjou.wad"]
    );
    assert!(wad_file_names("").is_empty());
}

#[test]
fn the_wad_value_comes_from_worldspawn_only() {
    let text = format!(
        "{}{{\n\"classname\" \"info_target\"\n\"wad\" \"other.wad\"\n}}\n",
        worldspawn("a.wad;b.wad")
    );
    assert_eq!(worldspawn_wad_value(&text).as_deref(), Some("a.wad;b.wad"));
    assert_eq!(
        worldspawn_wad_value("{\n\"classname\" \"worldspawn\"\n}\n"),
        None
    );
}

#[test]
fn a_map_with_an_outside_texture_opens_its_wads() {
    let dir = Scratch::new("map_wads_outside");
    let map = dir.join("a.bsp");
    std::fs::write(
        &map,
        bsp(&worldspawn(r"\half-life\dod\anjou2.wad;"), &[true, false]),
    )
    .unwrap();

    assert_eq!(
        read_map_wads(&map).unwrap(),
        MapWads {
            files: vec!["anjou2.wad".into()],
            opened: true
        }
    );
}

#[test]
fn a_map_whose_textures_are_all_embedded_never_opens_its_wads() {
    // dod_thunder: five WADs listed, none on the PC, and it plays.
    let dir = Scratch::new("map_wads_embedded");
    let map = dir.join("a.bsp");
    std::fs::write(
        &map,
        bsp(&worldspawn("thunder.wad;bliss.wad"), &[true, true]),
    )
    .unwrap();

    let wads = read_map_wads(&map).unwrap();
    assert!(!wads.opened);
    assert!(missing_wads(&wads, &HashSet::new()).is_empty());
}

#[test]
fn a_map_listing_no_wads_needs_none() {
    let dir = Scratch::new("map_wads_none");
    let map = dir.join("a.bsp");
    std::fs::write(&map, bsp("{\n\"classname\" \"worldspawn\"\n}\n", &[false])).unwrap();
    assert_eq!(read_map_wads(&map).unwrap(), MapWads::default());
}

#[test]
fn a_texture_lump_cut_short_is_read_as_far_as_it_goes() {
    let dir = Scratch::new("map_wads_short");
    let map = dir.join("a.bsp");
    let mut bytes = bsp(&worldspawn("a.wad"), &[false]);
    bytes.truncate(bytes.len() - 20);
    std::fs::write(&map, bytes).unwrap();
    // The miptex header runs past the end: not counted as an outside texture.
    assert!(!read_map_wads(&map).unwrap().opened);
    assert!(read_map_wads(&dir.join("gone.bsp")).is_err());
}

/// A web page saved as `.bsp` reads as an entity lump of ~1.95 GB; only the
/// bytes the file has are reserved (#1594 review).
#[test]
fn a_lump_length_past_the_end_of_the_file_reserves_only_what_is_there() {
    let dir = Scratch::new("map_wads_html");
    let path = dir.join("a.bsp");
    std::fs::write(&path, b"<!DOCTYPE html><html><body>not a map</body></html>").unwrap();
    let mut file = std::fs::File::open(&path).unwrap();
    let bytes = read_at(&mut file, 4, 1_952_981_061).unwrap();
    assert!(bytes.capacity() < 4096, "{}", bytes.capacity());
    // Whatever it answers for a file that isn't a map, it names no WAD.
    assert!(read_map_wads(&path).map_or(true, |w| w.files.is_empty()));
}

#[test]
fn every_listed_wad_counts_once_one_texture_is_outside() {
    // The engine opens the whole list, so a WAD the map takes no texture
    // from still stops it when it's missing.
    let wads = MapWads {
        files: vec!["Anjou2.wad".into(), "dod_anzio.wad".into()],
        opened: true,
    };
    let present: HashSet<String> = ["dod_anzio.wad".to_string()].into();
    assert_eq!(missing_wads(&wads, &present), ["Anjou2.wad"]);
}

#[test]
fn a_wad_is_found_in_any_folder_the_game_searches_whatever_its_case() {
    let dir = Scratch::new("map_wads_search");
    let root = dir.join("Half-Life");
    for (folder, file) in [
        ("dod_addon", "ADDON.WAD"),
        ("dod", "game.wad"),
        ("dod_downloads", "Downloaded.wad"),
        ("valve", "halflife.wad"),
        ("", "beside_exe.wad"),
        ("dod_movies", "movies_only.wad"),
        ("cstrike", "cstrike.wad"),
    ] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::write(root.join(folder).join(file), b"WAD3").unwrap();
    }

    let present = wads_in(&wad_search_dirs(&root, "dod"));
    for found in [
        "addon.wad",
        "game.wad",
        "downloaded.wad",
        "halflife.wad",
        "beside_exe.wad",
    ] {
        assert!(present.contains(found), "{found}: {present:?}");
    }
    // Another game folder is not searched, unless it's the one launched.
    assert!(!present.contains("movies_only.wad"));
    assert!(!present.contains("cstrike.wad"));
    assert!(wads_in(&wad_search_dirs(&root, "dod_movies")).contains("movies_only.wad"));
}

#[test]
fn a_fallback_dir_in_liblist_is_searched_too() {
    let dir = Scratch::new("map_wads_fallback");
    let root = dir.join("hl");
    std::fs::create_dir_all(root.join("dod_movies")).unwrap();
    std::fs::write(
        root.join("dod_movies").join("liblist.gam"),
        "game \"Day of Defeat\"\nfallback_dir \"dod\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("dod")).unwrap();
    std::fs::write(root.join("dod").join("anjou2.wad"), b"WAD3").unwrap();

    assert!(wads_in(&wad_search_dirs(&root, "dod_movies")).contains("anjou2.wad"));
}

#[test]
fn a_fallback_dir_that_is_a_path_is_ignored() {
    let dir = Scratch::new("map_wads_fallback_path");
    let game = dir.join("dod");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join("liblist.gam"), "fallback_dir \"..\\other\"\n").unwrap();
    assert_eq!(liblist_fallback_dir(&game), None);
}

#[test]
fn a_demo_whose_map_lacks_a_wad_is_listed_and_one_with_all_its_wads_is_not() {
    let dir = Scratch::new("map_wads_demos");
    let root = dir.join("hl");
    let maps = root.join(crate::shared::paths::game_folder()).join("maps");
    std::fs::create_dir_all(&maps).unwrap();
    std::fs::write(
        maps.join("dod_needs.bsp"),
        bsp(&worldspawn("gone.wad;here.wad"), &[false]),
    )
    .unwrap();
    std::fs::write(
        maps.join("dod_fine.bsp"),
        bsp(&worldspawn("here.wad"), &[false]),
    )
    .unwrap();
    std::fs::write(
        root.join(crate::shared::paths::game_folder())
            .join("here.wad"),
        b"WAD3",
    )
    .unwrap();

    let demo = |name: &str, map: &str| {
        let mut head = vec![0u8; crate::patch::DEMO_HEADER_SIZE];
        head[..8].copy_from_slice(b"HLDEMO\0\0");
        head[16..16 + map.len()].copy_from_slice(map.as_bytes());
        head[536..540].copy_from_slice(&7u32.to_le_bytes());
        let path = dir.join(name);
        std::fs::write(&path, head).unwrap();
        path
    };
    let a = demo("a.dem", "dod_needs");
    let b = demo("b.dem", "dod_fine");
    let c = demo("c.dem", "dod_needs");
    let none = demo("d.dem", "dod_not_installed");

    let found = demos_missing_wads(&[a.clone(), b, c.clone(), none], &root);
    assert_eq!(
        found,
        [
            DemoMissingWads {
                demo: a,
                map_name: "dod_needs".into(),
                wads: vec!["gone.wad".into()]
            },
            DemoMissingWads {
                demo: c,
                map_name: "dod_needs".into(),
                wads: vec!["gone.wad".into()]
            },
        ]
    );
}
