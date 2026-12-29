//! Copies of a value that stand in a made-up dump without its name. Every
//! value here is invented.

use super::dump_tests::{holds, masked, masked_memory, masked_piece, wide};
use super::mask_bytes;
use super::test_dump::{MemoryList, dump_of};
use crate::problem_report::code_page::ansi_form;
use crate::problem_report::identity::Identity;

const TOKEN: &str = "q7Rt2mZx9LbW4vKp";
const PC: &str = "DESKTOP-Q7R2T9X";

/// This PC, with `variables` in Studio's own environment.
fn identity_with(variables: &[(&str, &str)]) -> Identity {
    Identity {
        variables: variables
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
        ..Identity::from_profile(r"D:\Users\jkessler")
    }
}

/// A dump of `pieces`, masked, without its tables.
fn masked_pieces(pieces: &[&[u8]], identity: &Identity) -> Vec<Vec<u8>> {
    let memory: Vec<(u64, &[u8])> = (1..).map(|i| i * 0x10000).zip(pieces.to_vec()).collect();
    let mut bytes = dump_of(&memory, MemoryList::Listed);
    mask_bytes(&mut bytes, identity);
    let mut at = bytes.len() - pieces.iter().map(|p| p.len()).sum::<usize>();
    pieces
        .iter()
        .map(|p| {
            at += p.len();
            bytes[at - p.len()..at].to_vec()
        })
        .collect()
}

#[test]
fn a_value_studio_has_itself_goes_whatever_stands_around_it() {
    let identity = identity_with(&[
        ("Notiz", "private words"),
        ("CHAT_TOKEN", TOKEN),
        ("AGENT_LABEL", "label_of-some/tool_12"),
        ("DB_PASS", "hunter"),
        ("PROXY", "http://jo:words@proxy.example:80"),
    ]);
    for value in ["private words", TOKEN, "label_of-some/tool_12"] {
        for beside in 0..=u8::MAX {
            for bytes in [value.as_bytes().to_vec(), wide(value)] {
                let memory = [&[1, 0, 0, beside], bytes.as_slice(), &[beside, 0, 0]].concat();
                let left = masked_pieces(&[&memory], &identity).remove(0);
                assert!(!holds(&left, value), "{value} beside {beside:#x}");
                assert_eq!(left[..4], memory[..4]);
                // A `=` after it makes it a name with nothing after that.
                assert_eq!(left[left.len() - 2..], [0, 0]);
            }
        }
    }
    let left = masked_pieces(
        &[b"\x01 hunter, hunters http://jo:words@proxy.example:80 \0"],
        &identity,
    );
    assert_eq!(
        left[0],
        b"\x01 xxxxxx, hunters xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx \0"
    );
}

#[test]
fn a_value_that_is_not_ascii_goes_in_each_form_it_can_have() {
    let value = "mot-de-passe-été-1987";
    let ansi = ansi_form(value).unwrap_or_else(|| value.into());
    let forms = [value.as_bytes().to_vec(), wide(value), ansi];
    let named = [
        "NOTE=1\0NAME=",
        "\x05CHAT_TOKEN=",
        "\x05CHAT_NAME=",
        "] rcon_password ",
    ];
    for (name, form) in named.iter().flat_map(|n| forms.iter().map(move |f| (n, f))) {
        let is_wide = form.len() == wide(value).len();
        let [name, end] = [name, "\0"].map(|t| if is_wide { wide(t) } else { t.into() });
        let held = [b"\x01\0".as_slice(), &name, form, &end, &end].concat();
        for copy in &forms {
            let copy = [b"\x01\0", copy.as_slice(), b"\0\0"].concat();
            let left = masked_pieces(&[&copy, &held], &identity_with(&[])).remove(0);
            assert_all_masked(&left[2..left.len() - 2]);
        }
    }
    let own = identity_with(&[("NOTE", value)]);
    for copy in &forms {
        let copy = [b"\x01\0", copy.as_slice(), b"\0\0"].concat();
        let left = masked_pieces(&[&copy], &own).remove(0);
        assert_all_masked(&left[2..left.len() - 2]);
    }
}

