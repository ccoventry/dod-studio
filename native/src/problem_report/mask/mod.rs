//! Masks the Windows account in a crash dump a problem report attaches
//! (#934), and the PC name and Steam sign-ins in its text files
//! ([`mask_text`], #2156).
//!
//! A dump is binary: a longer replacement would shift every offset after
//! it, so what is hidden is overwritten with as many `x`s instead and the
//! file keeps its length. Hidden, in both the 8-bit and the UTF-16 forms
//! Windows keeps text in, at any offset:
//! - the values of the environment variables that name the account, the PC
//!   or the Steam sign-in ([`variables`]);
//! - the profile folder's name (its 8.3 short name, ANSI, case and
//!   URL-encoded forms) after `Users`, after the folder a profile kept
//!   elsewhere sits in (`E:\Profiles\<name>`, or its short name), after the
//!   drive a profile kept right on it sits on, or after this PC's name
//!   (`<PC>\<name>`), with any run of `\`, `/`, `%5C` or `%2F` between, or
//!   flattened into one folder name (`c--Users-<name>-`); and before
//!   `@<PC>` ([`paths`]);
//! - this PC's name and every Steam sign-in (those this PC remembers and
//!   the one the dump's own `SteamUser=` names) as words of their own, when
//!   they are long enough not to turn up by chance; a shorter PC name only
//!   as a share's host (`\\PC\share`); never as a module's name
//!   (`client.dll`) ([`words`]).
//!
//! Like the text scrub ([`super::scrub`]), the user name is masked only in
//! a path or a variable, never as a bare word (#934's decisions). A PC name
//! or sign-in glued to an ASCII letter, digit, `-` or `_` is not a word of
//! its own and stays, and so does a short sign-in outside its variables
//! (#1621: the dialog's privacy line says so).

mod paths;
mod units;
mod variables;
mod words;

use super::identity::Identity;
use paths::{PathTargets, mask_profile_paths};
use units::{Units, Width};
use variables::mask_account_variables;
use words::{Word, mask_words};

const WIDTHS: [Width; 2] = [Width::Narrow, Width::Wide];

/// How often a pass over a dump reports how far it is.
const PROGRESS_STEP_BYTES: usize = 1024 * 1024;

/// The passes [`mask_bytes_with_progress`] makes over a dump: variables,
/// paths and words, each once per code-unit width.
const MASK_PASSES: usize = 6;

/// Reports how far a pass over a dump is, at most every
/// [`PROGRESS_STEP_BYTES`].
struct Ticker<'a> {
    progress: &'a mut dyn FnMut(f64),
    /// Which pass this is, of [`MASK_PASSES`].
    pass: usize,
    len: f64,
    next: usize,
}

impl<'a> Ticker<'a> {
    fn new(progress: &'a mut dyn FnMut(f64), pass: usize, len: usize) -> Self {
        Self {
            progress,
            pass,
            len: len.max(1) as f64,
            next: 0,
        }
    }

    fn at(&mut self, at: usize) {
        if at >= self.next {
            (self.progress)((self.pass as f64 + at as f64 / self.len) / MASK_PASSES as f64);
            self.next = at + PROGRESS_STEP_BYTES;
        }
    }
}

/// Masks `identity`'s account in a crash dump's bytes (see the module's
/// comment), keeping the file's length so nothing after a mask moves.
/// Returns how many places were masked.
pub fn mask_bytes(bytes: &mut [u8], identity: &Identity) -> usize {
    mask_bytes_with_progress(bytes, identity, &mut |_| {})
}

/// [`mask_bytes`] over a text file's UTF-8, for the logs and the report's
/// own text (#2156): a UNC path names this PC (`\\PC\share`) and a log can
/// name a Steam sign-in, so the identity list a dump is masked for covers
/// the text files too. The ANSI forms are left out, since the text is
/// UTF-8 and their bytes could match the middle of another character. A
/// variable's value cut at its longest can end mid-character, so a broken
/// character comes back as U+FFFD.
///
/// A log names demos, maps and players, any of which can be the same word
/// as the PC name or a sign-in, so in text ([`Mode::Text`]) a PC name or
/// sign-in is masked only where it names the PC or the account: a whole
/// folder or a share's host in a path, the PC in `PC\user`, after `@`, or
/// after a user, account, login, computer or host label (or `User name`,
/// `Host Name`); and a variable's value ends at a blank, `&`, `;`, `,` or a
/// quote, as in a URL or a sentence, or at its closing quote when quoted
/// (#2156 and #2193 reviews).
pub fn mask_text(text: String, identity: &Identity) -> String {
    let text_identity = Identity {
        ansi_name: None,
        home_ansi: None,
        ..identity.clone()
    };
    let mut bytes = text.into_bytes();
    mask_in_mode(&mut bytes, &text_identity, Mode::Text, &mut |_| {});
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// What is being masked: a crash dump's memory or a text file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// A crash dump: a PC name or sign-in is masked wherever it is a word
    /// of its own, and a variable's value runs to a control character.
    Dump,
    /// A log or the report's text ([`mask_text`]).
    Text,
}

