//! Whole made-up dumps, with the shapes found left over in saved reports: a
//! block of environment variables, pieces of one whose start or end is lost,
//! and the pieces of paths a stack leaves behind. Every name, address and
//! token here is invented.

use super::mask_bytes;
use super::test_dump::{MemoryList, dump_of};
use crate::problem_report::identity::Identity;

const NAME: &str = "jkessler";
const EMAIL: &str = "jo.kessler+dod@mail.example";
const TOKEN: &str = "q7Rt2mZx9LbW4vKp";
const ACCOUNT_ID: &str = "1f0c5a7e-90ab-4cde-8f12-3456789abcde";

fn identity() -> Identity {
    Identity {
        computer_name: Some("DESKTOP-Q7R2T9X".to_string()),
        ..Identity::from_profile(r"D:\Users\jkessler")
    }
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A block as Windows keeps one, in its own order.
fn environment() -> String {
    [
        r"=C:=C:\Games\Half-Life",
        r"ALLUSERSPROFILE=C:\ProgramData",
        r"APPDATA=D:\Users\jkessler\AppData\Roaming",
        &format!("CHAT_ACCOUNT_ID={ACCOUNT_ID}"),
        &format!("CHAT_TOKEN={TOKEN}"),
        &format!("CHAT_USER_EMAIL={EMAIL}"),
        "COMPUTERNAME=DESKTOP-Q7R2T9X",
        "Notes=two\nlines of my own",
        "OS=Windows_NT",
        r"Path=C:\Windows;D:\Users\jkessler\bin;C:\Tools",
        "PROCESSOR_ARCHITECTURE=x86",
        "SteamAppId=30",
        "odd name=private words",
        "USERNAME=jkessler",
        r"windir=C:\Windows",
        "",
        "",
    ]
    .join("\0")
}

/// Masks `text` alone in a piece of memory, in both widths, and gives back
/// what is left of it.
fn masked(text: &str) -> String {
    let narrow = masked_memory(text.as_bytes());
    let utf16 = masked_memory(&wide(text));
    assert_eq!(utf16, wide(&String::from_utf8(narrow.clone()).unwrap()));
    String::from_utf8(narrow).unwrap()
}

/// Masks `memory` between two other pieces, and checks that those, the dump's
/// tables and its length stay.
fn masked_memory(memory: &[u8]) -> Vec<u8> {
    let (before, after) = (b"text before".as_slice(), b"text after=1".as_slice());
    let mut bytes = dump_of(
        &[(0x1000, before), (0x5000, memory), (0x9000, after)],
        MemoryList::Listed,
    );
    let original = bytes.clone();
    mask_bytes(&mut bytes, &identity());
    assert_eq!(bytes.len(), original.len());
    let end = bytes.len() - after.len();
    let start = end - memory.len();
    assert_eq!(bytes[..start], original[..start]);
    assert_eq!(bytes[end..], original[end..]);
    bytes[start..end].to_vec()
}

fn holds(bytes: &[u8], text: &str) -> bool {
    let holds = |needle: &[u8]| {
        bytes
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle))
    };
    holds(text.as_bytes()) || holds(&wide(text))
}

#[test]
fn a_block_keeps_its_names_and_only_the_values_that_name_no_one() {
    let kept: Vec<String> = masked(&environment())
        .split('\0')
        .filter(|v| !v.is_empty())
        .filter(|v| v.rsplit('=').next().unwrap().contains(|c| c != 'x'))
        .map(str::to_string)
        .collect();
    assert_eq!(
        kept,
        [
            "OS=Windows_NT",
            "PROCESSOR_ARCHITECTURE=x86",
            "SteamAppId=30",
            r"windir=C:\Windows",
        ]
    );
    let names = |block: &str| -> Vec<String> {
        block
            .split('\0')
            .filter_map(|v| v.rsplit_once('=').map(|(name, _)| name.to_string()))
            .collect()
    };
    assert_eq!(names(&masked(&environment())), names(&environment()));
}

#[test]
fn a_piece_that_starts_or_ends_anywhere_in_a_block_holds_nothing_private() {
    let block = environment();
    let bytes = block.as_bytes();
    // From inside each variable up to the end, and from the start up to there.
    for cut in 0..bytes.len() {
        let (first, second) = (&block[..cut], &block[cut..]);
        for piece in [first, second] {
            let left = masked(piece);
            for private in [
                NAME,
                EMAIL,
                TOKEN,
                ACCOUNT_ID,
                "Q7R2T9X",
                "ProgramData",
                "private words",
            ] {
                assert!(!left.contains(private), "{cut}: {left:?}");
            }
        }
        // What a cut leaves of the token and the address, too: at least the
        // half of it that another variable stands next to.
        let left = masked(second);
        for private in [EMAIL, TOKEN, ACCOUNT_ID] {
            let half = &private[private.len() / 2..];
            assert!(!left.contains(half), "{cut}: {left:?}");
        }
    }
}

