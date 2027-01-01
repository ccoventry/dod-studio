//! A script that stands in for FFmpeg, for the tests of runs that stand still
//! (`ffmpeg_stall`): each run does what the test says, and the test can count
//! the runs. A `.cmd` on Windows, where `ping` is the wait, and a `sh` script
//! elsewhere.

use std::path::{Path, PathBuf};

/// What one run of the stand-in does. `out` is its last argument, the file an
/// FFmpeg writes.
#[derive(Clone, Copy)]
pub(crate) enum Does {
    /// Reports 100 frames and 4 s, writes `whole` to `out` and exits 0.
    Works,
    /// Nothing, for ever.
    PrintsNothing,
    /// Reports frame 5 again and again, for ever.
    RepeatsAFrame,
    /// Writes `half` to `out`, reports the last frame, then nothing for ever:
    /// how an FFmpeg 8.1 stops.
    StopsUnfinished,
    /// Uses CPU and prints nothing until [`StandIn::go`], then works.
    IsBusy,
    /// Only starts another program and waits for it, for [`SHIM_WAIT_SECS`],
    /// then works: the `ffmpeg.exe` Chocolatey and Scoop put on PATH.
    IsAShim,
    /// Adds to `out` and prints nothing until [`StandIn::go`], then works.
    Grows,
}

/// How long [`Does::IsAShim`]'s other program runs.
pub(crate) const SHIM_WAIT_SECS: u64 = 12;

/// What the runs of each kind do, first to last; the last one is also what
/// every later run does. An empty list works.
#[derive(Clone, Copy, Default)]
pub(crate) struct Runs<'a> {
    /// Renders, segments, and Combine Clips' join.
    pub(crate) writes: &'a [Does],
    /// The join of a render's segments.
    pub(crate) segment_joins: &'a [Does],
    /// `ffmpeg -i <clip>`: one that works says it is a 2 s clip.
    pub(crate) probes: &'a [Does],
}

pub(crate) struct StandIn {
    folder: PathBuf,
    pub(crate) path: PathBuf,
}

impl StandIn {
    /// Writes the script into `folder`.
    pub(crate) fn new(folder: &Path, runs: Runs<'_>) -> Self {
        let folder = folder.join("stand_in");
        std::fs::create_dir_all(&folder).unwrap();
        let name = if cfg!(windows) {
            "ffmpeg.cmd"
        } else {
            "ffmpeg.sh"
        };
        let stand_in = Self {
            path: folder.join(name),
            folder,
        };
        stand_in.now_does(runs);
        stand_in
    }

    /// Has the runs from now on do `runs`, counted anew.
    pub(crate) fn now_does(&self, runs: Runs<'_>) {
        for file in std::fs::read_dir(&self.folder).unwrap() {
            std::fs::remove_file(file.unwrap().path()).unwrap();
        }
        let folder = self.folder.display().to_string();
        std::fs::write(&self.path, script::text(&folder, runs)).unwrap();
        // The program a shim starts: it runs the command line it is given.
        let shell = if cfg!(windows) {
            PathBuf::from(std::env::var_os("ComSpec").expect("Windows names its cmd.exe"))
        } else {
            PathBuf::from("/bin/sh")
        };
        std::fs::copy(shell, self.folder.join("real.exe")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let all = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&self.path, all).unwrap();
        }
    }

    /// Lets the runs that wait for it work.
    pub(crate) fn go(&self) {
        std::fs::write(self.folder.join("go"), b"").unwrap();
    }

    /// Whether the program a shim starts is running: Windows opens a running
    /// program's file to nobody who would write to it.
    #[cfg(windows)]
    pub(crate) fn real_one_runs(&self) -> bool {
        std::fs::OpenOptions::new()
            .write(true)
            .open(self.folder.join("real.exe"))
            .is_err()
    }

    fn count(&self, kind: &str) -> usize {
        (0..)
            .take_while(|n| self.folder.join(format!("{kind}.{n}")).exists())
            .count()
    }

    /// How many renders, segments and combines were started.
    pub(crate) fn writes(&self) -> usize {
        self.count("write")
    }

    pub(crate) fn segment_joins(&self) -> usize {
        self.count("join")
    }

    pub(crate) fn probes(&self) -> usize {
        self.count("probe")
    }
}