fn assert_all_masked(bytes: &[u8]) {
    assert!(bytes.iter().all(|&b| b == b'x' || b == 0), "{bytes:?}");
}

#[test]
fn a_value_that_another_pass_masks_a_part_of_goes_whole() {
    let values = [
        "q7Rt2mZx9LbW4vKp==",
        "q7Rt2mZx9LbW4vKp=rest/ofIt88",
        r#"{"name":"jo words","token":"q7Rt2mZx9LbW4vKp","city":"some town"}"#,
        "https://hub.example/x?username=bob&n=5",
    ];
    for value in values {
        let block = format!("\x01\0NOTE={value}\0MODE=1\0\0");
        for copy in [value.as_bytes().to_vec(), wide(value)] {
            let copy = [b"\x01\0", copy.as_slice(), b"\0\0"].concat();
            for (identity, block) in [
                (identity_with(&[("NOTE", value)]), "\x01"),
                (identity_with(&[]), block.as_str()),
            ] {
                let left = masked_pieces(&[&copy, block.as_bytes()], &identity).remove(0);
                assert_all_masked(&left[2..left.len() - 2]);
            }
        }
    }
}

#[test]
fn what_stands_beside_a_copy_goes_as_if_that_were_not_one() {
    for (profile, variable, text, private) in [
        ("will", ("COMPUTERNAME", PC), "will@DESKTOP-Q7R2T9X", "will"),
        (
            "admin",
            ("COMPUTERNAME", PC),
            r"DESKTOP-Q7R2T9X\admin",
            "admin",
        ),
        (
            "jkessler",
            ("USERDNSDOMAIN", "corp.example.com"),
            "jane.doe@corp.example.com",
            "jane",
        ),
        (
            "jkessler",
            ("NODE_OPTIONS", "--max-old-space-size=4096"),
            "node --max-old-space-size=4096 serve my private words",
            "private",
        ),
        (
            "jkessler",
            ("LOGIN_URL", "https://hub.example/x?token="),
            "https://hub.example/x?token=hunter two",
            "hunter",
        ),
        (
            "jkessler",
            ("SETTING_TOKEN", "rcon_password"),
            "rcon_password hunter",
            "hunter",
        ),
        (
            "jkessler",
            ("CACHE", r"AppData\Local\Tool"),
            r"E:\Perfil\jane\AppData\Local\Tool\x",
            "jane",
        ),
        (
            "jkessler",
            ("PLACE", "/secret-path99x"),
            "jkessler/secret-path99x",
            "jkessler",
        ),
    ] {
        let identity = Identity {
            computer_name: Some(PC.to_string()),
            profile: format!(r"D:\Users\{profile}"),
            ..identity_with(&[variable])
        };
        for bytes in [text.as_bytes().to_vec(), wide(text)] {
            let memory = [b"\x01\0", bytes.as_slice(), b"\0\0"].concat();
            let left = masked_pieces(&[&memory], &identity).remove(0);
            assert!(!holds(&left, private), "{text}");
        }
    }
}

#[test]
fn a_steam_folder_named_after_the_account_of_the_dump_goes_from_a_modules_path() {
    let block = b"\x01\0SteamUser=fraglord77\0MODE=1\0\0";
    let mut bytes = dump_of(&[(0x1000, block)], MemoryList::Listed);
    let table_at = bytes.len();
    let path = |name: &str| wide(&format!(r"C:\Steam\steamapps\{name}\half-life\hl.exe"));
    bytes.extend(path("fraglord77"));
    mask_bytes(&mut bytes, &identity_with(&[]));
    assert_eq!(bytes[table_at..], path("xxxxxxxxxx"));
}

