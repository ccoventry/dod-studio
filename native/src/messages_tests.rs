use super::*;

#[test]
fn cache_and_builder_lines_match_their_original_inline_text() {
    assert_eq!(
        cache_entries_upgraded(3, 5, ""),
        "Cache demos: upgraded 3 of 5 older cache entries"
    );
    assert_eq!(
        cache_entries_upgraded(
            3,
            5,
            &cache_parsing_the_rest(&["2: a".into(), "1: b".into()])
        ),
        "Cache demos: upgraded 3 of 5 older cache entries; parsing the rest (2: a, 1: b)"
    );
    assert_eq!(
        cache_could_not_analyse("a.dem", "bad"),
        "Cache demos: could not analyse a.dem: bad"
    );
    assert_eq!(
        direct_to_video_capture("-c:v x", "video.mkv"),
        "🎬 **Direct-to-video capture** — HLAE pipes frames to FFmpeg (`-c:v x`) instead of writing a BMP sequence, one `video.mkv` per stream folder. Render Studio reads these the same way it reads frame sequences."
    );
    assert_eq!(
        agr_capture(60),
        "🦴 **AGR capture** — HLAE records no video. Each clip is saved as one `.agr` file (models and camera, for the Blender page) at 60 fps, in its take folder, with the game's sound for the same stretch beside it as a `.wav` of the same name (HLAE's movie recorder, its picture sent to FFmpeg's null muxer)."
    );
}

#[test]
fn scanner_and_hook_copy_errors_match_their_original_inline_text() {
    assert_eq!(
        scanner_alignment_lost(9, 4),
        "Scanner alignment lost! Read impossible packet size: 9 bytes at pos 4"
    );
    assert_eq!(scan_failed_to_parse_demo("x"), "Failed to parse demo: x");
    assert_eq!(scan_failed_to_read_file("x"), "Failed to read file: x");
    assert_eq!(
        could_not_read_hook_dll("a.dll", "x"),
        "could not read the hook DLL a.dll: x"
    );
    assert_eq!(hook_dll_names_no_file("a"), "a names no file");
    assert_eq!(
        could_not_make_hook_folder("d", "x"),
        "could not make the folder d: x"
    );
    assert_eq!(
        could_not_copy_hook_dll("c", "x"),
        "could not copy the hook DLL to c: x"
    );
    assert_eq!(
        could_not_write_hook_source("src.txt", "d", "x"),
        "could not write src.txt in d: x"
    );
}

#[test]
fn no_killstreaks_names_the_player_the_ask_and_the_longest_streak() {
    assert_eq!(
        cli_no_killstreaks("Pvt. Clopton", 3, Some("k98"), 2),
        "Pvt. Clopton has no killstreak of 3 or more kills with a weapon matching 'k98' \
             in this demo (longest streak: 2), so there is nothing to patch. \
             Lower --min-streak to patch a shorter one."
    );
}

#[test]
fn map_fetch_messages_match_their_original_inline_text() {
    assert_eq!(
        not_a_usable_map_name("bad name"),
        format!("`{}` is not a usable map name", "bad name")
    );
    assert_eq!(MAP_MIRRORS_MUST_BE_HTTPS, "map mirrors must be https");
    assert_eq!(
        labeled("some/path", "boom"),
        format!("{}: {}", "some/path", "boom")
    );
    assert_eq!(
        served_unreadable_bsp("http://x", "bad bsp"),
        format!(
            "what {} served is not a readable BSP: {}",
            "http://x", "bad bsp"
        )
    );
    assert_eq!(
        served_unparseable_map("http://x", "bad map"),
        format!(
            "what {} served does not parse as a map: {}",
            "http://x", "bad map"
        )
    );
    assert_eq!(
        served_wrong_build("http://x", 0x1234, 0x5678),
        format!(
            "{} served build {:08x}, but the demo needs {:08x} — not installing it",
            "http://x", 0x1234u32, 0x5678u32
        )
    );
    assert_eq!(
        could_not_move_existing_aside("old.bsp", "in use"),
        format!(
            "could not move the existing {} aside: {}",
            "old.bsp", "in use"
        )
    );
    assert_eq!(
        url_returned_status("http://x", 404),
        format!("{} returned {}", "http://x", 404)
    );
}

