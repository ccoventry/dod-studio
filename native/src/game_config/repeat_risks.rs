//! Lines in the game's start-up configs that shouldn't run a second time.
//!
//! A Seek Between Clips batch runs `autoexec.cfg` and `config.cfg` again
//! before each demo (`patch::configs_again`). A line that sets a value does
//! the same thing every time. A few don't: `connect` leaves the batch for a
//! server, `quit` closes the game, `incrementvar` moves a value one step
//! further each time. With one of those in reach, the batch doesn't run the
//! configs again.
//!
//! Read-only, like the config scan (`cfg_scan.rs`), but it fails the other
//! way: that scan skips a file it can't read, and here such a file counts as
//! a risk, since nothing says what is in it. So it walks the files itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::cfg_scan::{commands_in, exec_search_dirs, resolve_exec};
use super::console_line::console_words;

/// The configs a batch runs again, in that order.
const RERUN: [&str; 2] = ["autoexec.cfg", "config.cfg"];

/// Commands that act again each time they run, or that hold back or replace
/// what the batch sent after them.
const NOT_TWICE: &[&str] = &[
    // Leave the menu or the demo, for a server, a map or another demo.
    "connect",
    "reconnect",
    "retry",
    "disconnect",
    "map",
    "changelevel",
    "changelevel2",
    "load",
    "reload",
    "restart",
    "killserver",
    "playdemo",
    "viewdemo",
    "timedemo",
    "startdemos",
    "demos",
    "stopdemo",
    "ds_demo_reload",
    "ds_demo_review",
    "ds_capture_batch",
    // Close or restart the game.
    "quit",
    "exit",
    "_restart",
    // Start or stop a recording.
    "record",
    "stop",
    "startmovie",
    "endmovie",
    "mirv_recordmovie_start",
    "mirv_recordmovie_stop",
    "mirv_agr",
    // Leaves the rest of the config for the next frame, so the demo's load
    // may run in the middle of it.
    "wait",
    // Go one step further, or flip, each time.
    "incrementvar",
    "sizeup",
    "sizedown",
    "pause",
    "toggleconsole",
];

/// Bounds on the files read, so an `exec` chain can't hang a batch's start.
/// Past one, the file counts as unread.
const MAX_DEPTH: usize = 8;
const MAX_READS: usize = 256;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Something that keeps the configs from running again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepeatRisk {
    /// `command` (its name only) runs from this line, itself or through an
    /// alias.
    Command {
        command: String,
        file: PathBuf,
        line: usize,
    },
    /// The game runs this file and Studio couldn't check it.
    Unread { file: PathBuf },
}

/// The first line of the configs in `game_dir` (`<hl.exe dir>/dod`), or of a
/// file they `exec`, that shouldn't run twice; `None` when all may.
pub fn first_repeat_risk(game_dir: &Path) -> Option<RepeatRisk> {
    let mut walk = Walk {
        dirs: exec_search_dirs(game_dir),
        open: Vec::new(),
        aliases: HashMap::new(),
        reads: 0,
    };
    // Twice, as the game will: an alias used above the line that makes it
    // does nothing on the first run and works on the second.
    (0..2)
        .flat_map(|_| RERUN)
        .find_map(|config| walk.exec(config))
}

/// The way through the configs, with the aliases made so far.
struct Walk {
    dirs: Vec<PathBuf>,
    /// The files open above the current line: an `exec` of one is a loop.
    open: Vec<PathBuf>,
    aliases: HashMap<String, String>,
    reads: usize,
}

impl Walk {
    fn exec(&mut self, target: &str) -> Option<RepeatRisk> {
        let file = resolve_exec(&self.dirs, target)?;
        if self.open.contains(&file) {
            return None;
        }
        let Some(text) = self.read(&file) else {
            return Some(RepeatRisk::Unread { file });
        };
        self.open.push(file.clone());
        let found = text.lines().enumerate().find_map(|(index, line)| {
            commands_in(line)
                .iter()
                .find_map(|command| self.run(command, &file, index + 1, 0))
        });
        self.open.pop();
        found
    }