#[test]
fn a_password_in_a_longer_text_goes_everywhere() {
    for text in [
        "GET /x?token=@&map=dod_anzio HTTP/1.1",
        "password=@; user=jo",
        "password=\"@\"",
        "authorization=\"@\", next",
        "Cookie: session_token=@; path=/",
        "hl.exe -game=dod +rcon_password @ +connect 1",
        "PROXY=http://jo:@@proxy.example:80",
    ] {
        let named = format!("\x01\0\x05{}\0", text.replacen('@', TOKEN, 1));
        let copy = format!("\x01\0{TOKEN}\0");
        for (named, copy) in [
            (named.clone().into_bytes(), wide(&copy)),
            (wide(&named), copy.into_bytes()),
        ] {
            for pieces in [[&named[..], &copy], [&copy, &named]] {
                for left in masked_pieces(&pieces, &identity_with(&[])) {
                    assert!(!holds(&left, TOKEN), "{text}");
                }
            }
        }
    }
}

#[test]
fn two_values_that_overlap_both_go() {
    let identity = identity_with(&[
        ("HUB", "https://hub.example/"),
        ("PLACE", "hub.example/secret-token-12ab"),
    ]);
    let copy = b"\x01\0https://hub.example/secret-token-12ab\0";
    let left = masked_pieces(&[copy], &identity).remove(0);
    assert_all_masked(&left[2..]);
}

#[test]
fn the_dumps_own_tables_name_no_value_and_end_in_none() {
    let mut bytes = dump_of(
        &[(0x1000, format!("\x01\0{TOKEN}\0").as_bytes())],
        MemoryList::Listed,
    );
    let memory_at = bytes.len() - TOKEN.len() - 1;
    // Bytes that no list of memory names are a table's.
    bytes.extend(format!(" CHAT_TOKEN={TOKEN} ").as_bytes());
    mask_bytes(&mut bytes, &identity_with(&[]));
    assert!(holds(&bytes[memory_at..memory_at + TOKEN.len()], TOKEN));

    let mut bytes = dump_of(&[(0x1000, b"\x01")], MemoryList::Listed);
    bytes.extend(b" q7Rt2mZx");
    mask_bytes(&mut bytes, &identity_with(&[("CHAT_TOKEN", TOKEN)]));
    assert!(bytes.ends_with(b" q7Rt2mZx"));
}

#[test]
fn a_value_that_stands_once_with_its_name_goes_everywhere() {
    // No two in a row, so no block; the second kind is a setting in a line.
    for named in [
        format!("\x01\0\x05CHAT_NAME={TOKEN}\0\x02"),
        format!("\x01\0] rcon_password {TOKEN}\n"),
        format!("\x01\0{{\"api_key\":\"{TOKEN}\"}}"),
    ] {
        let copy = format!("\x02\0\0\x41{TOKEN}\0 says {TOKEN}.");
        for (named, copy) in [
            (named.clone().into_bytes(), wide(&copy)),
            (wide(&named), copy.into_bytes()),
        ] {
            for pieces in [[&named[..], &copy], [&copy, &named]] {
                for left in masked_pieces(&pieces, &Identity::default()) {
                    assert!(!holds(&left, TOKEN));
                }
            }
        }
    }
}

#[test]
fn a_value_whose_end_is_overwritten_is_known_up_to_there() {
    for other_data in [b"\x07\x08!".as_slice(), b"\x90\x85\xE2"] {
        let named = [b"\x01\0CHAT_NAME=", TOKEN.as_bytes(), other_data].concat();
        let copy = format!("\0 says {TOKEN}.");
        assert!(!holds(
            &masked_memory(&[named, copy.into()].concat()),
            TOKEN
        ));
    }
}

#[test]
fn a_blocks_value_in_another_alphabet_goes_everywhere() {
    let text = "\x01\0NOTE=мои личные слова\0MODE=fast\0\0\x02\0мои личные слова\0";
    for bytes in [text.as_bytes().to_vec(), wide(text)] {
        assert!(!holds(&masked_memory(&bytes), "личные"));
    }
    // The ANSI code page.
    let left =
        masked_memory(b"\x01\0NOTE=caf\xE9 au lait two\0MODE=fast\0\0\x02\0caf\xE9 au lait two\0");
    assert!(!holds(&left, "au lait"));
}