#[test]
fn hlae_ffmpeg_messages_match_their_original_inline_text() {
    assert_eq!(
        not_a_file("ffmpeg.exe"),
        format!("{} is not a file", "ffmpeg.exe")
    );
    assert_eq!(
        could_not_run("ffmpeg.exe", "access denied"),
        format!("could not run {}: {}", "ffmpeg.exe", "access denied")
    );
    assert_eq!(
        did_not_respond_to_version_flag("ffmpeg.exe"),
        format!("{} did not respond to -version", "ffmpeg.exe")
    );
    assert_eq!(
        did_not_identify_as_ffmpeg("ffmpeg.exe"),
        format!("{} did not identify itself as FFmpeg", "ffmpeg.exe")
    );
    assert_eq!(
        reports_itself_as("ffmpeg.exe", "handbrake version 1.0"),
        format!(
            "{} is not FFmpeg — it reports itself as \"{}\"",
            "ffmpeg.exe", "handbrake version 1.0"
        )
    );
}

#[test]
fn bin_messages_match_their_original_inline_text() {
    assert_eq!(
        cfgs_setting_row("r_decals", 9, "movie.cfg", 1),
        "  r_decals     9        movie.cfg:1"
    );
    assert_eq!(
        cfgs_fatal_row("cl_x", 1, 0, "a.cfg", 3),
        "  cl_x         1        DoD requires 0 (a.cfg:3)"
    );
    assert_eq!(cfgs_value_from_init(3), "3 (init)");
    assert_eq!(
        maps_to_fetch_row("dod_anzio", 0x801b771f, 1, "u"),
        "  dod_anzio                build 801b771f, 1 demo  u"
    );
    assert_eq!(
        maps_installed("m", 0xab, 1.25, ""),
        "  m                        installed 000000ab (1.2 MB)"
    );
    assert_eq!(
        cli_selected_streak(3, 1.0, 2.5),
        "Selected Streak: 3 kills starting at 1.00s, ending at 2.50s"
    );
    assert_eq!(cli_error("boom"), "Error: boom");
}

#[test]
fn cli_invalid_lifespans_says_life_for_one_and_lives_for_more() {
    assert_eq!(
        cli_invalid_lifespans("a.dem", 1),
        "Warning: a.dem: 1 life left out of the lifespans (each death is stamped before its spawn)"
    );
    assert_eq!(
        cli_invalid_lifespans("a.dem", 2),
        "Warning: a.dem: 2 lives left out of the lifespans (each death is stamped before its spawn)"
    );
}

#[test]
fn obs_session_messages_match_their_original_inline_text() {
    assert_eq!(NOT_CONNECTED_TO_OBS, "not connected to OBS");
    assert_eq!(
        obs_reported_file_missing("clip.mp4"),
        format!("OBS reported {} but no file is there", "clip.mp4")
    );
    let recorded = "clip.mp4";
    let target = "video.mp4";
    let retry_secs = 5.0_f64;
    let last = "sharing violation";
    assert_eq!(
        could_not_move_after_retries(recorded, target, retry_secs, last),
        format!("could not move {recorded} to {target} after 5.0 s of retries: {last}")
    );
}

