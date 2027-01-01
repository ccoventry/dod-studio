use super::*;
use crate::test_support::Scratch;

/// Per-process, so two `cargo test` runs on one machine don't clear each
/// other's folders mid-test.
fn scratch(name: &str) -> Scratch {
    Scratch::new(format!("hlae_ffmpeg_{name}"))
}

/// An HLAE install: the exe, and the `ffmpeg` folder its readme lives in.
/// Hold the `Scratch` for the whole test; dropping it removes the install.
fn install(name: &str) -> (Scratch, PathBuf) {
    let root = scratch(name);
    std::fs::create_dir_all(root.join(FFMPEG_DIR)).expect("ffmpeg dir");
    let exe = root.join("HLAE.exe");
    std::fs::write(&exe, b"").expect("exe");
    (root, exe)
}

fn a_real_ffmpeg(dir: &Path) -> PathBuf {
    let exe = dir.join("ffmpeg.exe");
    std::fs::write(&exe, b"").expect("ffmpeg");
    exe
}

#[test]
fn the_working_install_shape_is_reported_as_missing() {
    // What is actually on this machine: an ffmpeg folder holding nothing
    // but the readme. It looks set up and is not.
    let (_dir, hlae) = install("missing");
    std::fs::write(
        hlae.parent()
            .unwrap()
            .join(FFMPEG_DIR)
            .join("readme.advancedfx.txt"),
        b"install ffmpeg here",
    )
    .expect("readme");

    let state = detect(&hlae);
    assert!(matches!(state, HlaeFfmpeg::Missing { .. }), "{:?}", state);
    assert!(!state.is_usable());
    assert!(
        state.can_link(),
        "this is exactly the case worth offering to fix"
    );
}

#[test]
fn an_ini_written_before_the_rename_is_still_ours() {
    // #357: `link` wrote "Written by dod-tools" before #260; such a file
    // must still be offered for re-linking.
    assert!(authored_by_us(
        "; Written by dod-tools: points HLAE at FFmpeg\n[Ffmpeg]\nPath=C:\\x\\ffmpeg.exe\n"
    ));
    assert!(authored_by_us("; Written by dod-studio\n"));
    assert!(!authored_by_us("[Ffmpeg]\nPath=C:\\x\\ffmpeg.exe\n"));
}

#[test]
fn a_bundled_binary_needs_nothing_and_is_never_offered_an_ini() {
    let (_dir, hlae) = install("bundled");
    let bin = hlae.parent().unwrap().join(FFMPEG_DIR).join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    std::fs::write(bin.join("ffmpeg.exe"), b"").expect("exe");

    let state = detect(&hlae);
    assert!(matches!(state, HlaeFfmpeg::Bundled { .. }), "{:?}", state);
    assert!(state.is_usable());
    assert!(!state.can_link());
}

/// An install with a bundled `ffmpeg/bin/ffmpeg.exe` (an empty stand-in) and
/// the given `ffmpeg.ini` body.
fn install_with_bundled_and_ini(name: &str, ini_body: &str) -> (Scratch, PathBuf) {
    let (dir, hlae) = install(name);
    let folder = hlae.parent().unwrap().join(FFMPEG_DIR);
    let bin = folder.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    std::fs::write(bin.join("ffmpeg.exe"), b"").expect("exe");
    std::fs::write(folder.join(INI_NAME), ini_body).expect("ini");
    (dir, hlae)
}

#[test]
fn an_ini_path_wins_over_a_bundled_binary() {
    // HLAE reads the ini first (#1571), so the ini's FFmpeg is the one it runs.
    let target_dir = scratch("both_target");
    let target = a_real_ffmpeg(&target_dir);
    let (_dir, hlae) =
        install_with_bundled_and_ini("both", &format!("[Ffmpeg]\nPath={}\n", target.display()));

    match detect(&hlae) {
        HlaeFfmpeg::Linked {
            target: found,
            target_exists,
            ..
        } => {
            assert_eq!(found, target);
            assert!(target_exists);
        }
        other => panic!("{:?}", other),
    }
}

#[test]
fn a_stale_ini_beside_a_working_bundled_binary_is_a_problem() {
    // HLAE runs the ini's missing path and records nothing, bundled binary or
    // not, so Studio must not call this fine (#1571).
    let (_dir, hlae) =
        install_with_bundled_and_ini("both_stale", "[Ffmpeg]\nPath=C:\\gone\\ffmpeg.exe\n");

    let state = detect(&hlae);
    assert!(
        matches!(
            state,
            HlaeFfmpeg::Linked {
                target_exists: false,
                ..
            }
        ),
        "{:?}",
        state
    );
    assert!(!state.is_usable());
}

#[test]
fn an_ini_with_no_path_falls_back_to_the_bundled_binary() {
    for body in [
        "",
        "; nothing\n",
        "[Ffmpeg]\nPath=\n",
        "[Other]\nPath=C:\\x.exe\n",
    ] {
        let (_dir, hlae) = install_with_bundled_and_ini("both_empty", body);
        let state = detect(&hlae);
        assert!(
            matches!(state, HlaeFfmpeg::Bundled { .. }),
            "{:?}: {:?}",
            body,
            state
        );
        assert!(state.is_usable());
    }
}

#[test]
fn a_stale_ini_of_ours_beside_a_bundled_binary_may_be_relinked() {
    let (_dir, hlae) = install_with_bundled_and_ini(
        "relink_ours",
        "; Written by dod-studio\n[Ffmpeg]\nPath=C:\\gone\\ffmpeg.exe\n",
    );
    let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());

    write_link(&hlae, &ffmpeg).expect("ours is corrected");
    assert!(detect(&hlae).is_usable());
}

