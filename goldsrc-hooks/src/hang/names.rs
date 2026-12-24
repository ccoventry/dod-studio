//! The function a stuck address is in, for the `HANG:` lines (#1406).
//!
//! `module+offset` alone sends whoever reads a user's log to a disassembler.
//! For the functions this project has already named (`names_table.rs`,
//! written by `goldsrc-hooks/tools/hang_names.py` from the hand-checked
//! `hw.dll` names of both engine builds and `client.dll`'s exports), the line
//! also says `in Cbuf_Execute+0x15`. A table holds one build of one DLL, picked
//! by the `TimeDateStamp` and `SizeOfImage` in the loaded module's headers, so
//! an unknown build (the 2017 build 7561, a game update) gets no names, never
//! wrong ones. An address outside every named function gets none either.
//!
//! Runs on the watchdog thread after the engine thread is resumed, once per
//! hang: nothing here is on the frame path.

/// One named function: `start..start + len` in its module, as offsets, `len`
/// running to the end of its last instruction (no padding after it).
pub(super) struct Function {
    pub start: u32,
    pub len: u32,
    /// Whether the last instruction is a `call` (one that never returns, as
    /// `Host_Error`'s): only then is a return address at `start + len` this
    /// function's. Otherwise that address is the next function's first byte.
    pub ends_in_call: bool,
    pub name: &'static str,
}

/// The named functions of one build of one DLL, sorted by `start`.
pub(super) struct Table {
    /// The module's file name, compared without case.
    pub module: &'static str,
    /// Which build, for the table's readers; the lookup goes by `stamp` and `size`.
    #[allow(dead_code, reason = "only the tests read it")]
    pub build: &'static str,
    /// The build's `TimeDateStamp` and `SizeOfImage`.
    pub stamp: u32,
    pub size: u32,
    pub functions: &'static [Function],
}

/// Where an address sits in a stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    /// The instruction pointer: the instruction itself.
    Current,
    /// A return address: the call is the instruction just before it, and a
    /// call that ends its function (`ends_in_call`) returns to the byte just
    /// past it.
    Return,
    /// A stack dword that points into a module: a return address, or a
    /// function pointer passed as an argument. One that is exactly a named
    /// function's start is taken as a pointer to that function; any other as
    /// a return address.
    Scanned,
}

/// `(name, offset into the function)` for `rva` in `module` with the build
/// `identity`, or `None` where no table names it.
pub(super) fn find(
    tables: &[Table],
    module: &str,
    identity: (u32, u32),
    rva: usize,
    kind: Kind,
) -> Option<(&'static str, usize)> {
    let table = tables
        .iter()
        .find(|t| t.module.eq_ignore_ascii_case(module) && (t.stamp, t.size) == identity)?;
    let rva32 = u32::try_from(rva).ok()?;
    let starts_one = table.functions.iter().any(|f| f.start == rva32);
    // The byte the lookup goes by: a return address's call is before it.
    let probe = match kind {
        Kind::Current => rva32,
        Kind::Scanned if starts_one => rva32,
        Kind::Return | Kind::Scanned => rva32.checked_sub(1)?,
    };
    let after = table.functions.partition_point(|f| f.start <= probe);
    let function = &table.functions[after.checked_sub(1)?];
    if probe - function.start >= function.len {
        return None;
    }
    // Just past the end is this function's only after a call that ends it.
    let past_end = rva32 - function.start >= function.len;
    (!past_end || function.ends_in_call).then(|| (function.name, rva - function.start as usize))
}

/// ` in Name+0x12` for an address in a named function, else empty: the
/// suffix the `HANG:` lines put after `module+offset`.
pub(super) fn suffix(address: usize, kind: Kind) -> String {
    match label(address, kind) {
        Some((name, offset)) => format!(" in {name}+{offset:#x}"),
        None => String::new(),
    }
}