#[test]
fn obs_log_lines_match_their_original_inline_text() {
    assert_eq!(
        obs_setup::profile_switched("[DoD-Studio]"),
        "🎬 **OBS** — switched to profile `[DoD-Studio]` (restored afterwards)."
    );
    assert_eq!(
        obs_started_late(120, "C:/takes/a"),
        "⚠️ **OBS** — started recording 120 ms after the clip's first frame, so `C:/takes/a` is \
             missing the clip's opening; it won't count as captured."
    );
    assert_eq!(
        obs_frames_dropped(5, 20, 25.0, "the recorded clip is visibly choppy"),
        "⚠️ **OBS** — this block dropped 5/20 frames (25.0%) due to encoding lag: the recorded \
             clip is visibly choppy. The encoder can't keep up with OBS Capture FPS on this PC; \
             lower it (Configuration → Output Format), or the resolution."
    );
}

#[test]
fn decal_flush_log_lines_match_their_original_inline_text() {
    assert_eq!(
        decal_flush_short_burst(10, 3, 8),
        "⚠️ **Short decal burst** before frame 10 — placed 3 of 8. That clip is not \
             guaranteed to start clean."
    );
    assert_eq!(
        decal_flush_skipped_unreadable("a.dem", "gone"),
        "⚠️ **Decal flush skipped** — could not read `a.dem`: gone"
    );
    assert_eq!(
        decal_flush_spots_close_to_camera(12.4, 40.0),
        "ℹ️ **Decal flush spots are closer to the camera than preferred** — nearest \
             approach 12 units against a 40-unit preference. The surface each one is \
             drawn on cleared the line-of-sight test, so none should be in shot; this is the \
             margin narrowing, not a decal on screen."
    );
    assert_eq!(
        decal_flush_may_be_on_camera(1, 2, 40),
        "⚠️ **Flush decals may be on camera** — the chosen spot falls inside the camera cone \
             on 2 of 40 sampled in-clip frames. Review the takes."
    );
    assert_eq!(
        decal_flush_may_be_on_camera(6, 2, 40),
        "⚠️ **Flush decals may be on camera** — the chosen spots fall inside the camera cone \
             on 2 of 40 sampled in-clip frames. Review the takes."
    );
}

#[test]
fn crosshair_and_overview_errors_match_their_original_inline_text() {
    assert_eq!(
        crosshair_zip_many(2, "a.spr, b.spr"),
        "the ZIP holds 2 sprites (a.spr, b.spr): unzip it and add the one you want"
    );
    assert_eq!(
        crosshair_name_taken("customxhair-dot.spr"),
        "there's already a crosshair called customxhair-dot.spr: pick another name"
    );
    assert_eq!(
        crosshair_source_too_big("C:/x/a.zip", 9),
        "C:/x/a.zip is 9 MB, too big to be a crosshair file"
    );
    assert_eq!(path_failed("C:/x/a.txt", "denied"), "C:/x/a.txt: denied");
    assert_eq!(
        overview_drawing_incomplete("bad"),
        "the drawing did not arrive whole: bad"
    );
}

#[test]
fn native_log_lines_match_their_original_inline_text() {
    assert_eq!(
        demo_buffer_eof("Frame Header", 8, 100),
        "Buffer Error [Frame Header]: Expected 8 bytes at offset 100, but hit EOF."
    );
    assert_eq!(
        decal_atlas_not_saved("write", "a.json.tmp", "denied"),
        "⚠️ **Decal atlas not saved** — could not write `a.json.tmp`: denied"
    );
    assert_eq!(
        agr_sound_placed(2, 3),
        "🦴 **AGR sound** — 2 of 3 `.agr` files have their sound beside them as a \
             `.wav` of the same name."
    );
    assert_eq!(
        pre_roll_too_short(1.0_f32, 2.5_f32, "the mixer"),
        "⚠️ **Pre-roll is shorter than this capture needs** — 1.0s, against a 2.5s floor \
             set by the mixer. Playback returns to real time 1.0s before recording, which is not enough \
             for it: the engine's audio buffers are left unflushed by the fast-forward. Raise the \
             pre-roll to at least 2.5s."
    );
    assert_eq!(
        decal_flush_map_other_build("dod_x", 0xab, 0xcd),
        "⚠️ **Decal flush is ignoring `dod_x`** — the map here is a different build than \
             the demo was recorded on (demo wants `000000ab`, this is `000000cd`). Its \
             geometry describes a different world, so it cannot be trusted to say what a \
             camera can see. Falling back to the frame cone alone."
    );
    assert_eq!(
        review_from_game("a.dem", &Some(5)),
        "Review from the game: a.dem (Some(5))"
    );
}