#[test]
fn a_stale_ini_of_somebody_elses_beside_a_bundled_binary_is_refused() {
    let (_dir, hlae) =
        install_with_bundled_and_ini("relink_theirs", "[Ffmpeg]\nPath=C:\\gone\\ffmpeg.exe\n");
    let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());

    let err = write_link(&hlae, &ffmpeg).expect_err("must refuse");
    assert!(matches!(err, LinkError::AlreadyLinked { .. }), "{:?}", err);
}

#[test]
fn a_stale_ini_reads_as_linked_but_not_usable() {
    // The case a "configured / not configured" boolean would hide: HLAE has
    // an answer, and the answer is wrong.
    let (_dir, hlae) = install("stale");
    let folder = hlae.parent().unwrap().join(FFMPEG_DIR);
    std::fs::write(
        folder.join(INI_NAME),
        "[Ffmpeg]\nPath=C:\\gone\\ffmpeg.exe\n",
    )
    .expect("ini");

    match detect(&hlae) {
        HlaeFfmpeg::Linked { target_exists, .. } => assert!(!target_exists),
        other => panic!("{:?}", other),
    }
    assert!(!detect(&hlae).is_usable());
    assert!(
        !detect(&hlae).can_link(),
        "an existing ini is reported, never replaced"
    );
}

#[test]
fn linking_writes_an_ini_hlae_can_read_back() {
    let (_dir, hlae) = install("link");
    let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());

    let ini = write_link(&hlae, &ffmpeg).expect("link");
    assert!(ini.is_file());

    match detect(&hlae) {
        HlaeFfmpeg::Linked {
            target,
            target_exists,
            ..
        } => {
            assert!(target_exists);
            assert_eq!(target, ffmpeg);
        }
        other => panic!("{:?}", other),
    }
    assert!(detect(&hlae).is_usable());
}

#[test]
fn an_existing_ini_is_refused_not_overwritten() {
    // HLAE is shared with Source work. Repointing it silently would break
    // somebody else's workflow to fix ours.
    let (_dir, hlae) = install("refuse");
    let folder = hlae.parent().unwrap().join(FFMPEG_DIR);
    let original = "[Ffmpeg]\nPath=D:\\someone-elses\\ffmpeg.exe\n";
    std::fs::write(folder.join(INI_NAME), original).expect("ini");
    let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());

    let err = write_link(&hlae, &ffmpeg).expect_err("must refuse");
    assert!(matches!(err, LinkError::AlreadyLinked { .. }), "{:?}", err);
    assert_eq!(
        std::fs::read_to_string(folder.join(INI_NAME)).unwrap(),
        original,
        "the existing file was modified"
    );
}

#[test]
fn linking_refuses_an_ffmpeg_that_is_not_there() {
    let (_dir, hlae) = install("no_ffmpeg");
    let err = link(&hlae, Path::new("C:/nowhere/ffmpeg.exe")).expect_err("must refuse");
    assert!(matches!(err, LinkError::NoSuchFfmpeg { .. }), "{:?}", err);
}

#[test]
fn a_path_whose_folder_exists_but_whose_exe_does_not_is_no_install() {
    // `hlae_path` names HLAE.exe, not the folder — the same convention
    // `game_path` follows, and the same one-level-too-high trap. Checking
    // only the parent would accept a typo'd exe name, or the folder typed
    // in place of the exe, and then offer to write an ini into somewhere
    // that is not an HLAE install.
    let root = scratch("folder_given");
    assert_eq!(detect(&root.join("HLAE.exe")), HlaeFfmpeg::NoInstall);
    assert_eq!(detect(&root), HlaeFfmpeg::NoInstall, "the folder itself");
    assert!(!detect(&root).can_link());
}

#[test]
fn an_ini_we_cannot_make_sense_of_reads_as_no_answer() {
    for body in [
        "",
        "; just a comment\n",
        "[Ffmpeg]\n",
        "nonsense\n",
        "[Ffmpeg]\nPath=\n",
        // Only a key inside [Ffmpeg] is HLAE's, and its first Path= is its answer.
        "Path=C:\\a\\ffmpeg.exe\n",
        "[Other]\nPath=C:\\a\\ffmpeg.exe\n",
        "[Ffmpeg]\nPath=\nPath=C:\\a\\ffmpeg.exe\n",
    ] {
        assert_eq!(parse_ini_path(body), None, "parsed {:?}", body);
    }
}

#[test]
fn the_ini_format_is_read_the_way_the_readme_writes_it() {
    assert_eq!(
        parse_ini_path("[Ffmpeg]\nPath=C:\\Users\\x\\ffmpeg\\bin\\ffmpeg.exe\n"),
        Some(PathBuf::from("C:\\Users\\x\\ffmpeg\\bin\\ffmpeg.exe"))
    );
    // Tolerating what a human might reasonably have typed instead.
    assert_eq!(
        parse_ini_path("[Ffmpeg]\n  path = \"C:\\a\\ffmpeg.exe\"  \n"),
        Some(PathBuf::from("C:\\a\\ffmpeg.exe"))
    );
    // Section and key match in any case, as GetPrivateProfileString does.
    assert_eq!(
        parse_ini_path("[FFMPEG]\nPATH=C:\\b\\ffmpeg.exe\n"),
        Some(PathBuf::from("C:\\b\\ffmpeg.exe"))
    );
    // A key in another section first does not hide the one in [Ffmpeg].
    assert_eq!(
        parse_ini_path("[Other]\nPath=C:\\no.exe\n[Ffmpeg]\nPath=C:\\c\\ffmpeg.exe\n"),
        Some(PathBuf::from("C:\\c\\ffmpeg.exe"))
    );
}

