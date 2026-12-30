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

pub(super) fn wide(s: &str) -> Vec<u8> {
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

/// Masks `text` in a piece of memory that starts before it, in both widths,
/// and gives back what is left of it.
pub(super) fn masked(text: &str) -> String {
    in_both_widths(text, masked_memory)
}

/// [`masked`] with `text` right where the piece starts.
fn masked_at_an_edge(text: &str) -> String {
    in_both_widths(text, masked_piece)
}

fn in_both_widths(text: &str, mask: impl Fn(&[u8]) -> Vec<u8>) -> String {
    let narrow = mask(text.as_bytes());
    let utf16 = mask(&wide(text));
    assert_eq!(utf16, wide(&String::from_utf8(narrow.clone()).unwrap()));
    String::from_utf8(narrow).unwrap()
}

/// Masks `memory` in a piece that starts with something else, and checks that
/// it stays.
pub(super) fn masked_memory(memory: &[u8]) -> Vec<u8> {
    let start = [1, 0, 0];
    let left = masked_piece(&[&start, memory].concat());
    assert_eq!(left[..start.len()], start);
    left[start.len()..].to_vec()
}

/// Masks `memory`, a whole piece between two others, and checks that those,
/// the dump's tables and its length stay.
pub(super) fn masked_piece(memory: &[u8]) -> Vec<u8> {
    let (before, after) = (b"before".as_slice(), b"after".as_slice());
    let mut bytes = dump_of(
        &[(0x1000, before), (0x5000, memory), (0x9000, after)],
        MemoryList::Listed,
    );
    let original = bytes.clone();
    mask_bytes(&mut bytes, &identity());
    assert_eq!(bytes.len(), original.len());
    let end = bytes.len() - after.len();
    let start = end - memory.len();
    assert!(bytes[..start] == original[..start]);
    assert!(bytes[end..] == original[end..]);
    bytes[start..end].to_vec()
}

pub(super) fn holds(bytes: &[u8], text: &str) -> bool {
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
            .filter_map(|v| v.split_once('=').map(|(name, _)| name.to_string()))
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
            let left = masked_at_an_edge(piece);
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
        let left = masked_at_an_edge(second);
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
        let left = masked_at_an_edge(&text);
        assert_eq!(
            left,
            format!("{lost}AT_TOKEN=xxxxxxxxxxxxxxxx\0OS=Windows_NT\0USERNAME=xxxxxxxx\0")
        );
        let left = masked_at_an_edge(&format!(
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
        masked_at_an_edge("OS=mine\0OS=Windows_NT\0"),
        "OS=xxxx\0OS=Windows_NT\0"
    );
}

/// What a made-up variable's value holds in the tests below: no token's or
/// address's shape, so only the rule for variables can find it.
const VALUE: &str = "zq words of mine";

/// Masks pieces of memory that each start with one of `starts`, hold `rest`
/// and end with a NUL, all in one dump, and gives back what is left of each.
fn masked_after(starts: &[Vec<u8>], rest: &[u8]) -> Vec<Vec<u8>> {
    let pieces: Vec<Vec<u8>> = starts
        .iter()
        .map(|start| [start, rest, &[0, 0]].concat())
        .collect();
    let memory: Vec<(u64, &[u8])> = (0x1_0000..)
        .step_by(0x1000)
        .zip(pieces.iter().map(Vec::as_slice))
        .collect();
    let mut bytes = dump_of(&memory, MemoryList::Listed);
    mask_bytes(&mut bytes, &identity());
    let mut at = bytes.len() - pieces.iter().map(Vec::len).sum::<usize>();
    pieces
        .iter()
        .map(|piece| {
            at += piece.len();
            bytes[at - piece.len()..at].to_vec()
        })
        .collect()
}

/// The names a variable can have in the tests below.
const NAMES: [&str; 9] = [
    "APP_MODE",
    "Notes",
    "speed",
    "http_proxy",
    "ProgramFiles(x86)",
    "odd name",
    "set by hand ",
    "CLÉ",
    "X",
];

#[test]
fn a_variables_value_goes_whatever_byte_stands_before_its_name() {
    // One and two bytes, since Windows keeps some of its own there.
    let starts: Vec<Vec<u8>> = (0..=u8::MAX)
        .flat_map(|b| [vec![b], vec![0, b], vec![b, 0], vec![b'A', b], vec![b, b]])
        .collect();
    for name in NAMES {
        let variable = format!("{name}={VALUE}");
        for rest in [variable.clone().into_bytes(), wide(&variable)] {
            for (start, left) in starts.iter().zip(masked_after(&starts, &rest)) {
                assert!(!holds(&left, "words"), "{name:?} after {start:?}");
                assert!(!holds(&left, "mine"), "{name:?} after {start:?}");
            }
        }
    }
}

#[test]
fn a_utf16_variables_value_goes_whatever_unit_stands_before_its_name() {
    let starts: Vec<Vec<u8>> = (0..=u16::MAX).map(|u| u.to_le_bytes().to_vec()).collect();
    let left = masked_after(&starts, &wide(&format!("APP_MODE={VALUE}")));
    for (start, left) in starts.iter().zip(left) {
        assert!(!holds(&left, "words") && !holds(&left, "mine"), "{start:?}");
    }
}

#[test]
fn a_short_value_goes_whatever_byte_stands_before_its_name() {
    let starts: Vec<Vec<u8>> = (0..=u8::MAX).map(|b| vec![b]).collect();
    for rest in ["ABC=5", "PIN=5071", "Mode=q"] {
        let (name, value) = rest.split_once('=').unwrap();
        for rest in [rest.as_bytes().to_vec(), wide(rest)] {
            for (start, left) in starts.iter().zip(masked_after(&starts, &rest)) {
                let value = format!("={value}");
                assert!(!holds(&left, &value), "{name} after {start:?}");
            }
        }
    }
}

#[test]
fn a_block_after_any_byte_loses_every_value() {
    let starts: Vec<Vec<u8>> = (0..=u8::MAX).map(|b| vec![b]).collect();
    let block = format!("One={VALUE}\0b={VALUE}\0Two={VALUE}\0OS=Windows_NT\0\0");
    for rest in [block.clone().into_bytes(), wide(&block)] {
        for (start, left) in starts.iter().zip(masked_after(&starts, &rest)) {
            assert!(!holds(&left, "words") && !holds(&left, "mine"), "{start:?}");
            assert!(holds(&left, "OS=Windows_NT"), "{start:?}");
        }
    }
}

#[test]
fn a_variable_cut_anywhere_by_the_edge_of_its_memory_loses_its_value() {
    // Seven letters of a value with nothing else to tell it by can stay.
    const LONGEST_LEFT: usize = 7;
    for before in ["", "\n", "$", "Q"] {
        let text = format!("{before}APP_MODE={VALUE}\0");
        let equals = text.find('=').unwrap();
        for cut in 1..text.len() {
            let start = masked_at_an_edge(&text[..cut]);
            assert!(cut <= equals + 1 || !start.contains("=z"), "{start:?}");
            let end = masked_at_an_edge(&text[cut..]);
            let left = VALUE.len().min(text.len() - 1 - cut);
            assert!(left <= LONGEST_LEFT || !end.contains("mine"), "{end:?}");
        }
    }
}

#[test]
fn a_variable_whose_end_other_data_overwrote_loses_what_is_left() {
    for (text, want) in [
        ("\nAPP_MODE=zq wor\x05\0", "\nAPP_MODE=xxxxxxx\0"),
        ("\x05=zq words\x05\0", "\x05=xxxxxxxx\x05\0"),
        ("\x05DE=zq wo\x05\0", "\x05DE=xxxxx\x05\0"),
    ] {
        assert_eq!(masked(text), want);
    }
}

#[test]
fn a_value_with_line_breaks_or_other_letters_goes_with_or_without_its_name() {
    let starts: Vec<Vec<u8>> = (0..=u8::MAX).map(|b| vec![b]).collect();
    for value in [
        "ab\nmy private words",
        "\r\nmy private words",
        "\tab\u{1B}[0mmy private words",
        "\u{E9}t\u{E9} priv\u{E9}, my private words",
        "ab\u{7}c my\u{1} private words",
        "a=b=my private words",
        "one line\u{8}\r\nmy private words",
        "ab\n\u{7}my private words",
    ] {
        for name in ["X", "KEY", "Notes", "CL\u{C9}"] {
            let variable = format!("{name}={value}");
            for rest in [variable.clone().into_bytes(), wide(&variable)] {
                for (start, left) in starts.iter().zip(masked_after(&starts, &rest)) {
                    assert!(!holds(&left, "private"), "{variable:?} after {start:?}");
                    assert!(!holds(&left, "words"), "{variable:?} after {start:?}");
                }
            }
        }
        for rest in [value.as_bytes().to_vec(), wide(value)] {
            let left = masked_piece(&[&rest[..], &[0, 0]].concat());
            assert!(
                !holds(&left, "private") && !holds(&left, "words"),
                "{value:?}"
            );
        }
    }
}

#[test]
fn a_value_after_a_name_of_one_letter_goes_whatever_its_letters() {
    // No eight ASCII letters in a row, so only the name and the NUL tell.
    let left = masked_memory("X=\u{E9}t\u{E9} priv\u{E9}\0".as_bytes());
    assert_eq!(left, b"X=xxxxxxxxxxxx\0");
}

#[test]
fn a_utf16_value_cut_from_its_name_goes_in_other_european_alphabets() {
    let value = "\u{43C}\u{43E}\u{438} \u{441}\u{43B}\u{43E}\u{432}\u{430}";
    for start in [vec![], vec![0]] {
        let left = masked_piece(&[start, wide(value), vec![0, 0]].concat());
        assert!(!holds(&left, value) && !holds(&left, "\u{441}\u{43B}"));
    }
}

#[test]
fn a_named_value_in_another_script_goes() {
    let value = "\u{43F}\u{430}\u{440}\u{43E}\u{43B}\u{44C} \u{434}\u{43B}\u{44F} me";
    let variable = format!("\nKEY={value}\0");
    for (memory, name) in [
        (variable.clone().into_bytes(), b"\nKEY=".to_vec()),
        (wide(&variable), wide("\nKEY=")),
    ] {
        let left = masked_memory(&memory);
        assert!(left.starts_with(&name));
        assert!(!holds(&left, value) && !holds(&left, " me"));
        assert!(!holds(&left, "\u{43F}\u{430}"));
    }
}

#[test]
fn a_value_longer_than_windows_takes_goes_whole() {
    let text = format!("log a={}\nMY_KEY={VALUE}\0", "b".repeat(32_754));
    let left = masked(&text);
    assert!(!left.contains("mine") && !left.contains("bb"));
}

#[test]
fn a_short_value_goes_whatever_its_name() {
    for text in ["X=12345", "CL\u{C9}=abcdef", "MY$=abcdef", "\u{5}=1234"] {
        let (_, value) = text.split_once('=').unwrap();
        for memory in [format!("{text}\0").into_bytes(), wide(&format!("{text}\0"))] {
            assert!(!holds(&masked_memory(&memory), value), "{text}");
        }
    }
}

#[test]
fn a_program_file_in_a_folder_with_an_equals_sign_keeps_its_name() {
    let path = wide(r"C:\Games\mods=my very old folder\Half-Life\hw.dll");
    let mut bytes = dump_of(&[(0x1000, b"\x01")], MemoryList::Listed);
    // After the memory, as the dump's own strings are.
    bytes.extend(&path);
    mask_bytes(&mut bytes, &identity());
    assert!(bytes.ends_with(&path));
}

#[test]
fn a_piece_of_a_variable_goes_whole_when_three_letters_of_its_name_are_left() {
    // Other data wrote over the start of the name and into the value, as in a
    // saved report of a real crash.
    for value in [
        &b"q"[..],
        b"zq\x85\x06",
        b"\x06zq",
        b"zq\x85p\x06\x07 mine",
        b"\xE0\x9A\x41\x06\x01words of mine",
    ] {
        for before in [&b"\0"[..], b"\x05", b"A", b"\n"] {
            let name = [before, b"IER="].concat();
            let left = masked_memory(&[&name, value, b"\0after\0"].concat());
            let want = [&name[..], &b"x".repeat(value.len()), b"\0after\0"].concat();
            assert_eq!(left, want);
        }
    }
    // Another `=` stands before it, or blanks after it.
    for before in ["\0AB=on ", "\0AB=1\n", "\x05a=b;"] {
        for text in [
            format!("{before}IER=zq\x06\x07 my own words\0"),
            format!("{before}IER =zq\x06\x07 my own words\0"),
        ] {
            for bytes in [text.clone().into_bytes(), wide(&text)] {
                assert!(!holds(&masked_memory(&bytes), "words"), "{text:?}");
            }
        }
    }
    let left = masked_memory(&wide("\0IER=zq\u{6}\u{7} mine\0after\0"));
    assert_eq!(left, wide("\0IER=xxxxxxxxx\0after\0"));
}

#[test]
fn only_a_whole_kept_name_keeps_its_value() {
    for before in ["\x01", "\n", "A", "$"] {
        assert_eq!(
            masked(&format!("{before}windir=C:\\Win\0")),
            format!("{before}windir=xxxxxx\0")
        );
    }
    assert_eq!(masked("\0windir=C:\\Win\0"), "\0windir=C:\\Win\0");
    assert_eq!(
        masked("\0OS=Windows_NT\nmy own\0"),
        "\0OS=xxxxxxxxxxxxxxxxx\0"
    );
    assert_eq!(
        masked("\0OS=Windows_NTxMY_KEY=my own\0"),
        "\0OS=xxxxxxxxxxxxxxxxxxxxxxxx\0"
    );
    // Other data wrote over its end.
    assert_eq!(masked("\0windir=C:\\Win mine\x05"), "\0windir=xxxxxxxxxxxx");
}

#[test]
fn numbers_that_read_like_a_variable_stay_in_the_dumps_own_tables() {
    // Two addresses in the dump's table, and the same bytes in its memory.
    let text = *b"\0AB=mine";
    let numbers = [u64::from_le_bytes(text), u64::from_le_bytes(*b"ABCD=one")];
    let memory = [&text[..], b"\0"].concat();
    let mut bytes = dump_of(
        &[(numbers[0], &memory), (numbers[1], b"\x01")],
        MemoryList::Listed,
    );
    let tables = bytes.len() - memory.len() - 1;
    let original = bytes.clone();
    mask_bytes(&mut bytes, &identity());
    assert!(bytes[..tables] == original[..tables]);
    assert_eq!(&bytes[tables..], b"\0AB=xxxx\0\x01");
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
        ("?u:jo%40mail.example&x", "?u:xxxxxxxxxxxxxxxxx&x"),
        ("jo@mail.example:27015", "xxxxxxxxxxxxxxx:27015"),
        ("jo\\u0040mail.example,", "xxxxxxxxxxxxxxxxxxxx,"),
        ("jo@mail.xn--p1ai,", "xxxxxxxxxxxxxxxx,"),
        // Cut off where the memory ends.
        ("to jo@mai", "to xxxxxx"),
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
        masked(&format!("Authorization: Bearer {tail}+/=\0")),
        format!("Authorization: Bearer {}\0", "x".repeat(tail.len() + 3))
    );
    for kept in [
        "sk-anzio-vs-kalt",
        "sk-gaming-vs-others-dod_anzio-2026-12-01-first-half",
        "risk-a1B2c3D4a1B2",
        "eyJ.a.b,",
        "Bearer of news",
        "a bearer misconfiguration",
        "basic settings",
        "authorization settings",
        "Authorization: required",
        "ASIA-Cup-2026-dod_anzio-finals.dem",
    ] {
        assert_eq!(masked(kept), kept);
    }
}

#[test]
fn an_amazon_key_is_masked() {
    let key = format!("{}{}", "ASIA", "A1B2C3D4E5F6G7H8");
    assert_eq!(
        masked(&format!("id {key};")),
        format!("id {};", "x".repeat(20))
    );
}

#[test]
fn a_token_right_after_a_url_encoded_character_is_masked() {
    let tail = "a1B2c3D4".repeat(5);
    let key = format!("ghp_{tail}");
    let text = format!("?t%3D{key}&x");
    assert_eq!(masked(&text), format!("?t%3D{}&x", "x".repeat(key.len())));
    for between in ["%7C%7C", "||"] {
        for token in [
            format!("eyA{tail}.eyA{tail}.{tail}"),
            format!("eyA{tail}.eyA{tail}.a1"),
            format!("eyA{tail}.eyA"),
        ] {
            assert_eq!(
                masked(&format!("Secure:7650{between}{token}")),
                format!("Secure:7650{between}{}", "x".repeat(token.len()))
            );
        }
    }
}

#[test]
fn what_a_web_request_signs_in_with_is_masked() {
    for (text, want) in [
        (
            "authorization: bearer a1b2c3d4e5f6g7h8;",
            "authorization: bearer xxxxxxxxxxxxxxxx;",
        ),
        (
            "Authorization: Basic am86d29yZHM=\0;",
            "Authorization: Basic xxxxxxxxxxxx\0;",
        ),
        (
            "\"Authorization\":\"a1b2c3d4\"",
            "\"Authorization\":\"xxxxxxxx\"",
        ),
        ("a Bearer a1b2c3d4e5f6g7h8;", "a Bearer xxxxxxxxxxxxxxxx;"),
    ] {
        assert_eq!(masked(text), want);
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

#[test]
fn a_password_with_a_letter_that_is_not_ascii_is_masked_whole() {
    for (utf16, want) in [
        (
            "rcon_password zoé2word rest\0",
            "rcon_password xxxxxxxx rest\0",
        ),
        ("\"api_key\":\"é two\",", "\"api_key\":\"xxxxx\","),
        ("rcon_password ab一一two\0", "rcon_password xxxxxxx\0"),
    ] {
        assert_eq!(masked_memory(&wide(utf16)), wide(want));
    }
    // UTF-8 and the ANSI code page.
    assert_eq!(
        masked_memory("rcon_password zoé2word rest\0".as_bytes()),
        b"rcon_password xxxxxxxxx rest\0"
    );
    assert_eq!(
        masked_memory(b"rcon_password zo\xE92word rest\0"),
        b"rcon_password xxxxxxxx rest\0"
    );
}

#[test]
fn a_password_in_utf16_is_found_after_stray_bytes_at_any_offset() {
    for before in [b"\0\0A\0\x05".as_slice(), b"A\0\x05", b"A\0\x05\x90"] {
        let mut memory = before.to_vec();
        memory.extend(wide("rcon_password hunter2 a\0"));
        assert!(!holds(&masked_memory(&memory), "hunter2"));
    }
}

#[test]
fn an_odd_variable_in_a_block_loses_its_value() {
    for (odd, left) in [
        ("ПАРОЛЬ=my private words", "ПАРОЛЬ="),
        ("CLÉ=my private words", "CLÉ="),
        ("DD=my pri\x07vate words", "DD="),
        ("CC_X=my pri\x02vate words\0DD=other words", "CC_X="),
    ] {
        let text = format!("AA=1\0BB=2\0{odd}\0\0");
        for bytes in [text.clone().into_bytes(), wide(&text)] {
            let masked = masked_memory(&bytes);
            assert!(holds(&masked, left));
            for private in ["pri", "vate", "words"] {
                assert!(!holds(&masked, private), "{odd:?}");
            }
        }
    }
}

#[test]
fn a_line_that_reads_like_a_variable_takes_the_text_after_it_along() {
    // The line break can be the memory manager's byte before a name, and a
    // value can have several lines.
    assert_eq!(
        masked("\x01the console\nFPS=100\nline two\0then\0"),
        "\x01the console\nFPS=xxxxxxxxxxxx\0then\0"
    );
}

#[test]
fn a_program_files_name_in_a_variable_stays_elsewhere() {
    assert_eq!(
        masked("LIB_A=physics_api64.dll\0LIB_B=x\0\0 loads physics_api64.dll,"),
        "LIB_A=xxxxxxxxxxxxxxxxx\0LIB_B=x\0\0 loads physics_api64.dll,"
    );
}

#[test]
fn a_path_cut_anywhere_keeps_at_most_two_letters_of_the_user_name() {
    let path = r"D:\Users\jkessler\Desktop";
    for cut in 1..path.len() {
        for piece in [&path[..cut], &path[cut..]] {
            let left = masked_at_an_edge(piece);
            for three in ["jke", "kes", "ess", "ssl", "sle", "ler"] {
                assert!(!left.contains(three), "{piece}: {left}");
            }
        }
    }
}

#[test]
fn data_that_reads_like_variables_or_settings_takes_no_longer_by_its_size() {
    // Each took minutes when a row was read again from every place in it.
    let pixels = [0x2E, 0x3D, 0x44, 0].repeat(64 * 1024);
    let high = [0x90, 0x41, 0x3D].repeat(80 * 1024);
    let json = r#"{"key":"abc","id":5},"#.repeat(12 * 1024).into_bytes();
    let ids: Vec<u8> = (0..8_000)
        .flat_map(|i| format!("id{i}=1f0c5a7e-90ab-4cde-{i:012}\0").into_bytes())
        .collect();
    let header = b"authorization=".repeat(20 * 1024);
    let started = std::time::Instant::now();
    for bytes in [pixels, high, json, ids, header] {
        masked_memory(&bytes);
    }
    let secs = started.elapsed().as_secs_f64();
    assert!(secs < 60.0, "{secs}");
}