/// #1685: a stop for room is never worded as the user's Cancel.
#[test]
fn a_stop_for_room_line_names_the_clip_and_is_not_a_cancel() {
    assert_eq!(
        stopped_for_room("6 min 19 s", 13),
        "[HLAE] Stopped for lack of room before clip 13 after 6 min 19 s"
    );
    assert_eq!(
        cancelled_by_user("6 min 19 s"),
        "[HLAE] Cancelled by user after 6 min 19 s"
    );
}

#[test]
fn long_limits_read_in_hours_and_minutes() {
    assert_eq!(
        take_checks_timed_out(1800),
        "FFmpeg took over 30 min checking the take and was stopped"
    );
    assert_eq!(
        take_checks_timed_out(19_800),
        "FFmpeg took over 5 h 30 min checking the take and was stopped"
    );
    assert_eq!(minutes_or_hours(7200), "2 h");
}

#[test]
fn take_check_end_lines_say_time_frames_and_error() {
    assert_eq!(
        take_checks_ended("video", 12, Some(3600)),
        "Checked take stream video: 3600 frames in 12 s"
    );
    assert_eq!(
        take_checks_failed("video", 301, &take_checks_stalled(5)),
        "Take check of stream video ended after 301 s: FFmpeg made no progress for 5 min checking the take and was stopped"
    );
}

