//! Whether an install's engine is a build goldsrc-hooks was checked against.
//!
//! The hook DLL finds its way into `GameUI.dll`, `FileSystem_Stdio.dll`,
//! `vgui2.dll`, `DemoPlayer.dll` and parts of `hw.dll` by per-build tables
//! keyed on each DLL's PE `TimeDateStamp` and `SizeOfImage`. On any other
//! build the modules that need that DLL turn themselves off and say so only
//! in the hook's log, so a player on a build it doesn't know loses the
//! in-game DoD Studio window without a word. Studio reads the same
//! identities from the install's files (read only) and warns instead.
//!
//! [`EngineDll::accepted`] is the list Studio holds;
//! `source-checks/tests/engine_builds.rs` checks it against every identity
//! the hook's tables accept, so a build added to the hook is never warned
//! about. This is not [`super::installs::build_of`], which tells the two
//! engine families apart (packet-entity limit, menu scale) and calls a 2017
//! build pre-Anniversary, which it is.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::Serialize;

use lock_recover::lock_or_recover;

/// A DLL's PE `TimeDateStamp` and `SizeOfImage`: which compile it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    pub time_date_stamp: u32,
    pub size_of_image: u32,
}

impl From<(u32, u32)> for Identity {
    fn from((time_date_stamp, size_of_image): (u32, u32)) -> Self {
        Self {
            time_date_stamp,
            size_of_image,
        }
    }
}

/// The engine DLLs the hook identifies by build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineDll {
    Hw,
    GameUi,
    FileSystem,
    Vgui2,
    DemoPlayer,
}

/// What the hook turns off when a DLL is a build it wasn't checked against,
/// in the order the warning lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HookFeature {
    /// `studio_panel` (GameUI.dll).
    StudioWindow,
    /// `demo_list_folders` (GameUI.dll, FileSystem_Stdio.dll).
    LoadDemoFolders,
    /// `engine_buttons` (GameUI.dll).
    EngineButtons,
    /// `window_layout` (GameUI.dll, vgui2.dll, hw.dll).
    WindowResizing,
    /// `demo_other_drives` (FileSystem_Stdio.dll).
    OtherDriveDemos,
    /// `map_light`, `lightmap_gamma` (hw.dll).
    MapLighting,
    /// `demo_seek` (DemoPlayer.dll).
    DemoSeek,
}

impl EngineDll {
    pub const ALL: [EngineDll; 5] = [
        EngineDll::Hw,
        EngineDll::GameUi,
        EngineDll::FileSystem,
        EngineDll::Vgui2,
        EngineDll::DemoPlayer,
    ];

