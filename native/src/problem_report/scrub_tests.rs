//! Tests for the user name taken out of a report's text files.

use super::*;

const PROFILE: &str = r"D:\Users\Name";

fn scrub(text: &str) -> String {
    scrub_text(text, &Identity::from_profile(PROFILE))
}

#[test]
fn a_backslash_path_becomes_the_placeholder() {
    assert_eq!(
        scrub(r"saved D:\Users\Name\Videos\a.mp4"),
        r"saved %USERPROFILE%\Videos\a.mp4"
    );
}

#[test]
fn a_forward_slash_path_in_another_case_is_replaced_too() {
    assert_eq!(
        scrub("opened d:/users/NAME/Desktop/x.dem"),
        "opened %USERPROFILE%/Desktop/x.dem"
    );
}

#[test]
fn a_debug_printed_path_with_doubled_backslashes_is_replaced() {
    assert_eq!(
        scrub(r#"path: "D:\\Users\\Name\\AppData""#),
        r#"path: "%USERPROFILE%\\AppData""#
    );
}

#[test]
fn a_longer_name_that_starts_the_same_is_another_account() {
    assert_eq!(
        scrub(r"D:\Users\Names\a and D:\Users\Name.old\b"),
        r"D:\Users\<user>\a and D:\Users\<user>\b"
    );
}

#[test]
fn the_profile_itself_at_the_end_of_a_sentence_is_replaced() {
    assert_eq!(scrub(r"Home is D:\Users\Name."), "Home is %USERPROFILE%.");
}

#[test]
fn every_occurrence_on_a_line_is_replaced() {
    assert_eq!(
        scrub(r"D:\Users\Name\a -> D:/Users/name/b"),
        r"%USERPROFILE%\a -> %USERPROFILE%/b"
    );
}

#[test]
fn text_around_non_ascii_letters_survives() {
    assert_eq!(
        scrub(r"Spieler Jürgen in D:\Users\Name\dod — ok"),
        r"Spieler Jürgen in %USERPROFILE%\dod — ok"
    );
}

#[test]
fn a_non_ascii_user_name_matches_in_any_case() {
    assert_eq!(
        scrub_text(
            r"D:\USERS\JOSÉ\x",
            &Identity::from_profile(r"D:\Users\josé")
        ),
        r"%USERPROFILE%\x"
    );
}

#[test]
fn a_profile_that_is_only_a_drive_replaces_nothing() {
    let text = r"C:\Games\x and D:\Users\Other\y";
    assert_eq!(scrub_text(text, &Identity::from_profile(r"D:\")), text);
    assert_eq!(scrub_text(text, &Identity::from_profile("")), text);
}

#[test]
fn player_names_and_steam_ids_are_kept() {
    let line = "m00cat (STEAM_0:1:6155141) killed Name";
    assert_eq!(scrub(line), line);
}

#[test]
fn a_name_outside_a_folder_path_is_left_for_the_next_pass() {
    let line = r"[hooks] spray: built name_teamwork.png; clip wh_ply3_m1_h1_Name_r10_6k_10.0.avi";
    assert_eq!(scrub(line), line);
}

// The shapes below are taken from real logs, with a made-up name.

#[test]
fn studios_relative_viewdemo_path_is_replaced() {
    assert_eq!(
        scrub(
            r#"[preview] in place: sent "viewdemo "../../../../../../Users/Name/Downloads/scrim.dem"" to the running game"#
        ),
        r#"[preview] in place: sent "viewdemo "../../../../../../%USERPROFILE%/Downloads/scrim.dem"" to the running game"#
    );
}

#[test]
fn a_relative_path_after_the_games_folder_is_replaced() {
    assert_eq!(
        scrub(
            r"Analysis server: the game asked for C:\Program Files (x86)\Steam\steamapps\common\Half-Life\dod\../../../../../../Users/Name/Downloads/a.dem"
        ),
        r"Analysis server: the game asked for C:\Program Files (x86)\Steam\steamapps\common\Half-Life\dod\../../../../../../%USERPROFILE%/Downloads/a.dem"
    );
}

#[test]
fn a_hook_line_with_an_unquoted_relative_path_is_replaced() {
    assert_eq!(
        scrub(r"remote: Studio ran viewdemo ../../../../../../Users/name/Downloads/x"),
        r"remote: Studio ran viewdemo ../../../../../../%USERPROFILE%/Downloads/x"
    );
}

#[test]
fn a_path_with_its_drive_taken_off_is_replaced() {
    assert_eq!(
        scrub(r"fast_load: load /Users/Name/AppData/Local/Temp/x.dem"),
        r"fast_load: load /%USERPROFILE%/AppData/Local/Temp/x.dem"
    );
}

#[test]
fn a_json_path_with_doubled_backslashes_and_no_drive_is_replaced() {
    assert_eq!(
        scrub(r#"{"out":"\\Users\\Name\\Videos"}"#),
        r#"{"out":"\\%USERPROFILE%\\Videos"}"#
    );
}

#[test]
fn a_url_encoded_path_is_replaced() {
    assert_eq!(
        scrub("file=C%3A%5CUsers%5CName%5Cx and %2fusers%2fname%2fy"),
        "file=C%3A%5C%USERPROFILE%%5Cx and %2f%USERPROFILE%%2fy"
    );
}

#[test]
fn msys_wsl_unc_and_long_path_forms_are_replaced() {
    assert_eq!(scrub("/c/Users/Name/x"), "/c/%USERPROFILE%/x");
    assert_eq!(scrub("/mnt/c/Users/Name/x"), "/mnt/c/%USERPROFILE%/x");
    assert_eq!(scrub(r"\\?\D:\Users\Name\x"), r"\\?\%USERPROFILE%\x");
    assert_eq!(scrub(r"\\PC\c$\Users\Name\x"), r"\\PC\c$\%USERPROFILE%\x");
    assert_eq!(
        scrub(r"\Device\HarddiskVolume3\Users\Name\x"),
        r"\Device\HarddiskVolume3\%USERPROFILE%\x"
    );
}

#[test]
fn a_path_without_a_separator_before_users_is_replaced() {
    assert_eq!(
        scrub(r#""Users/Name/Downloads""#),
        r#""%USERPROFILE%/Downloads""#
    );
}

#[test]
fn a_path_flattened_into_a_folder_name_is_replaced() {
    assert_eq!(
        scrub(r"Temp\claude\c--Users-Name-Repos-x\scratch"),
        r"Temp\claude\c--%USERPROFILE%-Repos-x\scratch"
    );
}

#[test]
fn the_short_name_is_replaced_with_its_drive() {
    let identity = Identity {
        short_name: Some("NAMESO~1".to_string()),
        ..Identity::from_profile(r"D:\Users\Name Someone")
    };
    assert_eq!(
        scrub_text(r"temp D:\Users\NAMESO~1\AppData\Local\Temp\x", &identity),
        r"temp %USERPROFILE%\AppData\Local\Temp\x"
    );
    assert_eq!(
        scrub_text(r"D:\Users\Name Someone\x", &identity),
        r"%USERPROFILE%\x"
    );
}

#[test]
fn another_accounts_profile_name_becomes_user() {
    assert_eq!(
        scrub(r"D:\Users\Other\Desktop\a.dem"),
        r"D:\Users\<user>\Desktop\a.dem"
    );
    assert_eq!(scrub(r"D:\Users\Other Person\x"), r"D:\Users\<user>\x");
    assert_eq!(
        scrub(r"home is D:\Users\other."),
        r"home is D:\Users\<user>."
    );
    assert_eq!(scrub(r"D:\Users\other is gone"), r"D:\Users\<user> is gone");
}

#[test]
fn a_users_folder_that_is_not_the_profiles_folder_is_kept() {
    for text in [
        "https://github.com/users/someone/projects",
        r"D:\Games\dod\users\maps\x.bsp",
        "group:users/admins",
    ] {
        assert_eq!(scrub(text), text);
    }
}

#[test]
fn another_account_after_a_share_msys_or_long_path_root_becomes_user() {
    assert_eq!(scrub(r"\\PC\c$\Users\Other\x"), r"\\PC\c$\Users\<user>\x");
    assert_eq!(scrub("/mnt/c/Users/Other/x"), "/mnt/c/Users/<user>/x");
    assert_eq!(scrub(r"\\?\D:\Users\Other\x"), r"\\?\D:\Users\<user>\x");
    assert_eq!(
        scrub("D%3A%5CUsers%5COther%5Cx"),
        "D%3A%5CUsers%5C<user>%5Cx"
    );
}

#[test]
fn all_users_at_the_end_of_a_sentence_is_kept() {
    let text = r"It is in D:\Users\All Users.";
    assert_eq!(scrub(text), text);
}

#[test]
fn shared_profile_folders_are_kept() {
    let text = r"D:\Users\Public\a D:\Users\Default\b D:\Users\All Users\c D:\Users\Default User\d";
    assert_eq!(scrub(text), text);
}

#[test]
fn a_profile_outside_users_is_replaced_without_its_drive_and_relative() {
    let identity = Identity::from_profile(r"E:\Profiles\Jane");
    let cases = [
        (r"E:\Profiles\Jane\x", r"%USERPROFILE%\x"),
        (
            "load /Profiles/Jane/AppData/x.dem",
            "load /%USERPROFILE%/AppData/x.dem",
        ),
        (
            r"dod\../../../Profiles/jane/Downloads/a.dem",
            r"dod\../../../%USERPROFILE%/Downloads/a.dem",
        ),
        (
            r#"{"p":"\\Profiles\\JANE\\x"}"#,
            r#"{"p":"\\%USERPROFILE%\\x"}"#,
        ),
        ("Profiles%5CJane%5Cx", "%USERPROFILE%%5Cx"),
        (
            r"Temp\c--Profiles-Jane-Repos\x",
            r"Temp\c--%USERPROFILE%-Repos\x",
        ),
    ];
    for (text, want) in cases {
        assert_eq!(scrub_text(text, &identity), want, "{text}");
    }
}

#[test]
fn another_account_beside_a_profile_outside_users_becomes_user() {
    let identity = Identity {
        home_short: Some("PROFIL~1".to_string()),
        ..Identity::from_profile(r"E:\Corp\Profiles\Jane")
    };
    for (text, want) in [
        (
            r"E:\Corp\Profiles\Other\x and E:\Corp\Profiles\Janet\x",
            r"E:\Corp\Profiles\<user>\x and E:\Corp\Profiles\<user>\x",
        ),
        (
            "e:/corp//PROFILES/Other One/x",
            "e:/corp//PROFILES/<user>/x",
        ),
        (
            r#"{"p":"E:\\Corp\\Profiles\\Other"}"#,
            r#"{"p":"E:\\Corp\\Profiles\\<user>"}"#,
        ),
        (
            "E%3A%5CCorp%5CProfiles%5COther%5Cx",
            "E%3A%5CCorp%5CProfiles%5C<user>%5Cx",
        ),
        (
            "/mnt/e/Corp/Profiles/Other/x",
            "/mnt/e/Corp/Profiles/<user>/x",
        ),
        (
            r"\\BOX7\e$\Corp\Profiles\Other\x",
            r"\\BOX7\e$\Corp\Profiles\<user>\x",
        ),
        (r"E:\Corp\PROFIL~1\OTHER~1\x", r"E:\Corp\PROFIL~1\<user>\x"),
        (
            "/e/Corp/Profiles/Jane/x, /e/Corp/Profiles/Other",
            "/e/Corp/%USERPROFILE%/x, /e/Corp/Profiles/<user>",
        ),
    ] {
        assert_eq!(scrub_text(text, &identity), want, "{text}");
    }
    for (profile, text, want) in [
        (
            r"\\server\home\jane",
            r"\\server\home\other\x",
            r"\\server\home\<user>\x",
        ),
        (
            r"D:\Corp\Users\Jane",
            r"D:\Corp\Users\Other\x",
            r"D:\Corp\Users\<user>\x",
        ),
        (
            r"D:\Users\Corp\Jane",
            r"D:\Users\Corp\Other\x, D:\Users\Other\x",
            r"D:\Users\Corp\<user>\x, D:\Users\<user>\x",
        ),
        (
            r"\\server\home\jane",
            r"\\?\UNC\server\home\other\x",
            r"\\?\UNC\server\home\<user>\x",
        ),
        (
            r"\\server\home\jane",
            r#"{"p":"\\\\server\\home\\other"} smb://server/home/other/x"#,
            r#"{"p":"\\\\server\\home\\<user>"} smb://server/home/<user>/x"#,
        ),
        (
            r"E:\User Profiles\Jane",
            "file:///E:/User%20Profiles/Other/x",
            "file:///E:/User%20Profiles/<user>/x",
        ),
        (
            r"\\server\home\jane",
            r"-I\\server\home\other",
            r"-I\\server\home\<user>",
        ),
        (
            r"\\?\UNC\server\home\jane",
            r"\\server\home\other\x",
            r"\\server\home\<user>\x",
        ),
        (
            r"\\?\E:\Profiles\Jane",
            r"E:\Profiles\Other\x",
            r"E:\Profiles\<user>\x",
        ),
    ] {
        let identity = Identity::from_profile(profile);
        assert_eq!(scrub_text(text, &identity), want, "{text}");
    }
}

#[test]
fn a_folder_that_is_no_account_beside_a_profile_outside_users_stays() {
    for (profile, texts) in [
        (
            r"E:\Profiles\Jane",
            [
                r"E:\Profiles\Public\x E:\Profiles\Default\y",
                // Nothing says that this is the profiles folder.
                r"/profiles/other/x dod\profiles\other\x",
                r"F:\Profiles\Other\x E:\Games\Profiles\Other\x",
                r"E:\Profiles E:\Profiles\ E:\Profiles2\Other\x E:\Profiles\..\x E:\Profiles\.\x",
            ],
        ),
        // The same folders in the middle of a path.
        (
            r"\\server\home\jane",
            [
                r#"{"p":"D:\\Games\\server\\home\\maps"}"#,
                r"C:\\server\\home\\maps\\x",
                r"C:\server\home\x \server\home\maps",
                r"x\UNC\server\home\maps",
            ],
        ),
        // Right on a drive or a share, any program's folder is beside it.
        (
            r"E:\Jane",
            [
                r"E:\Games\x E:\\Games\\x",
                r"E:\Users.old\x",
                "/e/Games/x",
                r"\\BOX7\e$\Games",
            ],
        ),
        (
            r"\\server\jane",
            [
                r"\\server\games\x",
                r"\\server\x",
                "//server/games",
                r"C:\server\x",
            ],
        ),
    ] {
        let identity = Identity::from_profile(profile);
        for text in texts {
            assert_eq!(scrub_text(text, &identity), text);
        }
    }
    let identity = Identity::from_profile(r"E:\Profiles\Jane");
    assert_eq!(scrub_text("jane said hi", &identity), "jane said hi");
}

#[test]
fn a_profile_outside_users_takes_its_short_name_with_its_drive() {
    let identity = Identity {
        short_name: Some("JANESO~1".to_string()),
        ..Identity::from_profile(r"E:\Profiles\Jane Someone")
    };
    assert_eq!(
        scrub_text(r"temp E:\Profiles\JANESO~1\Temp\x", &identity),
        r"temp %USERPROFILE%\Temp\x"
    );
}

#[test]
fn a_one_letter_folder_before_users_is_not_a_drive() {
    for text in [
        r"D:/x/users/maps/y",
        r"D:\Games\x\users\maps\y",
        "a/b/users/c",
    ] {
        assert_eq!(scrub(text), text);
    }
    assert_eq!(scrub(r#""/c/Users/Other/x""#), r#""/c/Users/<user>/x""#);
    assert_eq!(scrub("cd /mnt/d/Users/Other"), "cd /mnt/d/Users/<user>");
}

#[test]
fn a_flattened_path_hides_a_name_with_a_dot_or_a_space() {
    for (profile, text, want) in [
        (
            r"D:\Users\john.smith",
            r"Temp\c--Users-john-smith-Repos-x",
            r"Temp\c--%USERPROFILE%-Repos-x",
        ),
        (
            r"D:\Users\Jane Someone",
            r"Temp\c--Users-Jane-Someone-Repos-x",
            r"Temp\c--%USERPROFILE%-Repos-x",
        ),
    ] {
        assert_eq!(scrub_text(text, &Identity::from_profile(profile)), want);
    }
    // Only after a flattened lead: a path keeps a different account.
    assert_eq!(
        scrub_text(
            r"D:\Users\john-smith\x",
            &Identity::from_profile(r"D:\Users\john.smith")
        ),
        r"D:\Users\<user>\x"
    );
}

#[test]
fn a_url_encoded_name_with_a_space_is_replaced_without_a_drive() {
    let identity = Identity::from_profile(r"D:\Users\Jane Someone");
    assert_eq!(
        scrub_text("GET /Users/Jane%20Someone/x", &identity),
        "GET /%USERPROFILE%/x"
    );
    assert_eq!(
        scrub_text("D%3A%5CUsers%5CJane%20Someone%5Cx", &identity),
        "D%3A%5C%USERPROFILE%%5Cx"
    );
}

#[test]
fn another_account_after_a_cygwin_wsl_url_host_or_flag_drive_becomes_user() {
    for (text, want) in [
        ("/cygdrive/c/Users/Other/x", "/cygdrive/c/Users/<user>/x"),
        (
            r"\\wsl.localhost\Ubuntu\mnt\c\Users\Other\x",
            r"\\wsl.localhost\Ubuntu\mnt\c\Users\<user>\x",
        ),
        ("file:///c/Users/Other/x", "file:///c/Users/<user>/x"),
        ("nas:/c/Users/Other/x", "nas:/c/Users/<user>/x"),
        ("gcc -I/c/Users/Other/inc", "gcc -I/c/Users/<user>/inc"),
    ] {
        assert_eq!(scrub(text), want, "{text}");
    }
    assert_eq!(scrub("D:/x/users/maps/y"), "D:/x/users/maps/y");
}

#[test]
fn a_profile_folders_short_name_is_replaced_too() {
    let identity = Identity {
        home_short: Some("USERPR~1".to_string()),
        ..Identity::from_profile(r"E:\UserProfiles\Jane")
    };
    assert_eq!(
        scrub_text(r"temp E:\USERPR~1\Jane\AppData\Local\Temp\x", &identity),
        r"temp %USERPROFILE%\AppData\Local\Temp\x"
    );
}

#[test]
fn a_deeper_profiles_drive_stays_before_its_folder() {
    let identity = Identity::from_profile(r"E:\Corp\Profiles\Jane");
    assert_eq!(
        scrub_text(r"E:\Profiles\Jane\x", &identity),
        r"E:\%USERPROFILE%\x"
    );
    assert_eq!(
        scrub_text(r"E:\Corp\Profiles\Jane\x", &identity),
        r"%USERPROFILE%\x"
    );
}

#[test]
fn a_multi_byte_character_right_before_a_driveless_path_does_not_panic() {
    assert_eq!(scrub(r"日\Users\Name\x"), r"日\%USERPROFILE%\x");
    assert_eq!(scrub("demos 😀/users/name/x"), "demos 😀/%USERPROFILE%/x");
    assert_eq!(
        scrub_text(
            r"日\Profiles\Jane\x",
            &Identity::from_profile(r"E:\Profiles\Jane")
        ),
        r"日\%USERPROFILE%\x"
    );
}

#[test]
fn a_profile_right_on_a_drive_is_replaced_in_its_other_drive_forms() {
    let identity = Identity::from_profile(r"E:\Jane");
    for (text, want) in [
        ("E%3A%5CJane%5Cx", "%USERPROFILE%%5Cx"),
        ("/e/Jane/x", "/%USERPROFILE%/x"),
        ("/mnt/e/Jane/x", "/mnt/%USERPROFILE%/x"),
        (r"Temp\e--Jane-Repos-x", r"Temp\%USERPROFILE%-Repos-x"),
        (r"\\BOX\e$\Jane\x", r"\\BOX\%USERPROFILE%\x"),
        (r"E:\Jane\x", r"%USERPROFILE%\x"),
        (r"E:\Janet\x", r"E:\Janet\x"),
    ] {
        assert_eq!(scrub_text(text, &identity), want, "{text}");
    }
}

#[test]
fn an_upper_cased_url_encoded_non_ascii_name_is_replaced() {
    let identity = Identity::from_profile(r"D:\Users\José");
    assert_eq!(
        scrub_text("GET /USERS/JOS%C3%89/x and /users/jos%c3%a9/y", &identity),
        "GET /%USERPROFILE%/x and /%USERPROFILE%/y"
    );
}

#[test]
fn a_variable_or_a_bare_users_folder_is_kept() {
    let text = r"D:\Users\%USERNAME%\x and D:\Users\ and the users said hi";
    assert_eq!(scrub(text), text);
}

#[test]
fn a_long_run_of_separators_takes_no_longer_by_its_length() {
    // It took minutes when each of them looked back over all before it.
    let runs = ["/".repeat(1 << 20), "%5C".repeat(1 << 18)];
    let started = std::time::Instant::now();
    for profile in [r"D:\Users\Name", r"E:\Profiles\Jane", r"\\server\home\jane"] {
        for run in &runs {
            assert!(scrub_text(run, &Identity::from_profile(profile)) == *run);
        }
    }
    let secs = started.elapsed().as_secs_f64();
    assert!(secs < 30.0, "{secs}");
}