#[test]
fn native_error_catalog_keeps_the_wording_it_replaced() {
    assert_eq!(
        could_not_read("a.txt", "denied"),
        "could not read a.txt: denied"
    );
    assert_eq!(
        demo_bar_res::no_layout_file("D.res", "g/resource", "v/resource"),
        "no D.res in g/resource or v/resource"
    );
    assert_eq!(
        demo_bar_res::utf16_cannot_add("d.res"),
        "d.res is UTF-16 text, which this can't add to"
    );
    assert_eq!(
        demo_bar_res::utf16_left_as_it_is("d.res"),
        "d.res is UTF-16 text, which this can't add to; it was left as it is"
    );
    assert_eq!(
        demo_bar_res::holds_no_layout("d.res"),
        "d.res holds no layout to add to"
    );
    assert_eq!(demo_split::demo_has_no_map(3), "the demo has no map 3");
    assert_eq!(
        demo_split::map_could_not_be_cut_out(2, "dod_anzio"),
        "map 2 (dod_anzio) could not be cut out"
    );
    assert_eq!(
        demo_split::map_did_not_read_back(2, "dod_anzio", "bad"),
        "map 2 (dod_anzio) did not read back: bad"
    );
    assert_eq!(
        demo_split::map_read_back_as_other_maps(2, "dod_anzio", 0),
        "map 2 (dod_anzio) read back as 0 maps; it was not saved"
    );
    assert_eq!(
        demo_split::still_written(&["a.dem".into(), "b.dem".into()]),
        " (still written: a.dem, b.dem)"
    );
    assert_eq!(player_origins::parse_failed("x"), "parse: x");
    assert_eq!(
        player_origins::other_map_by_name("a", "b"),
        "no map checksum in this header (an HLTV recording) and map name \"a\" does not match \"b\", skipping"
    );
    assert_eq!(
        player_origins::other_map_by_checksum(0xAB, 0xCD),
        "map checksum 0x000000AB does not match 0x000000CD -- different map or build, skipping"
    );
    assert_eq!(
        player_origins::skipping_demo("a.dem", "bad"),
        "player_origins: skipping a.dem: bad"
    );
    assert_eq!(
        overview::not_tileable(100, 50),
        "100x50 doesn't cut into 8x6 square tiles of 128 to 2048 pixels"
    );
    assert_eq!(
        overview::pixel_data_wrong_size(),
        "the pixel data is not the image's size"
    );
    assert_eq!(
        overview::not_a_multiple_of_128(100, 50),
        "100x50: the game needs both sides a multiple of 128"
    );
    assert_eq!(
        overview::bigger_than_the_game_allows(2048, 2048),
        "2048x2048 is more than the game's 1024x768"
    );
    assert_eq!(game_remote::empty_command(), "empty console command");
    assert_eq!(
        game_remote::command_too_long(2000),
        "console command is 2000 bytes, over the 1024 the game accepts"
    );
    assert_eq!(
        game_remote::command_has_control_character("a\nb"),
        "console command \"a\\nb\" contains a line break or control character"
    );
    // A password's value stays out of the error, which is logged (#1955).
    assert_eq!(
        game_remote::command_has_control_character("sv_password hunter2\u{7}"),
        "console command \"sv_password <hidden>\" contains a line break or control character"
    );
    assert_eq!(
        game_remote::could_not_open_pipe("p", "e"),
        "could not open p: e"
    );
    assert_eq!(
        game_remote::cvar_answer_wrong_count("p", "end 9", 3),
        "p sent 3 cvars but its end line says \"end 9\""
    );
    assert_eq!(
        game_remote::cvar_pipe_wrong_server("p", 1, 2),
        "p is served by process 2, not the game (1); not read"
    );
    assert_eq!(
        game_remote::pipe_wrong_server("p", 1, 2),
        "p is served by process 2, not the game (1); let go of it unused"
    );
    assert_eq!(
        game_remote::pipe_unknown_server("p"),
        "Windows didn't say which process serves p; let go of it unused"
    );
    assert_eq!(
        game_remote::could_not_write_to_pipe("p", "e"),
        "could not write to p: e"
    );
    assert_eq!(
        render::ffmpeg_not_installed(),
        "FFmpeg not found. Please install FFmpeg or set a custom path in Settings."
    );
    assert_eq!(
        render::ffmpeg_would_not_start("e"),
        "Failed to spawn FFmpeg process: e"
    );
    assert_eq!(
        render::ffmpeg_failed("1", "log"),
        "FFmpeg failed with exit code: 1. Log: log"
    );
    assert_eq!(
        render::ffmpeg_wait_failed("e"),
        "Failed to wait for FFmpeg: e"
    );
    assert_eq!(
        render::take_folder_not_found("t"),
        "Take folder not found: t"
    );
    assert_eq!(render::audio_file_not_found("w"), "Audio file not found: w");
}