#[test]
fn what_says_nothing_about_anyone_stays_where_it_stands_alone() {
    // Of a block: short, a folder, files of the game and of a program, a value
    // that stays, and one that is no text.
    let block = [
        "MODE=fastest",
        r"TOOLS=C:\Tools\Compilers",
        "MAP=dod_avalanche_2.bsp",
        "LIB=physics_api64.dll",
        "PROCESSOR_IDENTIFIER=Family 25 Model 97",
        "LINE=------------------",
        "NUMBER=00000000000000",
    ];
    let copies = block.map(|v| v.split_once('=').unwrap().1).join(", ");
    let text = format!("\x01\0{}\0\0\x02\0{copies}\0", block.join("\0"));
    assert!(masked(&text).ends_with(&format!("\0\x02\0{copies}\0")));
    // Of Studio's own.
    let identity = identity_with(&block.map(|v| v.split_once('=').unwrap()));
    let copies = format!("\x01\0{copies}\0");
    let left = masked_pieces(&[copies.as_bytes()], &identity).remove(0);
    assert_eq!(left, copies.as_bytes());
    // After a `=` in other text: plain words, however long.
    let text = "\x01\0\x05reason=disconnected by the server\0 disconnected by the server\0";
    assert!(masked(text).ends_with("\0 disconnected by the server\0"));
    let text = "\x01\0\x05token=disconnected\0 disconnected\0";
    assert!(masked(text).ends_with("\0 disconnected\0"));
}

#[test]
fn bytes_after_an_equals_sign_that_are_no_text_stay() {
    let code = b"\x01\0\x05g=\xC8\xD1!\xC8\xE2\xDAX\xDC\xA7e3\xF2\xB3\x19";
    assert_eq!(masked_memory(code), code);
}

#[test]
fn a_copy_cut_by_the_end_of_its_memory_goes() {
    let identity = identity_with(&[("CHAT_TOKEN", TOKEN)]);
    for cut in 0..=TOKEN.len() {
        for bytes in [
            TOKEN.as_bytes()[..cut].to_vec(),
            wide(&TOKEN[..cut]),
            // Half of a unit too.
            [wide(&TOKEN[..cut]), vec![b'?']].concat(),
        ] {
            let memory = [b"\x01\0", bytes.as_slice()].concat();
            let left = masked_pieces(&[&memory, b"\x01"], &identity).remove(0);
            let is_left = cut > 0 && holds(&left, &TOKEN[..cut]);
            assert_eq!(is_left, (1..6).contains(&cut), "{cut}");
        }
    }
}

#[test]
fn a_value_inside_a_longer_one_leaves_no_rest_of_it() {
    let longer = format!("{TOKEN}-and-more-of-it");
    let identity = identity_with(&[("A_TOKEN", TOKEN), ("B_TOKEN", &longer)]);
    // The third starts like the longer one and only holds the shorter.
    let memory = format!("\x01\0{longer}\0{TOKEN}\0{TOKEN}-b");
    let left = masked_pieces(&[memory.as_bytes(), b"\x01"], &identity).remove(0);
    let x = |len| "x".repeat(len);
    let want = [x(longer.len()), x(TOKEN.len()), x(TOKEN.len()) + "-b"].join("\0");
    assert_eq!(String::from_utf8(left).unwrap(), format!("\x01\0{want}"));
}