    /// The file's name, as the warning shows it.
    pub fn file_name(self) -> &'static str {
        match self {
            EngineDll::Hw => "hw.dll",
            EngineDll::GameUi => "GameUI.dll",
            EngineDll::FileSystem => "FileSystem_Stdio.dll",
            EngineDll::Vgui2 => "vgui2.dll",
            EngineDll::DemoPlayer => "DemoPlayer.dll",
        }
    }

    /// Where the game loads it from, in the install folder holding `hl.exe`:
    /// GameUI from `valve\cl_dlls` whatever the `-game`, the rest beside
    /// `hl.exe`.
    fn path_in(self, install: &Path) -> PathBuf {
        match self {
            EngineDll::GameUi => install.join("valve").join("cl_dlls").join("GameUI.dll"),
            other => install.join(other.file_name()),
        }
    }

    /// Every build of this DLL goldsrc-hooks accepts. Each list holds the
    /// pre-Anniversary build (Steam's `steam_legacy` beta), the 25th
    /// Anniversary one and, but for `DemoPlayer.dll`, the 2017
    /// pre-Anniversary build 7561, as the hook's own `BUILDS` tables do. That
    /// build's `DemoPlayer.dll` is its own and not yet read (the 2020 one
    /// calls `IEngineWrapper` slots its 27-slot `hw.dll` table doesn't have),
    /// so demo seeking stays off there and Studio says so.
    pub fn accepted(self) -> &'static [Identity] {
        match self {
            EngineDll::Hw => &[
                Identity {
                    time_date_stamp: 0x5f3d_8dcc,
                    size_of_image: 0x0125_9000,
                },
                Identity {
                    time_date_stamp: 0x6704_93da,
                    size_of_image: 0x014a_a000,
                },
                Identity {
                    time_date_stamp: 0x595f_b268,
                    size_of_image: 0x0125_8000,
                },
            ],
            EngineDll::GameUi => &[
                Identity {
                    time_date_stamp: 0x5f28_cefc,
                    size_of_image: 0x000e_3000,
                },
                Identity {
                    time_date_stamp: 0x6704_99b2,
                    size_of_image: 0x000d_f000,
                },
                Identity {
                    time_date_stamp: 0x595f_b3ff,
                    size_of_image: 0x000e_2000,
                },
            ],
            EngineDll::FileSystem => &[
                Identity {
                    time_date_stamp: 0x5f28_ceff,
                    size_of_image: 0x0001_f000,
                },
                Identity {
                    time_date_stamp: 0x6704_9a0a,
                    size_of_image: 0x0001_0000,
                },
                Identity {
                    time_date_stamp: 0x595f_b404,
                    size_of_image: 0x0001_f000,
                },
            ],
            EngineDll::Vgui2 => &[
                Identity {
                    time_date_stamp: 0x5f28_cd68,
                    size_of_image: 0x0003_d000,
                },
                Identity {
                    time_date_stamp: 0x6704_91ca,
                    size_of_image: 0x0002_e000,
                },
                Identity {
                    time_date_stamp: 0x595f_b20d,
                    size_of_image: 0x0003_d000,
                },
            ],
            EngineDll::DemoPlayer => &[
                Identity {
                    time_date_stamp: 0x5f28_cf08,
                    size_of_image: 0x0002_8000,
                },
                Identity {
                    time_date_stamp: 0x6704_9a3c,
                    size_of_image: 0x0000_c000,
                },
            ],
        }
    }

    /// Whether `id` (`None`: unreadable) is a build of this DLL the hook
    /// accepts.
    pub fn accepts(self, id: Option<Identity>) -> bool {
        id.is_some_and(|id| self.accepted().contains(&id))
    }

    /// What the hook turns off when this DLL isn't an accepted build.
    pub fn features(self) -> &'static [HookFeature] {
        match self {
            EngineDll::Hw => &[HookFeature::WindowResizing, HookFeature::MapLighting],
            EngineDll::GameUi => &[
                HookFeature::StudioWindow,
                HookFeature::LoadDemoFolders,
                HookFeature::EngineButtons,
                HookFeature::WindowResizing,
            ],
            EngineDll::FileSystem => &[HookFeature::LoadDemoFolders, HookFeature::OtherDriveDemos],
            EngineDll::Vgui2 => &[HookFeature::WindowResizing],
            EngineDll::DemoPlayer => &[HookFeature::DemoSeek],
        }
    }
}

/// The engine's own build stamp, from `hw.dll`'s "Exe build:" line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExeBuild {
    /// The number the engine prints as its build (`version` in the console).
    pub number: u32,
    /// The compile date it is worked out from, `Jul 7 2017`.
    pub date: String,
}

/// An install whose engine isn't all builds the hook was checked against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unsupported {
    /// The file names of the DLLs that aren't an accepted build (or can't be
    /// read), in [`EngineDll::ALL`] order.
    pub differing: Vec<&'static str>,
    /// What stops working, each once, in [`HookFeature`] order.
    pub features: Vec<HookFeature>,
    /// The engine's build, when `hw.dll` names it.
    pub exe_build: Option<ExeBuild>,
}

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EngineCheck {
    /// Every DLL is a build the hook accepts.
    Supported,
    /// Some aren't.
    Unsupported(Unsupported),
    /// No readable `hw.dll`: not an install, which the path check reports.
    Unreadable,
}