#[test]
fn request_folder_and_map_check_text_keeps_its_wording() {
    use game_requests as r;
    assert_eq!(r::not_a_full_path("a"), "a is not a full path");
    assert_eq!(r::not_a_dem_file("a"), "a is not a .dem file");
    assert_eq!(r::demo_isnt_there("a"), "a isn't there");
    assert_eq!(r::not_a_convert_request(), "not a convert request");
    assert_eq!(
        r::not_review_start_or_at(),
        "not \"review start\" or \"review at\""
    );
    assert_eq!(r::no_demo_after_the_time(), "no demo after the time");
    assert_eq!(r::not_a_time("x"), "\"x\" is not a time");
    assert_eq!(r::no_reason(), "no reason");
    assert_eq!(r::no_demo(), "no demo");
    assert_eq!(r::not_a_reason("X"), "\"X\" is not a reason");
    assert_eq!(r::not_an_analyze_request(), "not an analyze request");
    assert_eq!(r::path_not_absolute(), "the path is not absolute");
    assert_eq!(r::not_a_demo_file(), "not a .dem file");
    assert_eq!(r::no_such_demo(), "no such demo");
    assert_eq!(
        game_folder::empty(),
        "The game folder is empty: it is the folder beside hl.exe, such as dod"
    );
    assert_eq!(
        game_folder::edge_space("a "),
        "The game folder \"a \" starts or ends with a space; the engine would not find it"
    );
    assert_eq!(
        game_folder::has_dots("a..b"),
        "The game folder \"a..b\" contains \"..\": give the name of a folder beside hl.exe"
    );
    assert_eq!(
        game_folder::bad_character("a:b", ':'),
        "The game folder \"a:b\" contains \":\": give just the name of a folder beside hl.exe, such as dod"
    );
    assert_eq!(
        game_folder::looks_like_option("-a", "-"),
        "The game folder \"-a\" starts with \"-\", which the engine reads as another launch option"
    );
    assert_eq!(
        map_check::shorter_than_header("d"),
        "d: shorter than a demo header"
    );
    assert_eq!(map_check::not_a_hldemo("d"), "d: not a HLDEMO file");
    assert_eq!(
        map_check::no_usable_map_name("d"),
        "d: header carries no usable map name"
    );
    assert_eq!(
        overview::texture_count_too_big(9, 4),
        "texture lump claims 9 textures but holds only 4 bytes"
    );
    assert_eq!(
        overview::not_goldsrc_30(29),
        "BSP version 29 is not GoldSrc's 30"
    );
    assert_eq!(overview::map_has_no_floors(), "the map has no floors");
    assert_eq!(
        overview::nothing_reachable_from_spawns(),
        "nothing is reachable from the spawns"
    );
}

#[test]
fn copy_release_and_analysis_text_keeps_its_wording() {
    assert_eq!(source_copies::cant_read("d", "e"), "can't read d: e");
    assert_eq!(
        source_copies::drive_too_full(1.04, 2.0, 5.0),
        "the game's drive has 1.0 GB free, and copying the demos there needs 2.0 GB plus 5 GB to spare"
    );
    assert_eq!(
        source_copies::could_not_copy("a", "b", "e"),
        "could not copy a to b: e"
    );
    assert_eq!(
        [1, 3].map(source_copies::unplayed_demos_removed),
        [
            "🧹 **Batch ended before the game started** — removed 1 demo it had written into the game folder",
            "🧹 **Batch ended before the game started** — removed 3 demos it had written into the game folder"
        ]
    );
    assert_eq!(
        release_history::list_unreadable("e"),
        "GitHub's release list could not be read: e"
    );
    assert_eq!(
        release_history::could_not_save("p", "e"),
        "Could not save p: e"
    );
    assert_eq!(
        demo_files::analysis_could_not_open("d", "e"),
        "Could not open d: e"
    );
    assert_eq!(
        demo_files::analysis_could_not_read("d", "e"),
        "Could not read d: e"
    );
    assert_eq!(
        demo_files::highlight_demo_not_parsed("e"),
        "Could not parse demo file: e"
    );
    assert_eq!(
        runtime_batch::batch_has_no_clips(),
        "the batch has no clips"
    );
    assert_eq!(
        viewdemo_clock::no_demo_player_times("d"),
        "the highlights of d have no clip times yet (scan it again)"
    );
    assert_eq!(
        render::source_copy_reached_codec_path(),
        "Internal error: SourceCopy reached the FFmpeg codec path."
    );
    assert_eq!(
        render::custom_codec_needs_arguments(),
        "Custom codec selected but no FFmpeg arguments were entered."
    );
}

#[test]
fn hd_and_bench_text_keeps_its_wording() {
    assert_eq!(hd::not_a_bsp("m.bsp"), "m.bsp: not a BSP");
    assert_eq!(hd::bsp_not_found("dod_x"), "dod_x.bsp: not found");
    assert_eq!(
        obs_bench::ffmpeg_took_too_long(30, "v.mkv"),
        "FFmpeg took over 30 s to read v.mkv"
    );
    assert_eq!(
        obs_bench::ffmpeg_output_unreadable("e"),
        "reading FFmpeg's output: e"
    );
    assert_eq!(
        obs_bench::ffmpeg_could_not_read("v.mkv", "bad"),
        "FFmpeg could not read v.mkv: bad"
    );
}

