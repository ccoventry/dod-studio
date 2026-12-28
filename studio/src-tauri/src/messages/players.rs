// messages/players.rs
// Activity-log line of reading the players of demos (`player_index_cmd.rs`)
// (#237).

use native::utils::plural::counted;

/// A lane's read of the players of `total` demos ended.
pub fn players_read(done: usize, total: usize, lane: &str, unreadable: usize) -> String {
    format!(
        "[players] read the players of {done} of {} ({lane} lane), {unreadable} unreadable",
        counted(total, "demo", "demos")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_line_keeps_its_wording() {
        assert_eq!(
            players_read(1, 2, "slow", 1),
            "[players] read the players of 1 of 2 demos (slow lane), 1 unreadable"
        );
    }
}