#[test]
fn a_module_keeps_its_name_whatever_a_variable_holds() {
    let identity = identity_with(&[("A_TOKEN", "goldsrc"), ("B_TOKEN", "physics_api64")]);
    let memory = b"\x01\0goldsrc.dll\0physics_api64.pdb\0my_physics_api64.sys\0";
    assert_eq!(masked_pieces(&[memory], &identity)[0], memory);
    // In the dump's own tables, a part of a name doesn't count either. Bytes
    // that no list of memory names are a table's.
    let identity = identity_with(&[
        ("B_TOKEN", "physics_api"),
        ("PROFILE_TEXT", "Internet Tools"),
    ]);
    let path = r"C:\Game\Internet Tools\physics_api64_x.dll";
    let mut bytes = dump_of(&[(0x1000, b"\x01")], MemoryList::Listed);
    let table = [wide(path), wide(" physics_api ")].concat();
    let table_at = bytes.len();
    bytes.extend(&table);
    mask_bytes(&mut bytes, &identity);
    let want = [wide(path), wide(" xxxxxxxxxxx ")].concat();
    assert_eq!(bytes[table_at..], want);
}

#[test]
fn a_long_value_inside_a_longer_text_goes_everywhere() {
    let long = "q7Rt2mZx9LbW4vKp".repeat(55);
    let padded = format!("{long}==");
    let first = format!("{}&n=11&m=22", &long[..320]);
    let padding = "a/".repeat(150);
    let password = "h7Rt2mZx9";
    let database = format!("postgres://app:{password}@db.example/{padding}");
    for (text, value) in [
        (format!("?state=ab12&code={long}"), long.as_str()),
        (format!("a=1&data={long}=="), &padded),
        (format!("note={first}"), &first),
        (
            // The limit falls in the middle of a letter.
            format!(
                "db=postgres://app:hé7Rt2mZx9@db.example/x{}",
                "п".repeat(3_000)
            ),
            "hé7Rt2mZx9",
        ),
        (
            "a=1&next=q7Rt2mZx9LbW4vKp=rest/ofIt88-and-more".to_string(),
            "q7Rt2mZx9LbW4vKp=rest/ofIt88-and-more",
        ),
        (format!("?state=ab12&token={long}"), &long),
        (format!("?state=ab12&token={long}&map=dod_anzio"), &long),
        (format!("--site=x --db={database}&n=1"), password),
        (format!("db={database}{}", "a/".repeat(2_000)), password),
    ] {
        for (named, copy) in [
            (text.clone().into_bytes(), wide(value)),
            (wide(&text), value.as_bytes().to_vec()),
        ] {
            let [named, copy] = [named, copy].map(|b| [b"\x01\0", b.as_slice(), b"\0\0"].concat());
            let left = masked_pieces(&[&named, &copy], &identity_with(&[]));
            assert!(!holds(&left[0], value), "{text:.60}");
            assert_all_masked(&left[1][2..copy.len() - 2]);
        }
    }
}

#[test]
fn text_with_an_equals_sign_in_every_other_unit_is_read_once() {
    // The best of a few, since other tests run meanwhile.
    let secs = |text: &str| {
        let bytes = text.repeat(200 * 1024 / text.len()).into_bytes();
        (0..4)
            .map(|_| {
                let started = std::time::Instant::now();
                masked_piece(&bytes);
                started.elapsed().as_secs_f64()
            })
            .fold(f64::INFINITY, f64::min)
    };
    let plain = secs("a1-");
    for text in ["a1=", "=", "key="] {
        // Two to three times as long; read again for each, sixteen times.
        let times = secs(text) / plain;
        assert!(times < 9.0, "{text} takes {times:.1} times as long");
    }
}

#[test]
fn a_dump_of_values_takes_no_longer_by_its_size() {
    let strings: Vec<u8> = (0..60_000)
        .flat_map(|i| format!("id{i}=q7Rt{i:012}\0q7Rt{i:012}\0").into_bytes())
        .collect();
    // Each starts with the one before.
    let nested: Vec<u8> = (1..1_500)
        .flat_map(|i| format!("id{i}=bcd1{}\0", "a".repeat(i)).into_bytes())
        .collect();
    let repeated = format!("NOTE={0}\0MODE=1\0\0{0}{0}{0}", "abc1".repeat(1_000));
    let started = std::time::Instant::now();
    for bytes in [strings, nested, repeated.into_bytes()] {
        masked_piece(&bytes);
    }
    let secs = started.elapsed().as_secs_f64();
    assert!(secs < 60.0, "{secs}");
}