#[test]
fn round_two_text_keeps_its_wording() {
    use game_requests as r;
    assert_eq!(r::not_a_review_request(), "not a review request");
    assert_eq!(r::not_a_damaged_notice(), "not a damaged-demo notice");
    assert_eq!(r::no_time(), "no time");
    assert_eq!(
        overview::face_edge_past_the_end(),
        "a face names an edge past the end"
    );
    assert_eq!(
        overview::edge_vertex_past_the_end(),
        "an edge names a vertex past the end"
    );
    assert_eq!(demo_split::demo_has_no_folder(), "the demo has no folder");
    assert_eq!(
        obs_bench::ffmpeg_gave_no_output(),
        "FFmpeg gave no output to read"
    );
    assert_eq!(
        obs_bench::ffmpeg_took_too_long_for_sound("v.mkv"),
        "FFmpeg took too long to read the sound of v.mkv"
    );
    assert_eq!(
        bsp::MODELS_LUMP_PAST_END,
        "the models lump runs past the end of the file"
    );
    assert_eq!(
        demo_files::no_playback_entry(),
        "Could not find Playback entry in demo directory"
    );
    assert_eq!(
        trimmed_copies::could_not_be_saved("p", "e"),
        "it could not be saved to p: e"
    );
    assert_eq!(
        render::skip_needs_video(),
        "Skip (keep original) requires a captured video file, but this take has none."
    );
    assert_eq!(
        render::hud_needs_separate_audio(),
        "HUD/alpha clips need a separate audio track (sound.wav), but this take has none."
    );
    assert_eq!(
        render::no_audio_source(),
        "No audio source for this take: no sound.wav and no audio-bearing video."
    );
    assert_eq!(
        render::skip_not_for_hud(),
        "Skip (keep original) isn't available for HUD/alpha clips \u{2014} pick a codec to render them."
    );
    assert_eq!(
        render::skip_not_with_separate_audio(),
        "Skip (keep original) isn't available for a take with its own separate audio track \u{2014} pick a codec to render it."
    );
}

#[test]
fn old_previews_removed_counts_copies() {
    assert_eq!(
        old_previews_removed(1, "C:/Games/Half-Life"),
        "🧹 **Cleanup** — removed 1 old Launch Preview copy from `C:/Games/Half-Life`"
    );
    assert_eq!(
        old_previews_removed(3, "d"),
        "🧹 **Cleanup** — removed 3 old Launch Preview copies from `d`"
    );
}

#[test]
fn sound_export_lines_keep_their_wording() {
    use super::sound_export::*;
    let cvar = "mirv_movie_export_sound";
    assert_eq!(
        on_by_studio(cvar, "1", false),
        "🔊 **Sound**: on. Nothing in Initial Commands or the game's configs sets \
         `mirv_movie_export_sound`, so Studio sends `mirv_movie_export_sound 1` and each take \
         gets its `sound.wav`."
    );
    assert!(on_by_studio(cvar, "1", true).ends_with("each `.agr` gets its sound beside it."));
    assert_eq!(
        on_as_stated(cvar, "1", config_line("movie.cfg", 3)),
        "🔊 **Sound**: on, from `mirv_movie_export_sound 1` in `movie.cfg` line 3."
    );
    assert_eq!(
        off(
            cvar,
            "0",
            exec_line("quiet.cfg", 1, "exec quiet.cfg"),
            false
        ),
        "⚠️ **No sound in this batch's takes**: `mirv_movie_export_sound 0` in `quiet.cfg` line \
         1 (run by `exec quiet.cfg` in Initial Commands) turns HLAE's sound export off, so no \
         take gets a `sound.wav`, and Render Studio gives each clip a silent sound track. Studio \
         keeps the value as set. To record sound, remove that line or set it to 1."
    );
    assert_eq!(
        off(cvar, "0", INITIAL_COMMANDS, true),
        "⚠️ **No sound in this batch's takes**: `mirv_movie_export_sound 0` in Initial Commands \
         turns HLAE's sound export off, so no `.agr` gets its sound beside it as a `.wav`. Studio \
         keeps the value as set. To record sound, remove that line or set it to 1."
    );
    assert_eq!(
        scheduled_before(2.5),
        "Scheduled Commands (2.5 s before each highlight)"
    );
    assert_eq!(
        agr_sound_missing("t1", "D:/c"),
        "⚠️ **AGR sound** — t1: no `sound.wav` under D:/c, so its `.agr` has no sound beside it. \
         HLAE writes one only with `mirv_movie_export_sound` on (the batch's Sound line says \
         whether it was) and, in AGR mode, with its FFmpeg found."
    );
}

