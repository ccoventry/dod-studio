//! Puts Windows' mouse acceleration back after Studio ends the game.
//!
//! DoD's `client.dll` sets the acceleration of its own while it has the mouse,
//! for every program (`SystemParametersInfo(SPI_SETMOUSE)`, #2517), and only
//! puts it back when it lets go of the mouse. A game that is killed never
//! does, so the user keeps its setting until they sign in again.
//!
//! The user's own setting is read from their profile, where Windows keeps it
//! and which the game doesn't write, not taken down before a launch: that also
//! covers a game Studio didn't start, and one an earlier killed game's setting
//! was already on for.

/// The three numbers `SPI_GETMOUSE` gives: the two thresholds, then the
/// acceleration itself (0 is off).
type Acceleration = [i32; 3];

/// What the game sets, by Valve's public `inputw32.cpp`. `-noforcemaccel`
/// leaves the user's thresholds and `-noforcemspd` their acceleration.
const GAMES: Acceleration = [0, 0, 1];

/// Puts the user's mouse acceleration back when a killed game has left its
/// own, for this session as the game set it; the user's profile is only read.
/// Says in the activity log that it did, or that Windows refused. Call it only
/// once no game is left running, whichever program has the mouse: a game kept
/// behind other windows can have set this without ever confining it.
pub fn put_back() {
    let (Some(now), Some(saved)) = (os::current(), os::saved()) else {
        return;
    };
    if let Some(line) = put_back_with(now, saved, os::set) {
        crate::log_markdown(&line);
    }
}

/// [`put_back`] from `now` to `saved` through `set`; what the log says of it,
/// `None` when there was nothing to put back.
fn put_back_with(
    now: Acceleration,
    saved: Acceleration,
    set: impl FnOnce(Acceleration) -> std::io::Result<()>,
) -> Option<String> {
    if !is_a_games(now, saved) {
        return None;
    }
    Some(match set(saved) {
        Ok(()) => crate::messages::mouse::ACCELERATION_PUT_BACK_LOG.to_string(),
        Err(e) => crate::messages::mouse::acceleration_not_put_back(e),
    })
}

/// Whether `now`, the acceleration in use, is one a game leaves behind for a
/// user whose own is `saved`. Any other is left alone: a mouse utility may
/// have set it for the session.
fn is_a_games(now: Acceleration, saved: Acceleration) -> bool {
    let [threshold_1, threshold_2, speed] = now;
    let thresholds = [threshold_1, threshold_2];
    now != saved
        && (thresholds == GAMES[..2] || thresholds == saved[..2])
        && (speed == GAMES[2] || speed == saved[2])
}

#[cfg(windows)]
mod os {
    use super::Acceleration;

    const SPI_GETMOUSE: u32 = 0x3;
    const SPI_SETMOUSE: u32 = 0x4;
    /// Neither written to the user's profile nor announced to other programs.
    const SESSION_ONLY: u32 = 0;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            value: *mut std::ffi::c_void,
            save: u32,
        ) -> i32;
    }

    pub fn current() -> Option<Acceleration> {
        let mut now = Acceleration::default();
        // SAFETY: SPI_GETMOUSE writes three ints, which `now` holds.
        let read = unsafe {
            SystemParametersInfoW(SPI_GETMOUSE, 0, now.as_mut_ptr().cast(), SESSION_ONLY)
        };
        (read != 0).then_some(now)
    }

    /// The setting in the user's profile, which Windows applies as they sign
    /// in; `None` when it isn't there whole.
    pub fn saved() -> Option<Acceleration> {
        let mouse = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Control Panel\Mouse")
            .ok()?;
        let number = |name: &str| -> Option<i32> {
            mouse.get_value::<String, _>(name).ok()?.trim().parse().ok()
        };
        Some([
            number("MouseThreshold1")?,
            number("MouseThreshold2")?,
            number("MouseSpeed")?,
        ])
    }

    /// Sets `to` for this session.
    pub fn set(mut to: Acceleration) -> std::io::Result<()> {
        // SAFETY: SPI_SETMOUSE reads three ints, which `to` holds.
        let taken =
            unsafe { SystemParametersInfoW(SPI_SETMOUSE, 0, to.as_mut_ptr().cast(), SESSION_ONLY) };
        if taken == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod os {
    use super::Acceleration;

    pub fn current() -> Option<Acceleration> {
        None
    }
    pub fn saved() -> Option<Acceleration> {
        None
    }
    pub fn set(_to: Acceleration) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS_DEFAULT: Acceleration = [6, 10, 1];
    const OFF: Acceleration = [0, 0, 0];

    #[test]
    fn a_games_setting_left_over_the_users_is_put_back() {
        assert!(is_a_games([0, 0, 1], OFF));
        assert!(is_a_games([0, 0, 1], WINDOWS_DEFAULT));
        // -noforcemspd and -noforcemaccel, each over a setting it shows on.
        assert!(is_a_games([0, 0, 2], [4, 12, 2]));
        assert!(is_a_games([6, 10, 1], [6, 10, 0]));
    }

    #[test]
    fn the_users_own_setting_is_left_alone() {
        assert!(!is_a_games(OFF, OFF));
        assert!(!is_a_games(WINDOWS_DEFAULT, WINDOWS_DEFAULT));
        assert!(!is_a_games([0, 0, 1], [0, 0, 1]));
    }

    #[test]
    fn a_setting_no_game_makes_is_left_alone() {
        assert!(!is_a_games([4, 12, 2], WINDOWS_DEFAULT));
        assert!(!is_a_games(OFF, WINDOWS_DEFAULT));
        assert!(!is_a_games([3, 0, 1], WINDOWS_DEFAULT));
    }

    #[test]
    fn a_setting_windows_refuses_to_put_back_is_logged() {
        let refuse = |_| Err(std::io::Error::other("no access"));
        let line = put_back_with(GAMES, OFF, refuse).expect("a line for the log");
        assert!(line.contains("no access"), "{line}");
        assert_eq!(put_back_with(OFF, OFF, refuse), None);
    }

    #[test]
    fn the_users_own_setting_is_what_is_put_back() {
        let mut set = None;
        let line = put_back_with(GAMES, WINDOWS_DEFAULT, |to| {
            set = Some(to);
            Ok(())
        });
        assert_eq!(set, Some(WINDOWS_DEFAULT));
        assert_eq!(
            line.as_deref(),
            Some(crate::messages::mouse::ACCELERATION_PUT_BACK_LOG)
        );
    }

    /// Changes the real mouse's acceleration, so it only runs by hand:
    /// `cargo test -p native mouse_acceleration -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "changes the real mouse's acceleration for a moment"]
    fn a_games_acceleration_left_behind_is_put_back() {
        let saved = os::saved().expect("the user's own setting");
        assert_ne!(saved, GAMES, "the user's setting is the game's own");
        os::set(GAMES).unwrap();
        put_back();
        assert_eq!(os::current(), Some(saved));
    }
}