#[test]
fn a_variable_overwritten_at_its_start_loses_its_value() {
    for lost in ["\x01\x02\x03", "\u{7}"] {
        let text = format!("{lost}AT_TOKEN={TOKEN}\0OS=Windows_NT\0USERNAME=jkessler\0");
        let left = masked(&text);
        assert_eq!(
            left,
            format!("{lost}AT_TOKEN=xxxxxxxxxxxxxxxx\0OS=Windows_NT\0USERNAME=xxxxxxxx\0")
        );
        let left = masked(&format!(
            "{lost}{TOKEN}\0NUMBER_OF_PROCESSORS=8\0OS=Windows_NT\0"
        ));
        assert_eq!(
            left,
            format!("{lost}xxxxxxxxxxxxxxxx\0NUMBER_OF_PROCESSORS=8\0OS=Windows_NT\0")
        );
    }
}

#[test]
fn the_end_of_a_longer_name_is_not_a_kept_one() {
    // `SECRET_OS=`, cut off where the memory starts.
    assert_eq!(
        masked("OS=my own words\0OS=Windows_NT\0"),
        "OS=xxxxxxxxxxxx\0OS=Windows_NT\0"
    );
}

#[test]
fn a_variable_on_its_own_is_masked_by_its_capitals_or_by_the_block() {
    let block = "Notes=ab\0CHAT_ID=5\0\0";
    let alone = "\x01\x08Notes=my own\0\x01\x08MY_KEY=5 6\0\x01\x08speed=fast\0";
    let mut bytes = dump_of(
        &[(0x1000, &wide(block)), (0x9000, alone.as_bytes())],
        MemoryList::InARun,
    );
    mask_bytes(&mut bytes, &identity());
    assert!(bytes.ends_with(b"\x01\x08Notes=xxxxxx\0\x01\x08MY_KEY=xxx\0\x01\x08speed=fast\0"));
}

#[test]
fn a_variables_token_is_masked_where_it_stands_without_its_name() {
    let block = format!("CHAT_TOKEN={TOKEN}\0CHAT_MODE=fast\0\0");
    let copies = format!("\x01{TOKEN}\0 auth {TOKEN}, mode fast");
    for (first, second) in [
        (block.clone().into_bytes(), wide(&copies)),
        (wide(&copies), block.into_bytes()),
    ] {
        let mut bytes = dump_of(&[(0x1000, &first), (0x9000, &second)], MemoryList::Listed);
        mask_bytes(&mut bytes, &identity());
        assert!(!holds(&bytes, TOKEN));
        assert!(holds(&bytes, "mode fast"));
    }
}

#[test]
fn what_is_left_of_a_path_or_a_variable_loses_the_user_name() {
    for (text, want) in [
        (r"\jkessler\AppData\Roaming", r"\xxxxxxxx\AppData\Roaming"),
        // The name itself can have lost its start.
        ("ssler\\AppData\\Roaming\0", "xxxxx\\AppData\\Roaming\0"),
        ("AME=jkessler\0", "AME=xxxxxxxx\0"),
        (r"\jkessler\bin;C:\Tools", r"\xxxxxxxx\bin;C:\Tools"),
        ("\0jkessler\0,*,\0", "\0xxxxxxxx\0,*,\0"),
        (r"%USERPROFILE%\AppData\x", r"%USERPROFILE%\AppData\x"),
    ] {
        assert_eq!(masked(text), want);
    }
}

#[test]
fn an_everyday_user_name_goes_from_what_is_left_of_a_path_only() {
    let ident = Identity::from_profile(r"D:\Users\game");
    let mut bytes = br"\game\AppData\Local; the game is dod; \game\bin".to_vec();
    mask_bytes(&mut bytes, &ident);
    assert_eq!(&bytes, br"\xxxx\AppData\Local; the game is dod; \game\bin");
}

#[test]
fn a_program_files_name_keeps_the_user_name() {
    let ident = Identity::from_profile(r"D:\Users\core");
    let text = b"core.dll api-win-core-file.dll core-ui.pdb. core.png core\0";
    let mut bytes = text.to_vec();
    mask_bytes(&mut bytes, &ident);
    assert_eq!(
        &bytes,
        b"core.dll api-win-core-file.dll core-ui.pdb. xxxx.png xxxx\0"
    );
}

#[test]
fn a_short_user_name_among_code_bytes_stays() {
    let ident = Identity::from_profile(r"D:\Users\Bob");
    let mut bytes = b"\x8B\xF0bob\x8B\xC3 \0bob\0 by Bob.".to_vec();
    mask_bytes(&mut bytes, &ident);
    assert_eq!(&bytes, b"\x8B\xF0bob\x8B\xC3 \0xxx\0 by xxx.");
}