/// #2402's re-check, finding 12: the line names one source on its own, both
/// as "either … or" (it never came on either), and says how many lines were
/// held only when there were some, with the count's own word. Finding 14 of
/// the second re-check: only a source whose own grace ran out is named as
/// such, two as "each one's" first line, and the log that let go with the
/// pipe is said to go with it.
#[test]
fn the_open_games_missing_echo_names_where_it_never_came() {
    use crate::game_handoff::MarkerSource::{self, ConsoleLog, EventsPipe};
    use crate::game_handoff::NeverEchoed;
    let own = |source: MarkerSource, held| NeverEchoed {
        source,
        held,
        with_pipe: false,
    };
    assert_eq!(
        open_game_echo_never_came(&[own(ConsoleLog, 1)], "5 s"),
        "[HLAE] The open game's early-lines echo never came on the console log within 5 s of \
         its first line after the batch's start, so what comes from there is taken as this \
         batch's (1 line held till now)"
    );
    assert_eq!(
        open_game_echo_never_came(&[own(ConsoleLog, 0), own(EventsPipe, 0)], "5 s"),
        "[HLAE] The open game's early-lines echo never came on either the console log or the \
         events pipe within 5 s of each one's first line after the batch's start, so what \
         comes from there is taken as this batch's"
    );
    let log_with_pipe = NeverEchoed {
        with_pipe: true,
        ..own(ConsoleLog, 1)
    };
    assert_eq!(
        open_game_echo_never_came(&[log_with_pipe, own(EventsPipe, 1)], "5 s"),
        "[HLAE] The open game's early-lines echo never came on the events pipe within 5 s of \
         its first line after the batch's start, so what comes from there, and from the \
         console log with it, is taken as this batch's (2 lines held till now)"
    );
    let pipe = open_game_echo_never_came(&[own(EventsPipe, 2)], "5 s");
    assert!(pipe.ends_with("(2 lines held till now)"), "{pipe}");
    // docs/features.md quotes the pipe's form up to the comma.
    let quoted = pipe.split(", so").next().unwrap_or_default();
    assert!(
        include_str!("../../docs/features.md").contains(&format!("`{quoted}`")),
        "{quoted}"
    );
}

/// The noticed-in-passing nit of #2402's re-check: a stop inside the grace
/// says how many held lines it dropped.
#[test]
fn a_stop_says_how_many_held_lines_it_dropped() {
    assert_eq!(
        open_game_held_lines_dropped_at_stop(1),
        "[HLAE] Dropped 1 line the open game sent before this batch's early-lines echo, \
         which had not come when the batch stopped"
    );
    assert!(open_game_held_lines_dropped_at_stop(3).starts_with("[HLAE] Dropped 3 lines "));
}

/// With no decals to draw, walls stay clean: nothing is lost (#2273).
#[test]
fn a_decal_flush_with_no_ring_says_nothing_needs_cleaning() {
    assert!(DECAL_FLUSH_SKIPPED_NO_RING.ends_with(
        "The game draws no decals at that value, so there is nothing to clean between clips. \
         Capture continues."
    ));
}
