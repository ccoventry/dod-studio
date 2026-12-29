//! What Studio says of a take whose picture isn't the size its batch asked
//! for (`native::hlcr::take_size`).

use native::hlcr::take_size::WrongSize;
use native::sys::display_modes::FALLBACK_SIZE;

/// Both sizes, and why when it is the one the game falls back to.
pub fn sizes(size: &WrongSize) -> String {
    let ((width, height), (got_width, got_height)) = (size.asked, size.got);
    let why = if size.got == FALLBACK_SIZE {
        ", which is what it does with a size it doesn't know"
    } else {
        ""
    };
    format!("the game captured {got_width}x{got_height} instead of {width}x{height}{why}")
}

/// Why the batch stopped, for the Capture page and its toast.
pub fn batch_stopped(size: &WrongSize) -> String {
    format!(
        "Batch stopped: {}. Every other clip would be the same. Pick another Width and Height on Configuration → Output Format and capture again.",
        sizes(size)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_only_given_for_the_games_own_size() {
        let wrong = |got| WrongSize {
            asked: (854, 480),
            got,
        };
        let fell_back = batch_stopped(&wrong((640, 480)));
        assert!(fell_back.contains("captured 640x480 instead of 854x480, which is what it does"));
        assert!(!sizes(&wrong((800, 600))).contains("doesn't know"));
    }
}