/// What a clip's probe prints on stderr.
const REPORT: [&str; 2] = [
    "  Duration: 00:00:02.00, start: 0.000000, bitrate: 1 kb/s",
    "  Stream #0:0: Video: h264, yuv420p, 320x240, 60 fps, 60 tbr, 15360 tbn",
];

fn or_works(does: &[Does]) -> &[Does] {
    if does.is_empty() {
        &[Does::Works]
    } else {
        does
    }
}

#[cfg(windows)]
mod script {
    use super::{Does, REPORT, Runs, SHIM_WAIT_SECS, or_works};

    pub(super) fn text(folder: &str, runs: Runs<'_>) -> String {
        let mut lines: Vec<String> = [
            "@echo off",
            "set kind=write",
            "if exist join.txt set kind=join",
            "if \"%~1\"==\"-hide_banner\" set kind=read",
            "if \"%~1\"==\"-hide_banner\" if \"%~2\"==\"-i\" set kind=probe",
            // The last argument.
            ":args",
            "if \"%~2\"==\"\" goto last",
            "shift",
            "goto args",
            ":last",
            "set \"out=%~1\"",
            "set n=0",
            ":count",
        ]
        .map(String::from)
        .to_vec();
        lines.push(format!(
            "if not exist \"{folder}\\%kind%.%n%\" goto counted"
        ));
        lines.push("set /a n=n+1 >nul".to_string());
        lines.push("goto count".to_string());
        lines.push(":counted".to_string());
        lines.push(format!("echo x>\"{folder}\\%kind%.%n%\""));
        for (kind, does) in [
            ("write", runs.writes),
            ("join", runs.segment_joins),
            ("probe", runs.probes),
            ("read", &[]),
        ] {
            let last = or_works(does).len() - 1;
            lines.push(format!(
                "if %kind%=={kind} if %n% geq {last} goto {kind}{last}"
            ));
        }
        lines.push("goto %kind%%n%".to_string());
        for (kind, does) in [
            ("write", runs.writes),
            ("join", runs.segment_joins),
            ("probe", runs.probes),
            ("read", &[]),
        ] {
            for (n, does) in or_works(does).iter().enumerate() {
                lines.push(format!(":{kind}{n}"));
                lines.extend(steps(*does, kind, &format!("{kind}{n}"), folder));
            }
        }
        lines.join("\r\n") + "\r\n"
    }

    /// `label` is this run's own, for its loops.
    fn steps(does: Does, kind: &str, label: &str, folder: &str) -> Vec<String> {
        let wait = "ping -n 2 127.0.0.1 >nul";
        let again = |line: &str| {
            vec![
                format!(":{label}a"),
                line.to_string(),
                wait.to_string(),
                format!("goto {label}a"),
            ]
        };
        let until_go = |lines: &[&str]| {
            let mut out = vec![format!(":{label}a")];
            out.push(format!("if exist \"{folder}\\go\" goto {label}b"));
            out.extend(lines.iter().map(|line| line.to_string()));
            out.extend([format!("goto {label}a"), format!(":{label}b")]);
            out.extend(steps(Does::Works, kind, label, folder));
            out
        };
        match does {
            Does::Works if kind == "probe" => {
                let mut out: Vec<String> = REPORT
                    .iter()
                    .map(|line| format!(">&2 echo {line}"))
                    .collect();
                out.push("exit /b 1".to_string());
                out
            }
            Does::Works => {
                let mut out = Vec::new();
                if kind != "read" {
                    out.push(">\"%out%\" echo whole".to_string());
                }
                out.extend(
                    ["echo frame=100", "echo out_time_us=4000000", "exit /b 0"].map(String::from),
                );
                out
            }
            Does::PrintsNothing => again("rem"),
            Does::RepeatsAFrame => again("echo frame=5"),
            Does::StopsUnfinished => {
                let mut out = vec![
                    ">\"%out%\" echo half".to_string(),
                    "echo frame=100".to_string(),
                ];
                out.extend(again("rem"));
                out
            }
            Does::IsBusy => until_go(&[]),
            Does::IsAShim => {
                let pings = SHIM_WAIT_SECS + 1;
                // For a render it holds the video open all the while, as FFmpeg does.
                let video = if kind == "write" { "3>\"%out%\" " } else { "" };
                let mut out = vec![format!(
                    "\"{folder}\\real.exe\" /d /c ping -n {pings} 127.0.0.1 {video}>nul"
                )];
                out.extend(steps(Does::Works, kind, label, folder));
                out
            }
            Does::Grows => until_go(&[">>\"%out%\" echo more", wait]),
        }
    }
}