#[test]
fn a_path_longer_than_max_path_reads_as_no_answer() {
    // HLAE ignores it and falls back to the bundled binary.
    let long = format!("[Ffmpeg]\nPath=C:\\{}\\ffmpeg.exe\n", "a".repeat(300));
    assert_eq!(parse_ini_path(&long), None);
}

#[test]
fn a_configured_path_that_exists_resolves_to_itself() {
    let dir = scratch("resolve");
    let ffmpeg = a_real_ffmpeg(&dir);
    let got = resolve_absolute(&ffmpeg.to_string_lossy()).expect("resolve");
    assert!(got.is_file());
}

#[test]
fn a_configured_path_that_is_wrong_is_not_quietly_swapped_for_another() {
    // Falling back to a PATH search here would hand HLAE a different binary
    // than the one Render Studio was told to use.
    assert_eq!(resolve_absolute("C:/nowhere/at/all/ffmpeg.exe"), None);
    assert_eq!(resolve_absolute("   "), None);
}

#[test]
fn a_path_is_quoted_so_powershell_expands_nothing_in_it() {
    // These end up inside a script this code generates, and they are
    // user-supplied paths. Single quotes stop PowerShell expanding `$`,
    // backticks or anything else, and doubling is the only escape needed.
    assert_eq!(
        ps_literal(Path::new(r"C:\Program Files (x86)\HLAE")),
        r"'C:\Program Files (x86)\HLAE'"
    );
    assert_eq!(
        ps_literal(Path::new(r"C:\it's\$env:PATH")),
        r"'C:\it''s\$env:PATH'"
    );
}

#[test]
fn elevation_still_refuses_everything_a_plain_link_refuses() {
    // Elevation buys permission to write, not permission to clobber. If it
    // skipped these checks, the never-overwrite rule would have a hole in
    // it that only opens on the machines where the button is most useful.
    let (_dir, hlae) = install("elevated_refuse");
    let folder = hlae.parent().unwrap().join(FFMPEG_DIR);
    let original = "[Ffmpeg]\nPath=D:\\someone-elses\\ffmpeg.exe\n";
    std::fs::write(folder.join(INI_NAME), original).expect("ini");

    // A real FFmpeg, so the refusal under test is the ini rule and not the
    // is-it-FFmpeg check that now runs before it. Skipped where none is
    // installed rather than asserting about the environment.
    let Some(ffmpeg) = resolve_absolute("ffmpeg") else {
        eprintln!("no ffmpeg on PATH; skipping");
        return;
    };

    let err = link_elevated(&hlae, &ffmpeg).expect_err("must refuse");
    assert!(matches!(err, LinkError::AlreadyLinked { .. }), "{:?}", err);
    assert_eq!(
        std::fs::read_to_string(folder.join(INI_NAME)).unwrap(),
        original,
        "no UAC prompt should have been raised, and nothing written"
    );
}

#[test]
fn a_wrong_executable_is_refused_before_any_prompt_or_write() {
    // The ordering matters: raising a UAC prompt to install a program that
    // cannot record would be worse than not offering at all, and the ini
    // must be untouched either way.
    let (_dir, hlae) = install("elevated_not_ffmpeg");
    let folder = hlae.parent().unwrap().join(FFMPEG_DIR);
    let not_ffmpeg = a_real_ffmpeg(hlae.parent().unwrap()); // a zero-byte stand-in

    for err in [
        link(&hlae, &not_ffmpeg).expect_err("plain must refuse"),
        link_elevated(&hlae, &not_ffmpeg).expect_err("elevated must refuse"),
    ] {
        assert!(matches!(err, LinkError::NotFfmpeg { .. }), "{:?}", err);
    }
    assert!(
        !folder.join(INI_NAME).exists(),
        "nothing should have been written"
    );
}

#[test]
fn elevation_refuses_an_ffmpeg_that_is_not_there_before_prompting() {
    // No point raising a UAC prompt to copy a file that does not exist.
    let (_dir, hlae) = install("elevated_no_ffmpeg");
    let err = link_elevated(&hlae, Path::new("C:/nowhere/ffmpeg.exe")).expect_err("refuse");
    assert!(matches!(err, LinkError::NoSuchFfmpeg { .. }), "{:?}", err);
}

#[test]
fn a_canonical_path_loses_the_extended_length_prefix() {
    // `canonicalize` always adds `\\?\`. It is a correct path and not a
    // universally accepted one — it turns off the normalisation a lot of
    // software assumes — and this value gets handed to HLAE to spawn a
    // process with, so keeping it risks a silent launch failure.
    assert_eq!(
        strip_extended_prefix(Path::new(r"\\?\C:\Program Files (x86)\FFmpeg\ffmpeg.exe")),
        PathBuf::from(r"C:\Program Files (x86)\FFmpeg\ffmpeg.exe")
    );
    // The network form maps back to a plain UNC path.
    assert_eq!(
        strip_extended_prefix(Path::new(r"\\?\UNC\server\share\ffmpeg.exe")),
        PathBuf::from(r"\\server\share\ffmpeg.exe")
    );
    // Anything else is left exactly as it is.
    assert_eq!(
        strip_extended_prefix(Path::new(r"C:\plain\ffmpeg.exe")),
        PathBuf::from(r"C:\plain\ffmpeg.exe")
    );
}