/// The words the word pass masks: this PC's name and every Steam sign-in,
/// those `identity` remembers and `from_dump`, each once.
fn words_for(identity: &Identity, from_dump: &[String], width: Width) -> Vec<Word> {
    let mut sign_ins: Vec<&str> = Vec::new();
    for login in identity.steam_logins.iter().chain(from_dump) {
        if !sign_ins.iter().any(|s| s.eq_ignore_ascii_case(login)) {
            sign_ins.push(login);
        }
    }
    identity
        .computer_name
        .as_deref()
        .and_then(|pc| Word::pc_name(pc, width))
        .into_iter()
        .chain(sign_ins.into_iter().filter_map(|s| Word::sign_in(s, width)))
        .collect()
}

/// [`mask_bytes`], calling `progress` with the share done (0 to 1) every
/// [`PROGRESS_STEP_BYTES`] of each pass and at the end, so a report's
/// progress bar moves meanwhile. Measured 2026-12-04 in release builds,
/// twice, beside dev's code on the same PC: a real 44 MB game dump took
/// 1.2 s on both, then 2.4 s against dev's 2.5 s on a busier PC; 64 MiB of
/// mixed bytes took within 5% of dev, except a profile outside `Users`
/// with a short PC name (two more leads), about 35% longer. Each pass
/// skips an offset on its first unit.
///
/// The variables go first in both widths, so a sign-in the dump's own
/// `SteamUser=` holds is masked as a word in both. The paths go before the
/// words: a PC name or sign-in that is also the folder a name hangs off
/// (`Users`) would otherwise hide that folder from the path pass.
pub fn mask_bytes_with_progress(
    bytes: &mut [u8],
    identity: &Identity,
    progress: &mut dyn FnMut(f64),
) -> usize {
    mask_in_mode(bytes, identity, Mode::Dump, progress)
}