    /// `file`'s text; `None` when it can't be read or a bound is reached. A
    /// name in another code page than UTF-8 leaves the rest readable.
    fn read(&mut self, file: &Path) -> Option<String> {
        self.reads += 1;
        if self.open.len() >= MAX_DEPTH || self.reads > MAX_READS {
            return None;
        }
        if std::fs::metadata(file).ok()?.len() > MAX_FILE_BYTES {
            return None;
        }
        let bytes = std::fs::read(file).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Follows one command on `line` of `file`; `inside` counts the aliases
    /// it came through.
    fn run(
        &mut self,
        command: &str,
        file: &Path,
        line: usize,
        inside: usize,
    ) -> Option<RepeatRisk> {
        let words = console_words(command);
        let name = words.first()?.to_lowercase();
        if name == "alias" {
            if let Some(alias) = words.get(1) {
                self.aliases
                    .insert(alias.to_lowercase(), words[2..].join(" "));
            }
            return None;
        }
        if name == "exec" {
            return self.exec(words.get(1)?);
        }
        // The engine looks for a command before it looks for an alias.
        if NOT_TWICE.contains(&name.as_str()) {
            return Some(RepeatRisk::Command {
                command: name,
                file: file.to_path_buf(),
                line,
            });
        }
        let body = self.aliases.get(&name)?.clone();
        if inside >= MAX_DEPTH {
            return None;
        }
        commands_in(&body)
            .iter()
            .find_map(|command| self.run(command, file, line, inside + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// A game folder with `files`, and what the check says of it.
    fn risk(tag: &str, files: &[(&str, &[u8])]) -> Option<RepeatRisk> {
        let scratch = Scratch::new(tag);
        let dod = scratch.path().join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        for (name, text) in files {
            std::fs::write(dod.join(name), text).unwrap();
        }
        first_repeat_risk(&dod)
    }

    /// The risky command's name, its file's name and its line.
    fn found(risk: Option<RepeatRisk>) -> Option<(String, String, usize)> {
        match risk? {
            RepeatRisk::Command {
                command,
                file,
                line,
            } => {
                let file = file.file_name().unwrap().to_string_lossy().into_owned();
                Some((command, file, line))
            }
            RepeatRisk::Unread { file } => panic!("unread: {}", file.display()),
        }
    }

    fn at(command: &str, file: &str, line: usize) -> Option<(String, String, usize)> {
        Some((command.to_string(), file.to_string(), line))
    }

    #[test]
    fn ordinary_configs_may_run_again() {
        let config = b"unbindall\nbind \"F5\" \"connect 10.0.0.1\"\nbind w +forward\n\
            volume \"0.5\"\ngamma 3 // then connect\nalias go \"connect 10.0.0.1\"\n\
            exec userconfig.cfg\n";
        assert_eq!(risk("risk_none", &[("config.cfg", config)]), None);
        assert_eq!(risk("risk_no_configs", &[]), None);
    }

    #[test]
    fn a_line_that_acts_again_is_named_with_its_file_and_line() {
        let risky = risk(
            "risk_connect",
            &[
                ("autoexec.cfg", b"volume 1\n"),
                ("config.cfg", b"gamma 3\nexec movie.cfg\n"),
                ("movie.cfg", b"fps_max 100; Connect 10.0.0.1\n"),
            ],
        );
        assert_eq!(found(risky), at("connect", "movie.cfg", 1));
    }

    #[test]
    fn an_alias_the_config_runs_is_followed() {
        let risky = risk(
            "risk_alias",
            &[(
                "autoexec.cfg",
                b"alias a \"volume 1; B\"\nalias b \"quit\"\na\n",
            )],
        );
        assert_eq!(found(risky), at("quit", "autoexec.cfg", 3));
    }

    #[test]
    fn an_alias_made_after_its_use_acts_on_the_second_run() {
        let risky = risk(
            "risk_alias_late",
            &[("config.cfg", b"go\nalias go \"playdemo x\"\n")],
        );
        assert_eq!(found(risky), at("playdemo", "config.cfg", 1));
    }

    #[test]
    fn a_name_that_is_not_utf8_hides_nothing() {
        let risky = risk(
            "risk_latin1",
            &[("config.cfg", b"name \"J\xfcrgen\"\nquit\n")],
        );
        assert_eq!(found(risky), at("quit", "config.cfg", 2));
    }

    #[test]
    fn a_config_too_large_to_check_is_a_risk() {
        let large = vec![b'\n'; MAX_FILE_BYTES as usize + 1];
        assert!(matches!(
            risk("risk_large", &[("config.cfg", &large)]),
            Some(RepeatRisk::Unread { .. })
        ));
    }

    #[test]
    fn configs_and_aliases_that_loop_end() {
        assert_eq!(
            risk(
                "risk_loop",
                &[
                    ("config.cfg", b"exec a.cfg\nalias x \"y\"\nalias y x\nx\n"),
                    ("a.cfg", b"exec config.cfg\nvolume 1\n"),
                ],
            ),
            None
        );
    }
}