#[test]
fn resolving_never_hands_back_an_extended_length_path() {
    // The end-to-end version of the above: whatever `canonicalize` does,
    // what reaches the ini has to be a path HLAE will accept.
    let dir = scratch("resolve_prefix");
    let ffmpeg = a_real_ffmpeg(&dir);
    let got = resolve_absolute(&ffmpeg.to_string_lossy()).expect("resolve");
    assert!(
        !got.to_string_lossy().starts_with(r"\?\"),
        "{} still carries the prefix",
        got.display()
    );
}

#[test]
fn our_own_ini_is_rewritten_rather_than_treated_as_untouchable() {
    // Without this the first link is permanent: change the app's FFmpeg and
    // HLAE stays pointed at the old one, with no way back through the UI and
    // a folder that usually needs administrator rights to edit by hand.
    let (_dir, hlae) = install("relink");
    let first = a_real_ffmpeg(hlae.parent().unwrap());
    write_link(&hlae, &first).expect("first link");
    assert!(
        detect(&hlae).can_link(),
        "our own file must stay correctable"
    );

    let second_dir = hlae.parent().unwrap().join("other");
    std::fs::create_dir_all(&second_dir).expect("dir");
    let second = a_real_ffmpeg(&second_dir);
    write_link(&hlae, &second).expect("relink");

    match detect(&hlae) {
        HlaeFfmpeg::Linked { target, ours, .. } => {
            assert_eq!(target, second);
            assert!(ours);
        }
        other => panic!("{:?}", other),
    }
}

#[test]
fn an_empty_or_contentless_ini_is_replaced_rather_than_protected() {
    // The rule protects a *configuration*, not a filename. A file with no
    // `Path=` in it expresses nothing, so refusing to write would strand
    // somebody behind a file that does nothing — and there is no data in it
    // to lose. A zero-length file is the case that actually turns up, from
    // an interrupted write or a hand-created placeholder.
    for body in ["", "\n\n", "; notes to self\n", "[Ffmpeg]\n"] {
        let (_dir, hlae) = install("contentless");
        let folder = hlae.parent().unwrap().join(FFMPEG_DIR);
        std::fs::write(folder.join(INI_NAME), body).expect("ini");

        assert!(
            detect(&hlae).can_link(),
            "an ini containing {:?} should not be treated as somebody's setup",
            body
        );
        let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());
        write_link(&hlae, &ffmpeg).expect("should write over a file with nothing in it");
        assert_eq!(read_target(&hlae), Some(ffmpeg));
    }
}

fn read_target(hlae: &Path) -> Option<PathBuf> {
    match detect(hlae) {
        HlaeFfmpeg::Linked { target, .. } => Some(target),
        _ => None,
    }
}

#[test]
fn a_file_without_our_header_is_still_untouchable() {
    // The distinction the rewrite rule rests on. Somebody else's file is
    // left alone however much we would like to correct it.
    let (_dir, hlae) = install("not_ours");
    let folder = hlae.parent().unwrap().join(FFMPEG_DIR);
    let theirs = "[Ffmpeg]\nPath=D:\\theirs\\ffmpeg.exe\n";
    std::fs::write(folder.join(INI_NAME), theirs).expect("ini");

    match detect(&hlae) {
        HlaeFfmpeg::Linked { ours, .. } => assert!(!ours),
        other => panic!("{:?}", other),
    }
    assert!(!detect(&hlae).can_link());

    let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());
    assert!(matches!(
        write_link(&hlae, &ffmpeg).expect_err("must refuse"),
        LinkError::AlreadyLinked { .. }
    ));
    assert_eq!(
        std::fs::read_to_string(folder.join(INI_NAME)).unwrap(),
        theirs
    );
}

#[test]
fn a_file_that_is_not_a_program_is_not_ffmpeg() {
    let dir = scratch("verify_junk");
    let fake = dir.join("ffmpeg.exe");
    std::fs::write(&fake, b"not actually a program").expect("write");
    // Named exactly right, and still not FFmpeg — which is the whole reason
    // the name is not the test.
    assert!(verify_is_ffmpeg(&fake).is_err());
    assert!(verify_is_ffmpeg(&dir.join("absent.exe")).is_err());
}

#[test]
fn a_program_not_named_ffmpeg_is_refused_without_running_it() {
    let dir = scratch("verify_not_named");
    // A real program would start if it were run: this one is a stand-in,
    // so the test is that the refusal names it and never gets to running.
    for name in ["HLAE.exe", "ffplay.exe", "setup.exe"] {
        let exe = dir.join(name);
        std::fs::write(&exe, b"MZ").expect("write");
        let why = verify_is_ffmpeg(&exe).expect_err(name);
        assert!(why.contains(name), "{why}");
        assert!(why.contains("wasn't started"), "{why}");
    }
    assert!(named_like_ffmpeg(Path::new("C:/tools/ffmpeg.exe")));
    assert!(named_like_ffmpeg(Path::new("C:/tools/FFmpeg-7.1.exe")));
    assert!(!named_like_ffmpeg(Path::new("C:/tools/ffprobe.exe")));
}

#[test]
fn a_real_ffmpeg_identifies_itself() {
    // Skipped rather than failed where FFmpeg is not installed: this asserts
    // about the environment, not the code, and CI need not have one.
    let Some(ffmpeg) = resolve_absolute("ffmpeg") else {
        eprintln!("no ffmpeg on PATH; skipping");
        return;
    };
    let banner = verify_is_ffmpeg(&ffmpeg).expect("the real thing must pass");
    assert!(
        banner.to_lowercase().starts_with("ffmpeg version"),
        "{}",
        banner
    );
}

