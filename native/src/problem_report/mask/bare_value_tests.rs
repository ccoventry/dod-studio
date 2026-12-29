//! Copies of a value that stand in a made-up dump without its name. Every
//! value here is invented.

use super::dump_tests::{holds, masked, masked_memory, masked_piece, wide};
use super::mask_bytes;
use super::test_dump::{MemoryList, dump_of};
use crate::problem_report::identity::{Identity, Variable, Variables};

const TOKEN: &str = "q7Rt2mZx9LbW4vKp";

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
        // What follows a `=` goes by its own rule.
        for beside in (0..=u8::MAX).filter(|&b| b != b'=') {
            for bytes in [value.as_bytes().to_vec(), wide(value)] {
                let memory = [&[1, 0, 0, beside], bytes.as_slice(), &[beside, 0, 0]].concat();
                let left = masked_pieces(&[&memory], &identity).remove(0);
                assert!(!holds(&left, value), "{value} beside {beside:#x}");
                assert_eq!(left[..4], memory[..4]);
                assert_eq!(left[left.len() - 3..], memory[memory.len() - 3..]);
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
    let value = "zoé two words";
    let ansi = b"zo\xE9 two words";
    let mut identity = identity_with(&[("NOTE", value)]);
    let variables = identity.variables.iter().map(|v| Variable {
        ansi_value: Some(ansi.to_vec()),
        ..v.clone()
    });
    identity.variables = Variables::from_iter(variables.collect::<Vec<_>>());
    for form in [value.as_bytes().to_vec(), wide(value), ansi.to_vec()] {
        let memory = [b"\x01\0", form.as_slice(), b"\0\0"].concat();
        let left = masked_pieces(&[&memory], &identity).remove(0);
        assert!(left[2..left.len() - 2].iter().all(|&b| b == b'x' || b == 0));
    }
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
    let text = format!("\x01\0CHAT_NAME={TOKEN}\x07\x08!\0 says {TOKEN}.");
    assert!(!holds(&masked_memory(text.as_bytes()), TOKEN));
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
    let memory = b"\x01\0goldsrc.dll\0physics_api64.exe\0my_physics_api64.dll\0";
    assert_eq!(masked_pieces(&[memory], &identity)[0], memory);
    // In the dump's own tables, a part of a name doesn't count either. Bytes
    // that no list of memory names are a table's.
    let identity = identity_with(&[("B_TOKEN", "physics_api")]);
    let mut bytes = dump_of(&[(0x1000, b"\x01")], MemoryList::Listed);
    let table = [wide(r"C:\Game\physics_api64_x.dll"), wide(" physics_api ")].concat();
    let table_at = bytes.len();
    bytes.extend(&table);
    mask_bytes(&mut bytes, &identity);
    let want = [wide(r"C:\Game\physics_api64_x.dll"), wide(" xxxxxxxxxxx ")].concat();
    assert_eq!(bytes[table_at..], want);
}

#[test]
fn a_dump_of_values_takes_no_longer_by_its_size() {
    let strings: Vec<u8> = (0..60_000)
        .flat_map(|i| format!("id{i}=q7Rt{i:012}\0q7Rt{i:012}\0").into_bytes())
        .collect();
    let started = std::time::Instant::now();
    masked_piece(&strings);
    let secs = started.elapsed().as_secs_f64();
    assert!(secs < 60.0, "{secs}");
}