/// The check for the DLLs' `found` identities (`None`: unreadable) and the
/// engine's `exe_build`. Pure, so the three builds can be tested by number.
pub fn classify(
    found: &[(EngineDll, Option<Identity>)],
    exe_build: Option<ExeBuild>,
) -> EngineCheck {
    let hw_readable = found
        .iter()
        .any(|(dll, id)| *dll == EngineDll::Hw && id.is_some());
    if !hw_readable {
        return EngineCheck::Unreadable;
    }
    let differing: Vec<EngineDll> = found
        .iter()
        .filter(|(dll, id)| !dll.accepts(*id))
        .map(|(dll, _)| *dll)
        .collect();
    if differing.is_empty() {
        return EngineCheck::Supported;
    }
    // The build line names the engine only when hw.dll is the unknown one: a
    // supported hw.dll with another DLL swapped or missing is a supported
    // build's number, and naming it would read as the cause.
    let exe_build = exe_build.filter(|_| differing.contains(&EngineDll::Hw));
    let mut features: Vec<HookFeature> = differing
        .iter()
        .flat_map(|dll| dll.features().iter().copied())
        .collect();
    features.sort();
    features.dedup();
    EngineCheck::Unsupported(Unsupported {
        differing: differing.iter().map(|dll| dll.file_name()).collect(),
        features,
        exe_build,
    })
}