#[test]
fn a_sibling_ffmpeg_tool_is_rejected_by_name_of_what_it_actually_is() {
    // The mistake that prompted this: ffplay.exe sits in the same folder as
    // ffmpeg.exe and is one click away in a picker. Both exist; only one can
    // record. Skipped where the tools are not installed.
    let Some(ffmpeg) = resolve_absolute("ffmpeg") else {
        eprintln!("no ffmpeg on PATH; skipping");
        return;
    };
    let ffplay = ffmpeg.with_file_name("ffplay.exe");
    if !ffplay.is_file() {
        eprintln!("no ffplay beside ffmpeg; skipping");
        return;
    }
    let why = verify_is_ffmpeg(&ffplay).expect_err("ffplay cannot record");
    assert!(
        why.to_lowercase().contains("ffplay"),
        "the message should name what it actually found: {}",
        why
    );
}

#[test]
fn an_install_carrying_the_hook_dll_has_nothing_to_say() {
    let (_dir, hlae) = install("hook_present");
    std::fs::write(hlae.parent().unwrap().join(HOOK_DLL), b"").expect("dll");
    assert_eq!(missing_hook_dll(&hlae), None);
}

#[test]
fn an_executable_with_no_hook_dll_beside_it_is_reported() {
    // The wrong exe picked in a file dialog, or a folder that is not an
    // HLAE install at all.
    let (_dir, hlae) = install("hook_absent");
    let missing = missing_hook_dll(&hlae).expect("nothing beside it");
    assert!(missing.ends_with(HOOK_DLL), "{}", missing.display());
}

#[test]
fn a_real_hlae_missing_its_dll_is_still_reported() {
    // What metadata could not catch: the executable is genuine and the
    // install is broken anyway, because antivirus quarantined the DLL or
    // somebody deleted it. The capture would fail either way, so the check
    // that matters is whether the file the pipeline passes is there.
    let (_dir, hlae) = install("hook_quarantined");
    let dll = hlae.parent().unwrap().join(HOOK_DLL);
    std::fs::write(&dll, b"").expect("dll");
    assert_eq!(missing_hook_dll(&hlae), None);

    std::fs::remove_file(&dll).expect("quarantine it");
    assert_eq!(missing_hook_dll(&hlae), Some(dll));
}

fn utf16_le_with_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

#[test]
fn a_utf16_ini_is_read_with_or_without_a_byte_order_mark() {
    // PowerShell 5.1's `>` writes this; GetPrivateProfileStringW reads it.
    let text = "[Ffmpeg]\r\nPath=C:\\J\u{f6}rg\\ffmpeg.exe\r\n";
    let want = Some(PathBuf::from("C:\\J\u{f6}rg\\ffmpeg.exe"));
    assert_eq!(parse_ini_path(&decode_ini(&utf16_le_with_bom(text))), want);
    let no_bom: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(parse_ini_path(&decode_ini(&no_bom)), want);
}

#[test]
fn a_utf16_ini_with_no_mark_and_a_non_latin_comment_up_top_is_read() {
    // Windows reads it as Unicode; an all-pairs test missed it (#1622).
    let text = "; \u{41f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{4e2d}\u{6587}\r\n[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n";
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(
        parse_ini_path(&decode_ini(&bytes)),
        Some(PathBuf::from("C:\\x\\ffmpeg.exe"))
    );
}

#[test]
fn an_ansi_ini_is_not_taken_for_utf16() {
    assert!(!looks_like_utf16_le(
        b"[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n"
    ));
    assert!(!looks_like_utf16_le(
        "; \u{41f}\u{440}\r\n[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n".as_bytes()
    ));
}

/// Off Windows the rule is Studio's own: half of the first 32 units ASCII.
#[cfg(not(windows))]
#[test]
fn off_windows_the_rule_rejects_empty_and_all_zero_input() {
    assert!(!looks_like_utf16_le(b""));
    assert!(!looks_like_utf16_le(&[0, 0, 0, 0]));
}

#[test]
fn a_utf16_ini_with_an_odd_length_reads_as_no_path_as_on_windows() {
    // Measured: Windows reads no path from one, mark or not (#1622).
    let text = "[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n";
    let mut marked = utf16_le_with_bom(text);
    marked.push(0x41);
    assert_eq!(parse_ini_path(&decode_ini(&marked)), None);
    let mut unmarked: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    unmarked.push(0x41);
    assert_eq!(parse_ini_path(&decode_ini(&unmarked)), None);
}

// Windows' own judgement of an unmarked file; off Windows the reader's rule is Studio's.
#[cfg(windows)]
#[test]
fn a_long_non_latin_comment_up_top_of_an_unmarked_utf16_ini_is_read() {
    // 40 Cyrillic letters, 80 and 600 CJK characters: more than half of the
    // first 32 units are not ASCII, and Windows still reads the file as
    // Unicode (measured).
    for comment in [
        "\u{41f}".repeat(40),
        "\u{4e2d}\u{6587}".repeat(40),
        "\u{4e2d}\u{6587}".repeat(300),
    ] {
        let text = format!("; {comment}\r\n[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n");
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(
            parse_ini_path(&decode_ini(&bytes)),
            Some(PathBuf::from("C:\\x\\ffmpeg.exe")),
            "{} units",
            text.encode_utf16().count()
        );
    }
}

#[test]
fn a_vertical_tab_or_control_character_around_the_value_is_trimmed_as_on_windows() {
    for edge in ["\u{b}", "\u{1}", "\u{1f}"] {
        assert_eq!(
            parse_ini_path(&format!("[Ffmpeg]\nPath=C:\\x\\ffmpeg.exe{edge}\n")),
            Some(PathBuf::from("C:\\x\\ffmpeg.exe")),
            "after {edge:?}"
        );
        assert_eq!(
            parse_ini_path(&format!("[Ffmpeg]\n{edge}Path={edge}C:\\x\\ffmpeg.exe\n")),
            Some(PathBuf::from("C:\\x\\ffmpeg.exe")),
            "before {edge:?}"
        );
    }
}

