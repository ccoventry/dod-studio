//! Sending the game demos that play as they are (#1962): they are compared
//! with what was checked at the last moment Studio can, once the game takes
//! commands and just before it is sent any. Launch Preview and Review
//! highlights both send through here; a batch asks
//! `batch_copies::PlayedCopies::capture_jobs` before it starts its game.

use native::patch::settled_demo::CheckedDemos;
use native::sys::game_remote::{Sent, send_console_commands};

/// A send that finds no pipe tries again this many times, this far apart. The
/// hook keeps one pipe for the game's life (#2265), but a hook DLL from before
/// that, which a locally built Studio's DLL override can name, closes its pipe
/// after each client and makes it again.
const REOPEN_TRIES: u32 = 20;
const REOPEN_WAIT: std::time::Duration = std::time::Duration::from_millis(25);

/// Why the game was sent nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum NotSent {
    /// A demo isn't the file that was checked any more, or may be being
    /// written: the line saying which, for the user.
    Refused(String),
    /// The game couldn't be sent to.
    Failed(String),
}

/// Sends `lines` to the game running as `pid`, if every one of `originals` is
/// still the file that was checked. They are looked at only once that game
/// takes commands, so a caller may ask over and over while it starts: each
/// look reads every demo, which takes a while on a network drive, and keeps
/// other programs from writing to it meanwhile.
pub fn send_checked(pid: u32, lines: &[String], originals: &CheckedDemos) -> Result<Sent, NotSent> {
    send_checked_after(pid, lines, originals, || {})
}

/// [`send_checked`], with `before` run once the demos have passed and the lines go.
pub fn send_checked_after(
    pid: u32,
    lines: &[String],
    originals: &CheckedDemos,
    before: impl FnOnce(),
) -> Result<Sent, NotSent> {
    send_if(pid, lines, || {
        crate::trimmed_demos::check_originals(originals)?;
        before();
        Ok(())
    })
}

/// [`send_checked`] with any `check`, asked once; its `Err` refuses. The game's
/// pipe, which takes one client at a time, is left free meanwhile, so a slow
/// check doesn't keep others (Stop review, the Players box) from the game.
fn send_if(
    pid: u32,
    lines: &[String],
    check: impl FnOnce() -> Result<(), String>,
) -> Result<Sent, NotSent> {
    let send = |lines| send_console_commands(pid, lines).map_err(NotSent::Failed);
    // An empty message runs nothing: it only asks whether the game listens.
    if send(&[])? == Sent::NotListening {
        return Ok(Sent::NotListening);
    }
    check().map_err(NotSent::Refused)?;
    for _ in 0..REOPEN_TRIES {
        if send(lines)? == Sent::Delivered {
            return Ok(Sent::Delivered);
        }
        std::thread::sleep(REOPEN_WAIT);
    }
    Ok(Sent::NotListening)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::test_support::{CheckedDemo, FakeGame};

    #[test]
    fn a_game_is_sent_the_lines_while_the_demo_is_the_one_checked() {
        let demo = CheckedDemo::new("hand_over_same");
        let game = FakeGame::start();
        let sent = send_checked(game.pid, &["echo a".to_string()], &demo.originals);
        assert_eq!(sent, Ok(Sent::Delivered));
        assert_eq!(game.received(), "echo a\n");
    }

    #[test]
    fn a_game_is_sent_nothing_once_the_demo_was_replaced() {
        let demo = CheckedDemo::new("hand_over_replaced");
        let game = FakeGame::start();
        demo.replace();
        let sent = send_checked(game.pid, &["echo a".to_string()], &demo.originals);
        assert!(matches!(&sent, Err(NotSent::Refused(line)) if line.starts_with("a.dem")));
        assert_eq!(game.received(), "");
    }

    #[test]
    fn the_demo_is_not_looked_at_while_no_game_takes_commands() {
        let demo = CheckedDemo::new("hand_over_no_game");
        demo.replace();
        let sent = send_checked(FakeGame::unused_pid(), &[], &demo.originals);
        assert_eq!(sent, Ok(Sent::NotListening));
    }

    #[test]
    fn others_can_send_to_the_game_while_the_demos_are_compared() {
        let game = FakeGame::start();
        let sent = send_if(game.pid, &["echo review".to_string()], || {
            let other = send_console_commands(game.pid, &["echo other".to_string()]);
            assert_eq!(other, Ok(Sent::Delivered));
            Ok(())
        });
        assert_eq!(sent, Ok(Sent::Delivered));
        assert_eq!(game.received(), "echo other\necho review\n");
    }

    /// A pipe that is gone after the compare and there again a moment later, as
    /// an older hook DLL's is: the send waits for it rather than comparing the
    /// demos once more.
    #[test]
    fn a_pipe_that_is_opening_again_is_waited_for_without_another_compare() {
        let game = FakeGame::start();
        let pid = game.pid;
        let mut reopening = None;
        let sent = send_if(pid, &["echo a".to_string()], || {
            game.received();
            reopening = Some(std::thread::spawn(move || {
                std::thread::sleep(REOPEN_WAIT * 2);
                FakeGame::start_as(pid)
            }));
            Ok(())
        });
        assert_eq!(sent, Ok(Sent::Delivered));
        assert_eq!(reopening.unwrap().join().unwrap().received(), "echo a\n");
    }
}
