//! Every cvar's value, asked from a game DoD Studio launched (#478).
//!
//! The hook DLL (`goldsrc-hooks/src/cvar_list.rs`) serves
//! `\\.\pipe\dodstudio-hl-<pid>-cvars` in every game Studio starts. Opening
//! it is one request: the game reads its cvar list on its own thread at the
//! next frame and writes a hello line, one `name<TAB>flags<TAB>value` line per
//! cvar and an `end <count>` line, then closes. Reading changes nothing in
//! the game. A game without the pipe (not started by Studio, or a hook from
//! before #478) is [`CvarAnswer::NotListening`].

use std::io::Read;
use std::time::Duration;

/// The game's cvars pipe. Must match `goldsrc-hooks`'
/// `cvar_list::cvars_pipe_name` to the character.
pub fn cvars_pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\dodstudio-hl-{pid}-cvars")
}

/// The hook's first line; must match `cvar_list::HELLO`.
const HELLO: &str = "dodstudio-hooks cvars 1";
/// The hook's answer when no frame ran in time; must match `cvar_list::BUSY`.
const BUSY: &str = "busy";
/// `cvardef.h`'s `FCVAR_PROTECTED`: the hook sends no value for one.
const FCVAR_PROTECTED: i32 = 1 << 5;

/// One cvar as the game has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCvar {
    pub name: String,
    pub flags: i32,
    pub value: String,
}

impl LiveCvar {
    /// A password: the game sent no value.
    pub fn is_protected(&self) -> bool {
        self.flags & FCVAR_PROTECTED != 0
    }
}

/// What the game said.
#[derive(Debug, PartialEq, Eq)]
pub enum CvarAnswer {
    /// Every cvar, in the engine's list order.
    Values(Vec<LiveCvar>),
    /// No game with that pid serves the pipe.
    NotListening,
    /// The game ran no frame in time (a map loading); ask again.
    Busy,
}

/// The pipe serves one client at a time and is made again after each, so a
/// second client gets "busy", or for a moment "not found". Either is tried
/// again this many times, this far apart.
const RETRIES: u32 = 8;
const RETRY_WAIT: Duration = Duration::from_millis(25);
/// `ERROR_PIPE_BUSY`.
const ERROR_PIPE_BUSY: i32 = 231;
/// The game waits up to 3 s for a frame; this covers that and the read.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Asks the game running as `pid` for every cvar. Waits at most
/// [`ANSWER_TIMEOUT`]; call it off the UI thread.
pub fn read_cvars(pid: u32) -> Result<CvarAnswer, String> {
    let name = cvars_pipe_name(pid);
    let mut attempt = 0;
    let pipe = loop {
        match std::fs::OpenOptions::new().read(true).open(&name) {
            Ok(pipe) => break pipe,
            Err(e)
                if (e.kind() == std::io::ErrorKind::NotFound
                    || e.raw_os_error() == Some(ERROR_PIPE_BUSY))
                    && attempt < RETRIES =>
            {
                attempt += 1;
                std::thread::sleep(RETRY_WAIT);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(CvarAnswer::NotListening);
            }
            Err(e) => return Err(crate::messages::game_remote::could_not_open_pipe(name, e)),
        }
    };
    // A read on a pipe can't time out by itself: it runs on a thread of its
    // own, which ends when the game closes its end.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut pipe = pipe;
        let mut bytes = Vec::new();
        let read = pipe.read_to_end(&mut bytes);
        // A pipe the game disconnected ends in an error rather than at its
        // end; what came before it is the answer, and the parse below says
        // whether it is whole.
        let _ = sender.send(match read {
            Err(e) if bytes.is_empty() => Err(e),
            _ => Ok(bytes),
        });
    });
    let bytes = match receiver.recv_timeout(ANSWER_TIMEOUT) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(e)) => return Err(crate::messages::game_remote::could_not_read_pipe(name, e)),
        Err(_) => {
            return Err(crate::messages::game_remote::cvar_answer_timed_out(
                name,
                ANSWER_TIMEOUT.as_secs(),
            ));
        }
    };
    parse_answer(&name, &String::from_utf8_lossy(&bytes))
}

/// Reads the hook's answer (see the module doc).
pub fn parse_answer(name: &str, text: &str) -> Result<CvarAnswer, String> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    if first != HELLO {
        return Err(crate::messages::game_remote::unexpected_cvar_answer(
            name, first,
        ));
    }
    let mut cvars = Vec::new();
    for line in lines {
        if line == BUSY && cvars.is_empty() {
            return Ok(CvarAnswer::Busy);
        }
        if line.starts_with("end ") {
            return Ok(CvarAnswer::Values(cvars));
        }
        let mut fields = line.splitn(3, '\t');
        let (Some(cvar), Some(flags), Some(value)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        cvars.push(LiveCvar {
            name: cvar.to_string(),
            flags: flags.parse().unwrap_or(0),
            value: value.to_string(),
        });
    }
    Err(crate::messages::game_remote::cvar_answer_cut_short(
        name,
        cvars.len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipe_is_named_after_the_game_process() {
        // goldsrc-hooks' cvar_list.rs pins the same string.
        assert_eq!(cvars_pipe_name(4242), r"\\.\pipe\dodstudio-hl-4242-cvars");
    }

    #[test]
    fn an_answer_lists_every_cvar_until_its_end_line() {
        let text =
            "dodstudio-hooks cvars 1\nr_decals\t1\t4096\nname\t3\tm00 cat\npassword\t32\t\nend 3\n";
        let Ok(CvarAnswer::Values(cvars)) = parse_answer("p", text) else {
            panic!("not values");
        };
        assert_eq!(cvars.len(), 3);
        assert_eq!(
            cvars[1],
            LiveCvar {
                name: "name".into(),
                flags: 3,
                value: "m00 cat".into()
            }
        );
        assert!(cvars[2].is_protected());
        assert!(!cvars[0].is_protected());
    }

    #[test]
    fn a_busy_game_says_so() {
        assert_eq!(
            parse_answer("p", "dodstudio-hooks cvars 1\nbusy\n"),
            Ok(CvarAnswer::Busy)
        );
    }

    #[test]
    fn a_cut_short_or_foreign_answer_is_an_error() {
        assert!(parse_answer("p", "dodstudio-hooks cvars 1\nr_decals\t1\t4096\n").is_err());
        assert!(parse_answer("p", "hello\nend 0\n").is_err());
        assert!(parse_answer("p", "").is_err());
    }

    #[test]
    fn a_game_with_no_pipe_is_reported_as_not_listening() {
        assert_eq!(read_cvars(u32::MAX - 7), Ok(CvarAnswer::NotListening));
    }
}