#[test]
fn a_no_break_space_in_the_section_name_is_not_the_ffmpeg_section() {
    assert_eq!(
        parse_ini_path("[Ffmpeg\u{a0}]\nPath=C:\\x\\ffmpeg.exe\n"),
        None
    );
}

/// What `GetPrivateProfileStringW` answers for `data`, written as an ini file.
#[cfg(windows)]
fn windows_reads(dir: &Path, name: &str, data: &[u8]) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn GetPrivateProfileStringW(
            section: *const u16,
            key: *const u16,
            default: *const u16,
            out: *mut u16,
            size: u32,
            file: *const u16,
        ) -> u32;
    }
    let file = dir.join(format!("{name}.ini"));
    std::fs::write(&file, data).expect("ini");
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let file_wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut out = vec![0u16; 2048];
    // SAFETY: every string is NUL-terminated and `out` holds `size` units.
    let len = unsafe {
        GetPrivateProfileStringW(
            wide("Ffmpeg").as_ptr(),
            wide("Path").as_ptr(),
            wide("").as_ptr(),
            out.as_mut_ptr(),
            2048,
            file_wide.as_ptr(),
        )
    } as usize;
    // Read as a C string, which is how HLAE takes it: up to the first NUL.
    let end = out[..len].iter().position(|&u| u == 0).unwrap_or(len);
    (end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&out[..end])))
}

/// The reader against Windows itself, over the cases the fixes came from
/// (`docs/hlae_ffmpeg_ini_reading.md`), so a change in Windows' judgement or
/// in the reader shows in CI.
#[cfg(windows)]
#[test]
fn the_reader_agrees_with_windows_on_every_measured_case() {
    let dir = scratch("windows_ini");
    let base = "[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n";
    let u16le =
        |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let mut marked = vec![0xFF, 0xFE];
    marked.extend(u16le(base));
    let mut marked_odd = marked.clone();
    marked_odd.push(b'A');
    let mut unmarked_odd = u16le(base);
    unmarked_odd.push(b'A');
    let long_cjk = u16le(&format!(";{}\r\n{base}", "\u{4e2d}\u{6587}".repeat(40)));
    let long_cyr = u16le(&format!("; {}\r\n{base}", "\u{41f}".repeat(40)));
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("two_bytes", b"AB".to_vec()),
        ("ansi", base.as_bytes().to_vec()),
        ("ansi_lf", base.replace("\r\n", "\n").into_bytes()),
        ("utf16_marked", marked),
        ("utf16_unmarked", u16le(base)),
        ("utf16_marked_odd", marked_odd),
        ("utf16_unmarked_odd", unmarked_odd),
        ("utf16_long_cjk", long_cjk),
        ("utf16_long_cyrillic", long_cyr),
        (
            "utf16_be",
            base.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ),
        (
            "utf8_mark_first_line",
            [&[0xEF, 0xBB, 0xBF][..], base.as_bytes()].concat(),
        ),
        (
            "utf8_cyrillic_comment",
            format!("; \u{41f}\r\n{base}").into_bytes(),
        ),
        ("lone_cr", b"[Ffmpeg]\rPath=C:\\x\\ffmpeg.exe\r".to_vec()),
        (
            "nul_in_value",
            b"[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\0junk\r\n".to_vec(),
        ),
        (
            "vt_tail",
            b"[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\x0b\r\n".to_vec(),
        ),
        (
            "ctrl_tail",
            b"[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\x01\r\n".to_vec(),
        ),
        (
            "vt_before_key",
            b"[Ffmpeg]\r\n\x0bPath=C:\\x\\ffmpeg.exe\r\n".to_vec(),
        ),
        (
            "nbsp_cp1252_tail",
            b"[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\xa0\r\n".to_vec(),
        ),
        (
            "nbsp_in_section",
            u16le("\u{feff}[Ffmpeg\u{a0}]\r\nPath=C:\\x\\ffmpeg.exe\r\n"),
        ),
    ];
    for (name, data) in cases {
        let want = windows_reads(&dir, name, &data);
        let got = parse_ini_path(&decode_ini(&data));
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn a_lone_cr_ends_a_line_as_on_windows() {
    assert_eq!(
        parse_ini_path("[Ffmpeg]\rPath=C:\\x\\ffmpeg.exe\r"),
        Some(PathBuf::from("C:\\x\\ffmpeg.exe"))
    );
}

#[test]
fn a_no_break_space_after_the_value_is_part_of_the_path() {
    assert_eq!(
        parse_ini_path("[Ffmpeg]\nPath=C:\\x\\ffmpeg.exe\u{a0}\n"),
        Some(PathBuf::from("C:\\x\\ffmpeg.exe\u{a0}"))
    );
}

#[test]
fn a_nul_inside_the_value_ends_it() {
    assert_eq!(
        parse_ini_path("[Ffmpeg]\nPath=C:\\x\\ffmpeg.exe\0junk\n"),
        Some(PathBuf::from("C:\\x\\ffmpeg.exe"))
    );
}

#[test]
fn a_utf16_big_endian_ini_reads_as_no_path_as_on_windows() {
    let mut bytes = vec![0xFE, 0xFF];
    bytes.extend(
        "[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n"
            .encode_utf16()
            .flat_map(u16::to_be_bytes),
    );
    assert_eq!(parse_ini_path(&decode_ini(&bytes)), None);
}

#[test]
fn a_utf8_byte_order_mark_spoils_only_a_section_on_the_first_line() {
    let mut first = vec![0xEF, 0xBB, 0xBF];
    first.extend(b"[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n");
    assert_eq!(parse_ini_path(&decode_ini(&first)), None);
    let mut later = vec![0xEF, 0xBB, 0xBF];
    later.extend(b"; note\r\n[Ffmpeg]\r\nPath=C:\\x\\ffmpeg.exe\r\n");
    assert_eq!(
        parse_ini_path(&decode_ini(&later)),
        Some(PathBuf::from("C:\\x\\ffmpeg.exe"))
    );
}

#[test]
fn a_utf16_ini_beside_a_bundled_binary_is_the_one_hlae_runs() {
    let target_dir = scratch("u16_target");
    let target = a_real_ffmpeg(&target_dir);
    let (_dir, hlae) = install_with_bundled_and_ini("u16", "");
    let ini = hlae.parent().unwrap().join(FFMPEG_DIR).join(INI_NAME);
    std::fs::write(
        &ini,
        utf16_le_with_bom(&format!("[Ffmpeg]\r\nPath={}\r\n", target.display())),
    )
    .expect("ini");
    match detect(&hlae) {
        HlaeFfmpeg::Linked {
            target: found,
            target_exists,
            ours,
            ..
        } => {
            assert_eq!(found, target);
            assert!(target_exists);
            assert!(!ours);
        }
        other => panic!("{:?}", other),
    }
    let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());
    assert!(matches!(
        write_link(&hlae, &ffmpeg),
        Err(LinkError::AlreadyLinked { .. })
    ));
}