#[test]
fn email_addresses_are_masked_wherever_they_stand() {
    for (text, want) in [
        ("to jo@mail.example.", "to xxxxxxxxxxxxxxx."),
        ("<j.k+a@a-b.mail.example>", "<xxxxxxxxxxxxxxxxxxxxxx>"),
        ("'jo@mail.example'", "'xxxxxxxxxxxxxxx'"),
        ("?u=jo%40mail.example&x", "?u=xxxxxxxxxxxxxxxxx&x"),
        ("jo@mail.example:27015", "xxxxxxxxxxxxxxx:27015"),
        (
            "a@b @mail.example jo@1.2.3.4 _func@12.dll ?x@y@@Z",
            "a@b @mail.example jo@1.2.3.4 _func@12.dll ?x@y@@Z",
        ),
    ] {
        assert_eq!(masked(text), want);
    }
}

#[test]
fn an_address_with_a_western_letter_is_masked_whole() {
    let mut utf16 = wide("zoé@mail.example");
    mask_bytes(&mut utf16, &identity());
    assert_eq!(utf16, wide("xxxxxxxxxxxxxxxx"));
    // UTF-8, the ANSI code page, and the byte Windows keeps before a string.
    for (text, want) in [
        (
            "zoé@mail.example".as_bytes(),
            b"xxxxxxxxxxxxxxxxx".as_slice(),
        ),
        (b"zo\xE9@mail.example", b"xxxxxxxxxxxxxxxx"),
        (b"\x88jo@mail.example", b"\x88xxxxxxxxxxxxxxx"),
    ] {
        let mut bytes = text.to_vec();
        mask_bytes(&mut bytes, &identity());
        assert_eq!(bytes, want);
    }
}

#[test]
fn tokens_are_masked_by_how_they_start() {
    // Joined here, so that no scanner takes a made-up key for a real one.
    let tail = "a1B2c3D4".repeat(5);
    for start in ["sk-", "ghp_", "github_pat_", "xoxb-", "AIza"] {
        let text = format!("x {start}{tail}\0");
        assert_eq!(
            masked(&text),
            format!("x {}\0", "x".repeat(start.len() + tail.len()))
        );
    }
    let web_token = format!("eyJ{tail}.{tail}.{tail}");
    assert_eq!(masked(&web_token), "x".repeat(web_token.len()));
    let cut_off = format!("eyA{tail}.{tail}");
    assert_eq!(masked(&cut_off), "x".repeat(cut_off.len()));
    assert_eq!(
        masked(&format!("Authorization: Bearer {tail}+/=\r")),
        format!("Authorization: Bearer {}\r", "x".repeat(tail.len() + 3))
    );
    for kept in [
        "sk-anzio-vs-kalt",
        "risk-a1B2c3D4a1B2",
        "eyJ.a.b",
        "Bearer of news",
    ] {
        assert_eq!(masked(kept), kept);
    }
}

#[test]
fn a_password_setting_loses_its_value_in_a_dump_as_in_a_log() {
    assert_eq!(
        masked("] rcon_password hunter2\n\"api_key\":\"ab cd\" hostname x"),
        "] rcon_password xxxxxxx\n\"api_key\":\"xxxxx\" hostname x"
    );
}

#[test]
fn a_whole_dump_keeps_nothing_private() {
    let block = environment();
    let texts = [
        block.clone(),
        block[block.len() / 3..].to_string(),
        format!("\x02\x08CHAT_TOKEN={TOKEN}\0\x02\x08{TOKEN}\0 {EMAIL}\0"),
        "\\jkessler\\AppData\\Local\\Temp\0jkessler\0".to_string(),
    ];
    let pieces: Vec<Vec<u8>> = texts
        .iter()
        .flat_map(|t| [t.clone().into_bytes(), wide(t)])
        .collect();
    let memory: Vec<(u64, &[u8])> = pieces
        .iter()
        .enumerate()
        .map(|(i, p)| (0x10000 * (i as u64 + 1), p.as_slice()))
        .collect();
    for list in [MemoryList::Listed, MemoryList::InARun] {
        let mut bytes = dump_of(&memory, list);
        let length = bytes.len();
        mask_bytes(&mut bytes, &identity());
        assert_eq!(bytes.len(), length);
        for private in [NAME, EMAIL, "mail.example", TOKEN, ACCOUNT_ID, "Q7R2T9X"] {
            assert!(!holds(&bytes, private), "{private}");
        }
        // A second time changes nothing.
        let once = bytes.clone();
        mask_bytes(&mut bytes, &identity());
        assert_eq!(bytes, once);
    }
}

#[test]
fn code_that_reads_like_short_variables_stays() {
    let code = b"\x03g=\xBC\0h=\xBC\x90\0\0A=\xDA\0";
    assert_eq!(masked_memory(code), code);
}