/// The tables are 32-bit `hl.exe`'s modules; in a host build (the tests) no
/// module matches one, so nothing is named.
fn label(address: usize, kind: Kind) -> Option<(&'static str, usize)> {
    let tables = super::names_table::TABLES;
    let (module, base) = crate::crash::module_at(address)?;
    // Only a module a table covers has its headers read: `hw.dll` and
    // `client.dll`, which stay loaded for the whole session, so the engine
    // thread (running again by now) can't unload one under this read.
    if !tables
        .iter()
        .any(|t| t.module.eq_ignore_ascii_case(&module))
    {
        return None;
    }
    // Safety: `base` is the allocation base of a loaded image (`module_at`
    // found its file name), so its PE headers are mapped.
    let identity = unsafe { crate::pe::image_identity(base as *mut u8) }?;
    find(tables, &module, identity, address - base, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRE: (u32, u32) = (0x5f3d_8dcc, 0x0125_9000);

    const FUNCTIONS: &[Function] = &[
        // Ends in `ret` at 0x2758d.
        Function {
            start: 0x27570,
            len: 0x1e,
            ends_in_call: false,
            name: "Cbuf_Execute",
        },
        Function {
            start: 0x286a0,
            len: 0x15,
            ends_in_call: false,
            name: "Cmd_ExecuteString",
        },
        // Ends in a call that never returns.
        Function {
            start: 0x55f60,
            len: 0xdb,
            ends_in_call: true,
            name: "Host_Error",
        },
    ];

    const TABLES: &[Table] = &[Table {
        module: "hw.dll",
        build: "pre-Anniversary",
        stamp: PRE.0,
        size: PRE.1,
        functions: FUNCTIONS,
    }];

    #[test]
    fn an_address_in_a_module_no_table_covers_gets_no_suffix() {
        let own_code = suffix as fn(usize, Kind) -> String as usize;
        assert_eq!(suffix(own_code, Kind::Current), "");
        assert_eq!(suffix(0, Kind::Return), "");
    }

    #[test]
    fn an_address_inside_a_named_function_gets_its_name_and_offset() {
        assert_eq!(
            find(TABLES, "hw.dll", PRE, 0x2758a, Kind::Return),
            Some(("Cbuf_Execute", 0x1a))
        );
        assert_eq!(
            find(TABLES, "hw.dll", PRE, 0x286a0, Kind::Current),
            Some(("Cmd_ExecuteString", 0))
        );
    }

    #[test]
    fn the_module_name_is_matched_without_case() {
        assert_eq!(
            find(TABLES, "HW.DLL", PRE, 0x27571, Kind::Current),
            Some(("Cbuf_Execute", 1))
        );
    }

    #[test]
    fn just_past_the_end_is_the_function_only_when_a_call_ends_it() {
        // Host_Error's last call never returns: its return address is the
        // byte past the end.
        assert_eq!(
            find(TABLES, "hw.dll", PRE, 0x5603b, Kind::Return),
            Some(("Host_Error", 0xdb))
        );
        assert_eq!(
            find(TABLES, "hw.dll", PRE, 0x5603b, Kind::Scanned),
            Some(("Host_Error", 0xdb))
        );
        assert_eq!(find(TABLES, "hw.dll", PRE, 0x5603b, Kind::Current), None);
        // Cbuf_Execute ends in `ret`: the byte past it is somebody else's
        // (a pointer to the next function, or padding).
        for kind in [Kind::Return, Kind::Scanned, Kind::Current] {
            assert_eq!(find(TABLES, "hw.dll", PRE, 0x2758e, kind), None, "{kind:?}");
        }
    }

    #[test]
    fn a_scanned_dword_at_a_named_start_is_that_function_else_a_return_address() {
        assert_eq!(
            find(TABLES, "hw.dll", PRE, 0x286a0, Kind::Scanned),
            Some(("Cmd_ExecuteString", 0))
        );
        assert_eq!(
            find(TABLES, "hw.dll", PRE, 0x286a0, Kind::Return),
            None,
            "0x2869f is in no named function"
        );
        assert_eq!(
            find(TABLES, "hw.dll", PRE, 0x2758a, Kind::Scanned),
            Some(("Cbuf_Execute", 0x1a))
        );
        assert_eq!(find(TABLES, "hw.dll", PRE, 0x27590, Kind::Scanned), None);
    }

    #[test]
    fn addresses_between_before_or_after_the_named_functions_get_none() {
        for rva in [0, 0x2756f, 0x27590, 0x28000, 0x286c0, 0xffff_0000] {
            assert_eq!(
                find(TABLES, "hw.dll", PRE, rva, Kind::Current),
                None,
                "{rva:#x}"
            );
        }
        assert_eq!(find(TABLES, "hw.dll", PRE, 0, Kind::Return), None);
    }

    #[test]
    fn another_build_or_module_gets_no_names() {
        let build_7561 = (0x5a00_0000, 0x0125_9000);
        assert_eq!(
            find(TABLES, "hw.dll", build_7561, 0x27571, Kind::Current),
            None
        );
        assert_eq!(
            find(TABLES, "client.dll", PRE, 0x27571, Kind::Current),
            None
        );
    }

    #[test]
    fn the_generated_tables_are_sorted_without_overlaps_and_unique_per_build() {
        let tables = crate::hang::names_table::TABLES;
        assert!(
            tables.len() >= 3,
            "pre and Anniversary hw.dll, and client.dll"
        );
        for (i, t) in tables.iter().enumerate() {
            assert!(!t.functions.is_empty(), "{} {}", t.module, t.build);
            for pair in t.functions.windows(2) {
                assert!(
                    pair[0].start + pair[0].len <= pair[1].start,
                    "{} {}: {} overlaps {}",
                    t.module,
                    t.build,
                    pair[0].name,
                    pair[1].name
                );
            }
            assert!(t.functions.iter().all(|f| f.len > 0));
            for other in &tables[i + 1..] {
                assert!(
                    !(other.module.eq_ignore_ascii_case(t.module)
                        && (other.stamp, other.size) == (t.stamp, t.size)),
                    "two tables for one build of {}",
                    t.module
                );
            }
        }
    }

    #[test]
    fn both_engine_builds_name_the_command_path() {
        // A typed command runs under `Cbuf_Execute`, so `ds_debug_hang_test`'s
        // stall shows a name on either build.
        for build in ["pre-Anniversary", "25th Anniversary"] {
            let table = crate::hang::names_table::TABLES
                .iter()
                .find(|t| t.module == "hw.dll" && t.build == build)
                .expect(build);
            for name in ["Cbuf_Execute", "Cmd_ExecuteString"] {
                assert!(
                    table.functions.iter().any(|f| f.name == name),
                    "{build} names {name}"
                );
            }
        }
    }
}