#[test]
fn quotes_sections_and_unclosed_headers_read_as_windows_reads_them() {
    let path = Some(PathBuf::from("C:\\x\\ffmpeg.exe"));
    // Both quote kinds, as a matched pair only.
    assert_eq!(parse_ini_path("[Ffmpeg]\nPath='C:\\x\\ffmpeg.exe'\n"), path);
    assert_eq!(
        parse_ini_path("[Ffmpeg]\nPath=\"C:\\x\\ffmpeg.exe\"\n"),
        path
    );
    assert_eq!(
        parse_ini_path("[Ffmpeg]\nPath='C:\\x\\ffmpeg.exe\"\n"),
        Some(PathBuf::from("'C:\\x\\ffmpeg.exe\""))
    );
    assert_eq!(
        parse_ini_path("[Ffmpeg]\nPath=\"\n"),
        Some(PathBuf::from("\""))
    );
    assert_eq!(parse_ini_path("[Ffmpeg]\nPath=\"\"\n"), None);
    // Only the first [Ffmpeg] section counts.
    assert_eq!(
        parse_ini_path("[Ffmpeg]\nFoo=1\n[Other]\n[Ffmpeg]\nPath=C:\\x\\ffmpeg.exe\n"),
        None
    );
    // `[Ffmpeg` with no `]` still opens the section; extra text in it does not.
    assert_eq!(parse_ini_path("[Ffmpeg\nPath=C:\\x\\ffmpeg.exe\n"), path);
    assert_eq!(
        parse_ini_path("[Ffmpeg junk\nPath=C:\\x\\ffmpeg.exe\n"),
        None
    );
    assert_eq!(
        parse_ini_path("[ Ffmpeg ] tail\nPath=C:\\x\\ffmpeg.exe\n"),
        path
    );
}

#[test]
fn a_relative_path_is_checked_against_the_games_folder() {
    let game = scratch("relative_game");
    let tools = game.join("tools");
    std::fs::create_dir_all(&tools).expect("tools");
    std::fs::write(tools.join("ffmpeg.exe"), b"").expect("ffmpeg");
    let (_dir, hlae) =
        install_with_bundled_and_ini("relative", "[Ffmpeg]\nPath=tools\\ffmpeg.exe\n");

    // Beside hl.exe it is there; with no game folder it is looked up from
    // Studio's own folder and is not.
    match detect_in(&hlae, Some(&game)) {
        HlaeFfmpeg::Linked {
            target,
            target_exists,
            ..
        } => {
            assert!(target_exists);
            assert_eq!(target, game.join("tools\\ffmpeg.exe"));
        }
        other => panic!("{:?}", other),
    }
    assert!(!detect(&hlae).is_usable());
    // An absolute path ignores the game folder.
    let abs = a_real_ffmpeg(&game);
    std::fs::write(
        hlae.parent().unwrap().join(FFMPEG_DIR).join(INI_NAME),
        format!("[Ffmpeg]\nPath={}\n", abs.display()),
    )
    .expect("ini");
    assert!(detect_in(&hlae, Some(Path::new("C:\\elsewhere"))).is_usable());
}

#[test]
fn an_ascii_path_links_as_the_same_plain_file_as_before() {
    let (_dir, hlae) = install("link_ascii");
    let ffmpeg = a_real_ffmpeg(hlae.parent().unwrap());
    let ini = write_link(&hlae, &ffmpeg).expect("link");
    assert_eq!(std::fs::read(ini).unwrap(), ini_body(&ffmpeg).into_bytes());
}

