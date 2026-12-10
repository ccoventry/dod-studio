//! Sending the game demos that play as they are (#1962): they are compared
//! with what was checked at the last moment Studio can, once the game is
//! connected and before anything is sent to it. Launch Preview and Review
//! highlights both send through here; a batch asks
//! `batch_copies::PlayedCopies::capture_jobs` before it starts its game.

use native::patch::settled_demo::CheckedDemos;
use native::sys::game_remote::{self, Sent};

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
    let Some(game) = game_remote::connect(pid).map_err(NotSent::Failed)? else {
        return Ok(Sent::NotListening);
    };
    crate::trimmed_demos::check_originals(originals).map_err(NotSent::Refused)?;
    game.send(lines).map_err(NotSent::Failed)?;
    Ok(Sent::Delivered)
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
}