#[cfg(not(windows))]
mod script {
    use super::{Does, REPORT, Runs, SHIM_WAIT_SECS, or_works};

    pub(super) fn text(folder: &str, runs: Runs<'_>) -> String {
        let mut lines: Vec<String> = [
            "#!/bin/sh",
            "kind=write",
            "[ -e join.txt ] && kind=join",
            "[ \"$1\" = -hide_banner ] && kind=read",
            "[ \"$1$2\" = -hide_banner-i ] && kind=probe",
            "for out in \"$@\"; do :; done",
            "n=0",
        ]
        .map(String::from)
        .to_vec();
        lines.push(format!(
            "while [ -e '{folder}'/$kind.$n ]; do n=$((n+1)); done"
        ));
        lines.push(format!("echo x > '{folder}'/$kind.$n"));
        lines.push("case $kind.$n in".to_string());
        for (kind, does) in [
            ("write", runs.writes),
            ("join", runs.segment_joins),
            ("probe", runs.probes),
            ("read", &[]),
        ] {
            let does = or_works(does);
            for (n, one) in does.iter().enumerate() {
                let n = if n + 1 == does.len() {
                    "*".to_string()
                } else {
                    n.to_string()
                };
                lines.push(format!("{kind}.{n})"));
                lines.extend(steps(*one, kind, folder));
                lines.push(";;".to_string());
            }
        }
        lines.push("esac".to_string());
        lines.join("\n") + "\n"
    }

    fn steps(does: Does, kind: &str, folder: &str) -> Vec<String> {
        let until_go = |line: &str| {
            let mut out = vec![format!("while [ ! -e '{folder}'/go ]; do {line}; done")];
            out.extend(steps(Does::Works, kind, folder));
            out
        };
        let lines: &[&str] = match does {
            Does::Works if kind == "probe" => {
                let mut out: Vec<String> = REPORT
                    .iter()
                    .map(|line| format!("echo '{line}' >&2"))
                    .collect();
                out.push("exit 1".to_string());
                return out;
            }
            Does::Works if kind == "read" => &["echo frame=100; echo out_time_us=4000000"],
            Does::Works => &["echo whole > \"$out\"; echo frame=100; echo out_time_us=4000000"],
            Does::PrintsNothing => &["exec sleep 600"],
            Does::RepeatsAFrame => &["while :; do echo frame=5; sleep 0.2; done"],
            Does::StopsUnfinished => &["echo half > \"$out\"; echo frame=100; exec sleep 600"],
            Does::IsBusy => return until_go(":"),
            Does::IsAShim => {
                let mut out = vec![format!(
                    "'{folder}'/real.exe -c 'sleep {SHIM_WAIT_SECS}; :'"
                )];
                out.extend(steps(Does::Works, kind, folder));
                return out;
            }
            Does::Grows => return until_go("echo more >> \"$out\"; sleep 0.1"),
        };
        lines.iter().map(|line| line.to_string()).collect()
    }
}