#[test]
fn a_non_ascii_path_links_as_utf16_that_reads_back() {
    // Windows reads a file with no byte-order mark as the ANSI code page, so a
    // UTF-8 o-umlaut would be two other characters and name no file.
    let (_dir, hlae) = install("link_non_ascii");
    let folder = scratch("link_j\u{f6}rg");
    let ffmpeg = a_real_ffmpeg(&folder);
    let ini = write_link(&hlae, &ffmpeg).expect("link");
    let bytes = std::fs::read(&ini).unwrap();
    assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
    match detect(&hlae) {
        HlaeFfmpeg::Linked {
            target,
            target_exists,
            ours,
            ..
        } => {
            assert_eq!(target, ffmpeg);
            assert!(target_exists);
            assert!(ours, "our own file is still ours");
        }
        other => panic!("{:?}", other),
    }
}

// Part of #2273: a bare name was tried in the working folder before PATH.
// Cargo runs tests from the crate's folder, which holds `Cargo.toml`. The PATH
// is built here, so the runner's own PATH can't decide the result.
#[test]
fn a_bare_name_is_looked_for_on_path_not_in_the_working_folder() {
    assert!(
        Path::new("Cargo.toml").is_file(),
        "tests run from the crate's folder"
    );
    let elsewhere = scratch("path_elsewhere");
    let path = std::env::join_paths([elsewhere.to_path_buf()]).expect("PATH");
    assert_eq!(search_path_in("Cargo.toml", &path, true, None), None);
    assert_eq!(search_path_in("Cargo.toml", &path, false, None), None);
    // resolve_absolute takes a bare name to that lookup, with this machine's PATH.
    assert_eq!(resolve_absolute("Cargo.toml"), search_path("Cargo.toml"));
}

// #2423's review: an empty entry in PATH (`;;`, a trailing `;`) joined to the
// name is the bare name, which is_file looks for in the working folder; starting
// the name skips it. A relative entry is looked in, as starting the name does.
#[test]
fn an_empty_path_entry_is_not_the_working_folder() {
    assert!(
        Path::new("Cargo.toml").is_file(),
        "tests run from the crate's folder"
    );
    assert_eq!(
        search_path_in("Cargo.toml", std::ffi::OsStr::new(";"), true, None),
        None
    );
    assert_eq!(
        search_path_in("Cargo.toml", std::ffi::OsStr::new(""), false, None),
        None
    );
    let elsewhere = scratch("path_empty_entry");
    let with_empty = std::env::join_paths([elsewhere.to_path_buf(), PathBuf::new()]).expect("PATH");
    assert_eq!(search_path_in("Cargo.toml", &with_empty, true, None), None);
    assert_eq!(search_path_in("Cargo.toml", &with_empty, false, None), None);
    let with_dot =
        std::env::join_paths([elsewhere.to_path_buf(), PathBuf::new(), PathBuf::from(".")])
            .expect("PATH");
    let here = std::fs::canonicalize("Cargo.toml").expect("Cargo.toml");
    for windows in [true, false] {
        let found = search_path_in("Cargo.toml", &with_dot, windows, None).expect("found");
        assert_eq!(std::fs::canonicalize(found).expect("canonical"), here);
    }
}

// #2423's review: on Windows, starting a bare `ffmpeg` runs the `ffmpeg.exe`
// beside Studio before one on PATH (render_live_ffmpeg::can_start counts it).
#[test]
fn a_bare_name_is_found_in_studios_folder_before_path() {
    let studio = scratch("path_studio");
    let beside_studio = a_real_ffmpeg(&studio);
    let on_path = scratch("path_on_path");
    let path_exe = a_real_ffmpeg(&on_path);
    let empty = scratch("path_none");
    let no_ffmpeg = std::env::join_paths([empty.to_path_buf()]).expect("PATH");
    let with_ffmpeg = std::env::join_paths([on_path.to_path_buf()]).expect("PATH");

    let found = |path: &std::ffi::OsStr, studio_dir: Option<&Path>| {
        search_path_in("ffmpeg", path, true, studio_dir)
            .map(|p| std::fs::canonicalize(p).expect("found"))
    };
    let canon = |p: &Path| Some(std::fs::canonicalize(p).expect("canonical"));
    assert_eq!(found(&no_ffmpeg, Some(&studio)), canon(&beside_studio));
    assert_eq!(found(&with_ffmpeg, Some(&studio)), canon(&beside_studio));
    assert_eq!(found(&with_ffmpeg, Some(&empty)), canon(&path_exe));
    assert_eq!(found(&with_ffmpeg, None), canon(&path_exe));
    assert_eq!(found(&no_ffmpeg, None), None);
}

// Part of #2273: starting `ffmpeg` on Windows runs only `ffmpeg.exe`.
#[test]
fn on_windows_a_name_with_no_extension_is_found_only_as_its_exe() {
    let plain = scratch("path_plain");
    std::fs::write(plain.join("ffmpeg"), b"").expect("ffmpeg");
    let with_exe = scratch("path_exe");
    let exe = a_real_ffmpeg(&with_exe);
    let path = std::env::join_paths([plain.to_path_buf(), with_exe.to_path_buf()]).expect("PATH");

    let found = search_path_in("ffmpeg", &path, true, None).expect("ffmpeg.exe");
    assert_eq!(found.file_name(), exe.file_name());
    assert_eq!(
        search_path_in("ffmpeg.exe", &path, true, None)
            .as_deref()
            .and_then(Path::file_name),
        exe.file_name()
    );
    // Elsewhere the plain file is the program.
    assert_eq!(
        search_path_in("ffmpeg", &path, false, None)
            .as_deref()
            .and_then(Path::file_name),
        Some(std::ffi::OsStr::new("ffmpeg"))
    );

    let only_plain = std::env::join_paths([plain.to_path_buf()]).expect("PATH");
    assert_eq!(search_path_in("ffmpeg", &only_plain, true, None), None);
}