/// [`mask_bytes_with_progress`] for a dump or a text file ([`Mode`]).
fn mask_in_mode(
    bytes: &mut [u8],
    identity: &Identity,
    mode: Mode,
    progress: &mut dyn FnMut(f64),
) -> usize {
    let len = bytes.len();
    let mut masked = 0;
    let mut pass = 0usize;
    let mut from_dump: Vec<String> = Vec::new();
    for width in WIDTHS {
        let mut units = Units {
            bytes: &mut *bytes,
            width,
        };
        let found = mask_account_variables(
            &mut units,
            mode,
            &mut Ticker::new(&mut *progress, pass, len),
        );
        masked += found.count;
        for login in found.steam_logins {
            if !from_dump.iter().any(|l| l.eq_ignore_ascii_case(&login)) {
                from_dump.push(login);
            }
        }
        pass += 1;
    }
    for width in WIDTHS {
        let mut units = Units {
            bytes: &mut *bytes,
            width,
        };
        masked += mask_profile_paths(
            &mut units,
            &PathTargets::new(identity, width),
            &mut Ticker::new(&mut *progress, pass, len),
        );
        pass += 1;
        masked += mask_words(
            &mut units,
            &words_for(identity, &from_dump, width),
            mode,
            &mut Ticker::new(&mut *progress, pass, len),
        );
        pass += 1;
    }
    progress(1.0);
    masked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Identity {
        Identity::from_profile(r"D:\Users\Name")
    }

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_dump_keeps_its_length_and_loses_the_name_in_narrow_paths() {
        let mut bytes = b"\x00\x01D:\\Users\\name\\AppData\x00tail".to_vec();
        let before = bytes.len();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        assert_eq!(bytes.len(), before);
        assert_eq!(&bytes, b"\x00\x01D:\\Users\\xxxx\\AppData\x00tail");
    }

    #[test]
    fn a_dump_loses_the_name_in_utf16_paths_at_an_odd_offset() {
        let mut bytes = vec![0xAB];
        bytes.extend(wide("d:/users/NAME/x"));
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        let mut expected = vec![0xAB];
        expected.extend(wide("d:/users/xxxx/x"));
        assert_eq!(bytes, expected);
    }

    #[test]
    fn a_dump_loses_the_name_in_homepath_and_username() {
        let mut bytes = wide("HOMEDRIVE=D:\0HOMEPATH=\\Users\\Name\0USERNAME=name\0");
        assert_eq!(mask_bytes(&mut bytes, &identity()), 2);
        assert_eq!(
            bytes,
            wide("HOMEDRIVE=D:\0HOMEPATH=\\Users\\xxxx\0USERNAME=xxxx\0")
        );
    }

    #[test]
    fn a_json_path_with_doubled_backslashes_is_masked() {
        let mut bytes = br#"{"dir":"D:\\Users\\Name\\AppData"}"#.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        assert_eq!(&bytes, br#"{"dir":"D:\\Users\\xxxx\\AppData"}"#);
    }

    #[test]
    fn a_path_with_no_separator_before_users_is_masked() {
        let mut bytes = b"\x07Users/Name/Downloads/scrim.dem".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        assert_eq!(&bytes, b"\x07Users/xxxx/Downloads/scrim.dem");
    }

    #[test]
    fn account_pc_and_steam_variables_are_masked_in_both_widths() {
        let block = "COMPUTERNAME=DESK-7\0userdomain=DESK-7\0LOGONSERVER=\\\\DESK-7\0\
                     USERDOMAIN_ROAMINGPROFILE=DESK-7\0SteamUser=login1\0SteamAppUser=login1\0PATH=C:\\x\0";
        let masked = "COMPUTERNAME=xxxxxx\0userdomain=xxxxxx\0LOGONSERVER=xxxxxxxx\0\
                      USERDOMAIN_ROAMINGPROFILE=xxxxxx\0SteamUser=xxxxxx\0SteamAppUser=xxxxxx\0PATH=C:\\x\0";
        let mut narrow = block.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &Identity::default()), 6);
        assert_eq!(narrow, masked.as_bytes());
        let mut utf16 = wide(block);
        assert_eq!(mask_bytes(&mut utf16, &Identity::default()), 6);
        assert_eq!(utf16, wide(masked));
    }

    #[test]
    fn a_long_pc_name_is_masked_as_a_word_in_both_widths() {
        let ident = Identity {
            computer_name: Some("DESKTOP-A1B2C3D".to_string()),
            ..identity()
        };
        let mut narrow = b"host desktop-a1b2c3d up; DESKTOP-A1B2C3DX kept".to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 1);
        assert_eq!(&narrow, b"host xxxxxxxxxxxxxxx up; DESKTOP-A1B2C3DX kept");
        let mut utf16 = wide(r"\\DESKTOP-A1B2C3D\share");
        assert_eq!(mask_bytes(&mut utf16, &ident), 1);
        assert_eq!(utf16, wide(r"\\xxxxxxxxxxxxxxx\share"));
    }

    #[test]
    fn a_short_or_everyday_pc_name_leaves_module_names_alone() {
        let text = "GameUI.dll steamclient.dll PC load game steam";
        for pc in ["PC", "GAME", "STEAM"] {
            let ident = Identity {
                computer_name: Some(pc.to_string()),
                ..identity()
            };
            let mut narrow = text.as_bytes().to_vec();
            assert_eq!(mask_bytes(&mut narrow, &ident), 0, "{pc}");
            assert_eq!(narrow, text.as_bytes());
            let mut utf16 = wide(text);
            assert_eq!(mask_bytes(&mut utf16, &ident), 0, "{pc}");
        }
    }

    #[test]
    fn a_short_pc_name_is_still_masked_in_its_variables() {
        let ident = Identity {
            computer_name: Some("PC".to_string()),
            ..identity()
        };
        let mut bytes = b"COMPUTERNAME=PC\0USERDOMAIN=PC\0GameUI.dll".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 2);
        assert_eq!(&bytes, b"COMPUTERNAME=xx\0USERDOMAIN=xx\0GameUI.dll");
    }

    #[test]
    fn domain_and_remote_desktop_variables_are_masked() {
        let mut bytes = b"USERDNSDOMAIN=CORP.EXAMPLE\0CLIENTNAME=HOME-LAPTOP\0".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &Identity::default()), 2);
        assert_eq!(
            &bytes,
            b"USERDNSDOMAIN=xxxxxxxxxxxx\0CLIENTNAME=xxxxxxxxxxx\0"
        );
    }

    #[test]
    fn the_short_name_is_masked() {
        let ident = Identity {
            short_name: Some("NAMESO~1".to_string()),
            ..Identity::from_profile(r"D:\Users\Name Someone")
        };
        let mut bytes = wide(r"D:\Users\NAMESO~1\AppData\Local\Temp");
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(bytes, wide(r"D:\Users\xxxxxxxx\AppData\Local\Temp"));
    }

    #[test]
    fn a_non_ascii_name_is_masked_in_its_ansi_form_and_in_utf16_any_case() {
        let ident = Identity {
            ansi_name: Some(b"Jos\xE9".to_vec()),
            ..Identity::from_profile(r"D:\Users\José")
        };
        let mut ansi = b"D:\\Users\\Jos\xE9\\x".to_vec();
        assert_eq!(mask_bytes(&mut ansi, &ident), 1);
        assert_eq!(&ansi, b"D:\\Users\\xxxx\\x");
        let mut upper = wide(r"D:\USERS\JOSÉ\x");
        assert_eq!(mask_bytes(&mut upper, &ident), 1);
        assert_eq!(upper, wide(r"D:\USERS\xxxx\x"));
    }

    #[test]
    fn the_name_as_a_bare_word_is_kept() {
        let mut bytes = b"spray name_teamwork.png".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, b"spray name_teamwork.png");
    }

    #[test]
    fn masking_reports_its_progress_up_to_the_end() {
        // 3 MiB: each pass reports a few times on the way, not only at its end.
        let mut bytes = vec![b'.'; 3 * PROGRESS_STEP_BYTES];
        let mut seen = Vec::new();
        mask_bytes_with_progress(&mut bytes, &identity(), &mut |share| seen.push(share));
        assert!(seen.len() > 2 * MASK_PASSES, "{}", seen.len());
        assert!(seen.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(seen.last().copied(), Some(1.0));
    }

    #[test]
    fn a_profile_outside_users_is_masked_after_its_own_folder_in_both_widths() {
        let ident = Identity::from_profile(r"E:\Profiles\Jane");
        let text = r"E:\Profiles\Jane\x /profiles/JANE/y ..\Profiles\jane\z";
        let want = r"E:\Profiles\xxxx\x /profiles/xxxx/y ..\Profiles\xxxx\z";
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 3);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &ident), 3);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_url_encoded_or_flattened_path_is_masked_in_both_widths() {
        let text = "f=C%3A%5CUsers%5CName%5Cx g=%2fusers%2F%2fname h=c--Users-Name-Repos";
        let want = "f=C%3A%5CUsers%5Cxxxx%5Cx g=%2fusers%2F%2fxxxx h=c--Users-xxxx-Repos";
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &identity()), 3);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &identity()), 3);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_users_word_that_is_not_a_flattened_path_is_kept() {
        let text = b"users-Name and c---Users--Name and Users-Name";
        let mut bytes = text.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, text);
    }

    #[test]
    fn a_short_pc_name_is_masked_as_a_shares_host_only() {
        let ident = Identity {
            computer_name: Some("BOX7".to_string()),
            ..identity()
        };
        let text = r"\\BOX7\share //box7/c$ BOX7 xBOX7 \\BOX7X\s";
        let want = r"\\xxxx\share //xxxx/c$ BOX7 xBOX7 \\BOX7X\s";
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 2);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &ident), 2);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn the_steam_sign_in_is_masked_as_a_word_outside_its_variables() {
        let ident = Identity {
            steam_logins: vec![
                "fraglord77".to_string(),
                "jane_doe@mail.example".to_string(),
            ],
            ..identity()
        };
        let text = b"Logged in as FRAGLORD77; config/fraglord77.vdf; fraglord77x kept; a jane_doe@mail.example b";
        let mut bytes = text.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 3);
        assert_eq!(
            &bytes,
            b"Logged in as xxxxxxxxxx; config/xxxxxxxxxx.vdf; fraglord77x kept; a xxxxxxxxxxxxxxxxxxxxx b"
        );
        let mut utf16 = wide("user fraglord77\0");
        assert_eq!(mask_bytes(&mut utf16, &ident), 1);
        assert_eq!(utf16, wide("user xxxxxxxxxx\0"));
    }

    #[test]
    fn a_short_steam_sign_in_is_masked_only_in_its_variables() {
        let ident = Identity {
            steam_logins: vec!["bob".to_string()],
            ..identity()
        };
        let mut bytes = b"SteamUser=bob\0bob \\\\bob\\x".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(&bytes, b"SteamUser=xxx\0bob \\\\bob\\x");
    }

    #[test]
    fn the_dumps_own_sign_in_is_masked_as_a_word_in_both_widths() {
        // The game ran under another account than the PC remembers now.
        let ident = Identity {
            steam_logins: vec!["fraglord77".to_string()],
            ..identity()
        };
        let mut bytes = b"SteamUser=oldaccount1\0".to_vec();
        bytes.extend(wide("last oldaccount1 here\0"));
        bytes.extend(b" OLDACCOUNT1 ");
        let mut want = b"SteamUser=xxxxxxxxxxx\0".to_vec();
        want.extend(wide("last xxxxxxxxxxx here\0"));
        want.extend(b" xxxxxxxxxxx ");
        assert_eq!(mask_bytes(&mut bytes, &ident), 3);
        assert_eq!(bytes, want);
    }

    #[test]
    fn an_everyday_word_sign_in_leaves_module_names_alone() {
        let ident = Identity {
            steam_logins: vec!["client".to_string()],
            ..identity()
        };
        let text = r#"dod\cl_dlls\client.dll CLIENT.EXE "client""#;
        let want = r#"dod\cl_dlls\client.dll CLIENT.EXE "xxxxxx""#;
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 1);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &ident), 1);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_short_pc_name_that_is_a_folder_leaves_json_and_double_slash_paths_alone() {
        for pc in ["STEAM", "GAME"] {
            let ident = Identity {
                computer_name: Some(pc.to_string()),
                ..identity()
            };
            let text = r#""C:\\Program Files (x86)\\Steam\\steamapps\\game" D://steam//x"#;
            let mut bytes = text.as_bytes().to_vec();
            assert_eq!(mask_bytes(&mut bytes, &ident), 0, "{pc}");
        }
        let ident = Identity {
            computer_name: Some("BOX7".to_string()),
            ..identity()
        };
        let text = r#""\\\\BOX7\\share" \\?\UNC\BOX7\s %5C%5CBOX7%5Cs smb://box7/s"#;
        let want = r#""\\\\xxxx\\share" \\?\UNC\xxxx\s %5C%5Cxxxx%5Cs smb://xxxx/s"#;
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 4);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &ident), 4);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_pc_name_or_sign_in_equal_to_the_profiles_folder_still_uncovers_no_name() {
        let ident = Identity {
            computer_name: Some("USERS".to_string()),
            ..identity()
        };
        let mut bytes = br#"{"p":"D:\\Users\\Name\\AppData"}"#.to_vec();
        mask_bytes(&mut bytes, &ident);
        assert_eq!(&bytes, br#"{"p":"D:\\Users\\xxxx\\AppData"}"#);
        let ident = Identity {
            steam_logins: vec!["profiles".to_string()],
            ..Identity::from_profile(r"E:\Profiles\Jane")
        };
        let mut bytes = br"E:\Profiles\Jane\x".to_vec();
        mask_bytes(&mut bytes, &ident);
        assert_eq!(&bytes, br"E:\xxxxxxxx\xxxx\x");
    }

    #[test]
    fn a_profile_right_on_a_drive_is_masked_after_it() {
        let ident = Identity::from_profile(r"E:\Jane");
        let text = r"E:\Jane\AppData e:/jane/x E:\Janet\x";
        let want = r"E:\xxxx\AppData e:/xxxx/x E:\Janet\x";
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 2);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &ident), 2);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_profile_folders_short_ansi_and_upper_case_forms_lead_to_the_name() {
        let ident = Identity {
            home_short: Some("USERPR~1".to_string()),
            ..Identity::from_profile(r"E:\UserProfiles\Jane")
        };
        let mut bytes = br"E:\USERPR~1\Jane\AppData\Local\Temp".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(&bytes, br"E:\USERPR~1\xxxx\AppData\Local\Temp");
        let ident = Identity {
            home_ansi: Some(b"Pr\xF6file".to_vec()),
            ..Identity::from_profile(r"E:\Pröfile\Jane")
        };
        let mut ansi = b"E:\\Pr\xF6file\\Jane\\x".to_vec();
        assert_eq!(mask_bytes(&mut ansi, &ident), 1);
        assert_eq!(&ansi, b"E:\\Pr\xF6file\\xxxx\\x");
        let mut upper = "E:\\PRÖFILE\\JANE\\x".as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut upper, &ident), 1);
        assert_eq!(upper, "E:\\PRÖFILE\\xxxx\\x".as_bytes());
    }

    #[test]
    fn a_short_name_after_a_profile_folder_must_end_a_word() {
        let ident = Identity::from_profile(r"E:\Data\Al");
        let text =
            br"steam\userdata\allies.wad metadata/album data\al\x data\alx\y data\allies.wad";
        let mut bytes = text.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(
            &bytes,
            br"steam\userdata\allies.wad metadata/album data\xx\x data\alx\y data\allies.wad"
        );
    }

    /// Masks `text` in both widths with `ident` and checks the result and
    /// the count in each.
    fn masks_to(ident: &Identity, text: &str, want: &str, count: usize) {
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, ident), count, "{text}");
        assert_eq!(String::from_utf8_lossy(&narrow), want);
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, ident), count, "{text}");
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_url_encoded_path_to_a_profile_outside_users_is_masked() {
        let spaced = Identity::from_profile(r"E:\Profiles\Jane Someone");
        masks_to(
            &spaced,
            "E%3A%5CProfiles%5CJane%20Someone%5Cx",
            "E%3A%5CProfiles%5Cxxxxxxxxxxxxxx%5Cx",
            1,
        );
        let plain = Identity::from_profile(r"E:\Profiles\Jane");
        masks_to(&plain, "%2fprofiles%2fjane%2f", "%2fprofiles%2fxxxx%2f", 1);
        masks_to(&plain, r"userdata\allies.wad", r"userdata\allies.wad", 0);
    }

    #[test]
    fn a_short_pc_names_share_is_masked_after_anything_but_a_paths_character() {
        let ident = Identity {
            computer_name: Some("BOX7".to_string()),
            ..identity()
        };
        masks_to(&ident, r"@\\BOX7\s ]\\BOX7\s", r"@\\xxxx\s ]\\xxxx\s", 2);
        let mut raw = b"\x90\\\\BOX7\\s".to_vec();
        assert_eq!(mask_bytes(&mut raw, &ident), 1);
        assert_eq!(&raw, b"\x90\\\\xxxx\\s");
        let mut utf16: Vec<u8> = 0x7FFEu16.to_le_bytes().to_vec();
        utf16.extend(wide(r"\\BOX7\s"));
        assert_eq!(mask_bytes(&mut utf16, &ident), 1);
        let mut want: Vec<u8> = 0x7FFEu16.to_le_bytes().to_vec();
        want.extend(wide(r"\\xxxx\s"));
        assert_eq!(utf16, want);
    }

    #[test]
    fn a_short_pc_name_is_a_hosts_name_only_after_file_or_smb() {
        let ident = Identity {
            computer_name: Some("STORE".to_string()),
            ..identity()
        };
        let text = "https://store.example.com/x steam://store/70 smb://store/s file://store/s";
        let want = "https://store.example.com/x steam://store/70 smb://xxxxx/s file://xxxxx/s";
        masks_to(&ident, text, want, 2);
    }

    #[test]
    fn a_profile_right_on_a_drive_is_masked_in_its_other_drive_forms() {
        let ident = Identity::from_profile(r"E:\Jane");
        for (text, want) in [
            ("E%3A%5CJane%5Cx", "E%3A%5Cxxxx%5Cx"),
            ("/e/Jane/x", "/e/xxxx/x"),
            ("/mnt/e/Jane/x", "/mnt/e/xxxx/x"),
            ("e--Jane-Repos-x", "e--xxxx-Repos-x"),
            (r"\\BOX\e$\Jane\x", r"\\BOX\e$\xxxx\x"),
        ] {
            masks_to(&ident, text, want, 1);
        }
        masks_to(&ident, r"E:\Janet\x", r"E:\Janet\x", 0);
    }

    #[test]
    fn only_a_module_extension_that_ends_keeps_a_sign_in_or_pc_name() {
        let ident = Identity {
            computer_name: Some("DESKTOP-A1B2C3D".to_string()),
            steam_logins: vec!["fraglord77".to_string(), "client".to_string()],
            ..identity()
        };
        let text = "fraglord77.exelon.example fraglord77.dllx fraglord77.execs.cfg \
                    DESKTOP-A1B2C3D.exelon.example client.dll CLIENT.EXE";
        let want = "xxxxxxxxxx.exelon.example xxxxxxxxxx.dllx xxxxxxxxxx.execs.cfg \
                    xxxxxxxxxxxxxxx.exelon.example client.dll CLIENT.EXE";
        masks_to(&ident, text, want, 4);
        let short = Identity {
            computer_name: Some("BOX7".to_string()),
            ..identity()
        };
        masks_to(&short, r"\\BOX7.exe\share", r"\\xxxx.exe\share", 1);
        // A sign-in is never a share's host: a module named like it stays
        // after a doubled separator too.
        let module = Identity {
            steam_logins: vec!["client".to_string()],
            ..identity()
        };
        let json = r"D:\\Games [old]\\client.dll D:\\Games\\client.dll";
        masks_to(&module, json, json, 0);
    }

    #[test]
    fn a_short_pc_names_share_after_a_colon_that_is_not_a_drives_is_masked() {
        let ident = Identity {
            computer_name: Some("BOX7".to_string()),
            ..identity()
        };
        let text = r"path:\\BOX7\share profile:\\BOX7\s";
        masks_to(&ident, text, r"path:\\xxxx\share profile:\\xxxx\s", 2);
        for kept in [
            r"D:\\steam\\BOX7",
            "D://steam//x",
            "https://box7/x",
            "steam://box7/70",
        ] {
            masks_to(&ident, kept, kept, 0);
        }
    }

    #[test]
    fn an_upper_cased_url_encoded_non_ascii_name_is_masked() {
        let ident = Identity::from_profile(r"D:\Users\José");
        masks_to(&ident, "D:/USERS/JOS%C3%89/x", "D:/USERS/xxxxxxxxx/x", 1);
    }

    #[test]
    fn the_name_beside_the_pc_name_is_masked() {
        let ident = Identity {
            computer_name: Some("DESKTOP-A1B2C3D".to_string()),
            ..identity()
        };
        let mut bytes = br"DESKTOP-A1B2C3D\Name name@desktop-a1b2c3d".to_vec();
        mask_bytes(&mut bytes, &ident);
        assert_eq!(&bytes, br"xxxxxxxxxxxxxxx\xxxx xxxx@xxxxxxxxxxxxxxx");
        let ident = Identity {
            computer_name: Some("BOX7".to_string()),
            ..identity()
        };
        let mut bytes = br"BOX7\Name Name@BOX7 xBOX7\Name".to_vec();
        mask_bytes(&mut bytes, &ident);
        assert_eq!(&bytes, br"BOX7\xxxx xxxx@BOX7 xBOX7\Name");
    }

    #[test]
    fn a_flattened_or_url_encoded_name_with_a_dot_or_space_is_masked_in_both_widths() {
        let dotted = Identity::from_profile(r"D:\Users\john.smith");
        let spaced = Identity::from_profile(r"D:\Users\Jane Someone");
        for (ident, text, want) in [
            (
                &dotted,
                "c--Users-john-smith-Repos-x",
                "c--Users-xxxxxxxxxx-Repos-x",
            ),
            (
                &spaced,
                "c--Users-Jane-Someone-Repos-x",
                "c--Users-xxxxxxxxxxxx-Repos-x",
            ),
            (
                &spaced,
                "file:///D:/Users/Jane%20Someone/x",
                "file:///D:/Users/xxxxxxxxxxxxxx/x",
            ),
            (
                &spaced,
                "D%3A%5CUsers%5CJane%20Someone%5Cx",
                "D%3A%5CUsers%5Cxxxxxxxxxxxxxx%5Cx",
            ),
        ] {
            let mut narrow = text.as_bytes().to_vec();
            assert_eq!(mask_bytes(&mut narrow, ident), 1, "{text}");
            assert_eq!(narrow, want.as_bytes());
            let mut utf16 = wide(text);
            assert_eq!(mask_bytes(&mut utf16, ident), 1, "{text}");
            assert_eq!(utf16, wide(want));
        }
    }

    #[test]
    fn a_dump_without_the_profile_is_untouched() {
        let mut bytes = b"D:\\Users\\Public\\x".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, b"D:\\Users\\Public\\x");
    }

    #[test]
    fn text_masks_a_pc_name_or_sign_in_only_where_it_names_the_pc_or_the_account() {
        // A player, demo or map named like the PC or a sign-in keeps its
        // name in a log (#2156 review).
        let ident = Identity {
            computer_name: Some("AVALANCHE".to_string()),
            steam_logins: vec!["fragmaster42".to_string(), "player".to_string()],
            ..identity()
        };
        for text in [
            "Scanned fragmaster42 vs clan.dem: 4 highlights for FragMaster42",
            "Kill: the player [Allies] killed a player",
            "Find by player:",
            "map avalanche",
            r"Opened C:\demos\fragmaster42 vs clan.dem",
            r"Opened C:\demos\player.dem",
            "dod_anzio_fragmaster42_3k_mp44.mp4",
        ] {
            assert_eq!(mask_text(text.to_string(), &ident), text);
        }
        for (text, want) in [
            (
                r"Opened \\AVALANCHE\demos\match.dem",
                r"Opened \\xxxxxxxxx\demos\match.dem",
            ),
            (
                r"Steam\userdata\fragmaster42\config",
                r"Steam\userdata\xxxxxxxxxxxx\config",
            ),
            (r#"cd "D:\clips\player""#, r#"cd "D:\clips\xxxxxx""#),
            (
                "Steam user fragmaster42 signed in",
                "Steam user xxxxxxxxxxxx signed in",
            ),
            ("chris@AVALANCHE: ok", "chris@xxxxxxxxx: ok"),
            (
                "\"AccountName\"\t\t\"FragMaster42\"",
                "\"AccountName\"\t\t\"xxxxxxxxxxxx\"",
            ),
            // The activity log writes a path in backticks (#2193 review).
            (
                r"`D:\Games\fragmaster42` could not be read",
                r"`D:\Games\xxxxxxxxxxxx` could not be read",
            ),
            (r"(D:\fragmaster42)", r"(D:\xxxxxxxxxxxx)"),
            (r"Saved to D:\fragmaster42.", r"Saved to D:\xxxxxxxxxxxx."),
            (r"D:\fragmaster42: 3 demos", r"D:\xxxxxxxxxxxx: 3 demos"),
            (
                r"[D:\fragmaster42], D:\a\fragmaster42; done",
                r"[D:\xxxxxxxxxxxx], D:\a\xxxxxxxxxxxx; done",
            ),
        ] {
            assert_eq!(mask_text(text.to_string(), &ident), want, "{text}");
        }
    }

    #[test]
    fn text_ends_an_account_variables_value_where_a_url_or_sentence_does() {
        assert_eq!(
            mask_text(
                "GET https://example.test/api?username=bob&map=dod_anzio&size=12 then more text"
                    .to_string(),
                &identity()
            ),
            "GET https://example.test/api?username=xxx&map=dod_anzio&size=12 then more text"
        );
        assert_eq!(
            mask_text("computername=AVALANCHE, then more".to_string(), &identity()),
            "computername=xxxxxxxxx, then more"
        );
    }

    #[test]
    fn text_masks_an_account_variables_quoted_or_spaced_value() {
        // A value that starts with a quote or a blank is still masked: the
        // quoted value, or the next token (#2193 review).
        for (text, want) in [
            ("username=\"bob smith\" then", "username=\"xxxxxxxxx\" then"),
            ("USERNAME= chris", "USERNAME= xxxxx"),
            ("computername='AVALANCHE' ok", "computername='xxxxxxxxx' ok"),
        ] {
            assert_eq!(mask_text(text.to_string(), &identity()), want, "{text}");
        }
        // A quoted Steam sign-in also feeds the word pass, which masks it
        // where it names the account later in the text.
        assert_eq!(
            mask_text(
                r#"SteamUser="fragmaster42" in D:\Games\fragmaster42\dod"#.to_string(),
                &identity()
            ),
            r#"SteamUser="xxxxxxxxxxxx" in D:\Games\xxxxxxxxxxxx\dod"#
        );
    }

    #[test]
    fn text_counts_a_label_followed_by_the_word_name() {
        // `Host Name:` is Windows' systeminfo form (#2193 review).
        let ident = Identity {
            computer_name: Some("AVALANCHE".to_string()),
            steam_logins: vec!["fragmaster42".to_string()],
            ..identity()
        };
        for (text, want) in [
            ("Computer name: AVALANCHE", "Computer name: xxxxxxxxx"),
            ("User name: fragmaster42", "User name: xxxxxxxxxxxx"),
            (
                "Steam account name: fragmaster42",
                "Steam account name: xxxxxxxxxxxx",
            ),
            (
                "Host Name:                 AVALANCHE",
                "Host Name:                 xxxxxxxxx",
            ),
        ] {
            assert_eq!(mask_text(text.to_string(), &ident), want, "{text}");
        }
        let kept = "the player name fragmaster42";
        assert_eq!(mask_text(kept.to_string(), &ident), kept);
    }

    #[test]
    fn text_masks_the_pc_name_in_windows_pc_backslash_user_form() {
        let ident = Identity {
            computer_name: Some("AVALANCHE".to_string()),
            ..identity()
        };
        assert_eq!(
            mask_text(r"Access is denied: AVALANCHE\Name".to_string(), &ident),
            r"Access is denied: xxxxxxxxx\xxxx"
        );
        assert_eq!(
            mask_text(r"AVALANCHE\Name".to_string(), &ident),
            r"xxxxxxxxx\xxxx"
        );
        assert_eq!(
            mask_text(r#""AVALANCHE\Name""#.to_string(), &ident),
            r#""xxxxxxxxx\xxxx""#
        );
    }
}