/// The engine build in `hw_dll`'s bytes: its "Exe build: 19:53:27 Aug  3 2020
/// (%i)" format string carries the compile date, and the engine works the
/// number out from it ([`build_number`]). `None` when there is no such line.
pub fn exe_build_of(hw_dll: &[u8]) -> Option<ExeBuild> {
    const MARKER: &[u8] = b"Exe build: ";
    let at = hw_dll.windows(MARKER.len()).position(|w| w == MARKER)? + MARKER.len();
    let rest = &hw_dll[at..];
    let line = &rest[..rest.iter().position(|&b| b == b'(' || b == 0)?];
    let text = std::str::from_utf8(line).ok()?;
    // "19:53:27 Aug  3 2020": the time, then __DATE__.
    let mut parts = text.split_whitespace().skip(1);
    let (month, day, year) = (parts.next()?, parts.next()?, parts.next()?);
    let month_index = MONTHS.iter().position(|m| *m == month)?;
    let (day, year): (u32, u32) = (day.parse().ok()?, year.parse().ok()?);
    Some(ExeBuild {
        number: build_number(month_index, day, year)?,
        date: format!("{month} {day} {year}"),
    })
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAYS_IN_MONTH: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
/// The engine counts builds in days from Oct 24 1996.
const FIRST_BUILD_DAY: u32 = 34995;

/// The engine's `build_number()`: days since Oct 24 1996 by its own calendar
/// (`(int)((y - 1) * 365.25)` days to the year, a leap day after February
/// every fourth year). `None` for a month, day or year out of range (before
/// 1997 or past 9999, the most `__DATE__` can hold), so a garbled line can't
/// reach the arithmetic.
fn build_number(month_index: usize, day: u32, year: u32) -> Option<u32> {
    if month_index >= MONTHS.len() || !(1..=31).contains(&day) || !(1997..=9999).contains(&year) {
        return None;
    }
    let years = year - 1900;
    let day_of_year = DAYS_IN_MONTH.get(..month_index)?.iter().sum::<u32>() + day - 1;
    let leap_day = u32::from(years.is_multiple_of(4) && month_index > 1);
    let days = day_of_year + (years - 1) * 365 + (years - 1) / 4 + leap_day;
    days.checked_sub(FIRST_BUILD_DAY)
}

/// Reads the engine DLLs of the install holding `hl_exe` (headers only; all
/// of `hw.dll` when the build isn't supported, for its build line) and
/// classifies them. Read only. Reads a few MB, so call it off the main
/// thread.
pub fn check(hl_exe: &Path) -> EngineCheck {
    let Some(install) = hl_exe.parent() else {
        return EngineCheck::Unreadable;
    };
    let found: Vec<(EngineDll, Option<Identity>)> = EngineDll::ALL
        .iter()
        .map(|&dll| {
            let id = super::pe::image_identity(&dll.path_in(install)).ok();
            (dll, id.map(Identity::from))
        })
        .collect();
    // Only an unknown hw.dll's build line is worth reading ([`classify`]).
    let hw_differs = found
        .iter()
        .any(|(dll, id)| *dll == EngineDll::Hw && !dll.accepts(*id));
    let exe_build = if hw_differs {
        std::fs::read(EngineDll::Hw.path_in(install))
            .ok()
            .and_then(|bytes| exe_build_of(&bytes))
    } else {
        None
    };
    classify(&found, exe_build)
}

/// The installs [`log_unsupported_once`] has checked this session, by folder.
static CHECKED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Writes one activity-log line the first time this session a launch uses
/// an install whose engine isn't a build the hook was checked against;
/// nothing for a supported install or one already checked. The check
/// ([`check`], a few MB read) runs on a thread of its own, so the launch
/// that calls this never waits on it.
pub fn log_unsupported_once(hl_exe: &Path) {
    let install = hl_exe
        .parent()
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if install.is_empty() || !lock_or_recover(&CHECKED).insert(install) {
        return;
    }
    let hl_exe = hl_exe.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("engine-build-check".into())
        .spawn(move || {
            if let EngineCheck::Unsupported(found) = check(&hl_exe) {
                crate::log_markdown(&crate::messages::engine_build::unsupported_at_launch(
                    hl_exe.display(),
                    &found,
                ));
            }
        });
    if let Err(e) = spawned {
        crate::log_markdown(&crate::messages::engine_build::check_not_started(e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identities of every DLL of one build, by number.
    fn build(ids: [(u32, u32); 5]) -> Vec<(EngineDll, Option<Identity>)> {
        EngineDll::ALL
            .iter()
            .zip(ids)
            .map(|(&dll, id)| (dll, Some(Identity::from(id))))
            .collect()
    }

    const PRE: [(u32, u32); 5] = [
        (0x5f3d_8dcc, 0x0125_9000),
        (0x5f28_cefc, 0x000e_3000),
        (0x5f28_ceff, 0x0001_f000),
        (0x5f28_cd68, 0x0003_d000),
        (0x5f28_cf08, 0x0002_8000),
    ];
    const ANNIVERSARY: [(u32, u32); 5] = [
        (0x6704_93da, 0x014a_a000),
        (0x6704_99b2, 0x000d_f000),
        (0x6704_9a0a, 0x0001_0000),
        (0x6704_91ca, 0x0002_e000),
        (0x6704_9a3c, 0x0000_c000),
    ];
    /// The 2017 build (7561): its hw.dll, GameUI, file system and vgui2 are its
    /// own and accepted. Its DemoPlayer.dll is its own too and not yet read: a
    /// made-up identity stands in.
    const BUILD_7561: [(u32, u32); 5] = [
        (0x595f_b268, 0x0125_8000),
        (0x595f_b3ff, 0x000e_2000),
        (0x595f_b404, 0x0001_f000),
        (0x595f_b20d, 0x0003_d000),
        (0x595f_0000, 0x0002_8000),
    ];

    #[test]
    fn the_pre_anniversary_build_is_supported() {
        assert_eq!(classify(&build(PRE), None), EngineCheck::Supported);
    }

    #[test]
    fn the_25th_anniversary_build_is_supported() {
        assert_eq!(classify(&build(ANNIVERSARY), None), EngineCheck::Supported);
    }

    /// A build none of the tables know: the pre-Anniversary hw.dll, GameUI,
    /// file system and vgui2 one second later, its DemoPlayer.dll as it is.
    fn unknown() -> [(u32, u32); 5] {
        let mut ids = PRE;
        for id in &mut ids[..4] {
            id.0 += 1;
        }
        ids
    }

    #[test]
    fn the_2017_build_warns_only_about_its_demo_player() {
        let EngineCheck::Unsupported(found) = classify(&build(BUILD_7561), None) else {
            panic!("7561 with its own DemoPlayer.dll classified as supported");
        };
        assert_eq!(found.differing, ["DemoPlayer.dll"]);
        assert_eq!(found.features, [HookFeature::DemoSeek]);
        assert_eq!(found.exe_build, None);
    }

    #[test]
    fn an_unknown_build_lists_the_dlls_that_differ_and_what_stops_working() {
        let exe = ExeBuild {
            number: 7000,
            date: "Mar 1 2016".into(),
        };
        let EngineCheck::Unsupported(found) = classify(&build(unknown()), Some(exe.clone())) else {
            panic!("an unknown build classified as supported");
        };
        assert_eq!(
            found.differing,
            ["hw.dll", "GameUI.dll", "FileSystem_Stdio.dll", "vgui2.dll"]
        );
        assert_eq!(
            found.features,
            [
                HookFeature::StudioWindow,
                HookFeature::LoadDemoFolders,
                HookFeature::EngineButtons,
                HookFeature::WindowResizing,
                HookFeature::OtherDriveDemos,
                HookFeature::MapLighting,
            ]
        );
        assert_eq!(found.exe_build, Some(exe));
    }

    #[test]
    fn a_missing_dll_counts_as_differing() {
        let mut found = build(PRE);
        found[4].1 = None;
        let EngineCheck::Unsupported(found) = classify(&found, None) else {
            panic!("a missing DemoPlayer.dll classified as supported");
        };
        assert_eq!(found.differing, ["DemoPlayer.dll"]);
        assert_eq!(found.features, [HookFeature::DemoSeek]);
    }

    #[test]
    fn a_supported_hw_dll_never_names_its_build_for_another_dlls_difference() {
        let mut found = build(PRE);
        found[1].1 = Some(Identity::from(unknown()[1]));
        let pre_build = ExeBuild {
            number: 8684,
            date: "Aug 3 2020".into(),
        };
        let EngineCheck::Unsupported(found) = classify(&found, Some(pre_build)) else {
            panic!("a swapped GameUI.dll classified as supported");
        };
        assert_eq!(found.differing, ["GameUI.dll"]);
        assert_eq!(found.exe_build, None);
    }

    #[test]
    fn no_readable_hw_dll_is_not_an_install_to_warn_about() {
        let mut found = build(PRE);
        found[0].1 = None;
        assert_eq!(classify(&found, None), EngineCheck::Unreadable);
        assert_eq!(
            check(Path::new("no-such-folder/hl.exe")),
            EngineCheck::Unreadable
        );
    }

    #[test]
    fn the_build_number_is_the_engines_own() {
        assert_eq!(build_number(6, 7, 2017), Some(7561));
        assert_eq!(build_number(7, 3, 2020), Some(8684));
        assert_eq!(build_number(9, 7, 2024), Some(10210));
        assert_eq!(build_number(0, 1, 1990), None);
        assert_eq!(build_number(12, 1, 2020), None);
    }

    #[test]
    fn reads_the_build_from_the_exe_build_line() {
        let hw = b"..\0Exe build: 14:31:20 Jul  7 2017 (%i)\n\0..";
        assert_eq!(
            exe_build_of(hw),
            Some(ExeBuild {
                number: 7561,
                date: "Jul 7 2017".into(),
            })
        );
        assert_eq!(exe_build_of(b"no build line"), None);
        assert_eq!(exe_build_of(b"Exe build: garbled (%i)"), None);
    }

    #[test]
    fn a_garbled_build_line_reads_as_no_build() {
        for line in [
            &b"Exe build: 19:53:27 Aug  3 4294967295 (%i)"[..],
            b"Exe build: 19:53:27 Aug  3 10000 (%i)",
            b"Exe build: 19:53:27 Aug 99 2020 (%i)",
            b"Exe build: 19:53:27 Aug 0 2020 (%i)",
            b"Exe build: 19:53:27 Foo  3 2020 (%i)",
            b"Exe build: 19:53:27 Aug  3 (%i)",
            b"Exe build: 19:53:27 Aug  3 \xff\xfe (%i)",
        ] {
            assert_eq!(
                exe_build_of(line),
                None,
                "{}",
                String::from_utf8_lossy(line)
            );
        }
    }

    /// The real installs, where this PC has them.
    #[test]
    #[ignore]
    fn the_installs_on_this_pc() {
        let common = Path::new("C:/Program Files (x86)/Steam/steamapps/common");
        for install in [
            "Half-Life - PRE-Anniversary for Movies",
            "Half-Life - POST-Anniversary for Movies",
        ] {
            let exe = common.join(install).join("hl.exe");
            if exe.exists() {
                assert_eq!(check(&exe), EngineCheck::Supported, "{install}");
                let hw = std::fs::read(common.join(install).join("hw.dll")).unwrap();
                println!("{install}: {:?}", exe_build_of(&hw));
            }
        }
    }
}
