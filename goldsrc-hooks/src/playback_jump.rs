//! Whether playback ran on between two frames or jumped: another play of a
//! demo, a seek, or a frame cut short. What a module follows from frame to
//! frame (`anim_fix`'s grenade throws, `spectator_grenade`) is stale after one.

/// Two frames whose playback clock and demo clock moved apart by more than
/// this have a seek between them.
const JUMP_SECONDS: f64 = 0.5;
/// `engine::frame::tramp_hud_frame` hands at most 1.0s to one frame; a frame
/// that long is a hitch, a pause or a load.
const CAPPED_FRAME_SECONDS: f64 = 0.999;

/// The playback clocks at one frame.
#[derive(Clone, Copy, Debug)]
pub struct PlaybackClock {
    /// `engine::client_time`.
    pub client: f64,
    /// The demo player's clock and its time scale, under `viewdemo`.
    pub world: Option<(f64, f64)>,
    /// `demo_locate::plays`: a new number is another play of a demo.
    pub play: u64,
}

impl PlaybackClock {
    /// The clocks now. Engine thread.
    pub fn now() -> Self {
        Self {
            client: crate::engine::client_time(),
            world: crate::demo_seek::clock()
                .filter(|clock| clock.active && !clock.loading)
                .map(|clock| (clock.now, f64::from(clock.time_scale))),
            play: crate::demo_locate::plays(),
        }
    }
}

/// Why the playback jumped between two frames, if it did: another play of a
/// demo, a frame the hitch cap cut short, or the demo clock moving apart from
/// the playback clock (a seek, forward or back).
pub fn jumped(before: &PlaybackClock, now: &PlaybackClock) -> Option<&'static str> {
    if before.client == 0.0 {
        return None;
    }
    if now.play != before.play {
        return Some("another play of a demo");
    }
    let elapsed = now.client - before.client;
    if elapsed >= CAPPED_FRAME_SECONDS {
        return Some("a frame of a second or more (a hitch, pause or load)");
    }
    if let (Some((was, _)), Some((is, scale))) = (before.world, now.world)
        && ((is - was) - elapsed * scale).abs() > JUMP_SECONDS
    {
        return Some("the demo jumped (a seek)");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seek_another_play_or_a_capped_frame_is_a_jump() {
        let at = |client: f64, world: f64| PlaybackClock {
            client,
            world: Some((world, 1.0)),
            play: 1,
        };
        assert_eq!(jumped(&at(0.0, 0.0), &at(5.0, 50.0)), None, "first frame");
        assert_eq!(jumped(&at(5.0, 50.0), &at(5.01, 50.01)), None);
        assert!(
            jumped(&at(5.0, 50.0), &at(5.01, 60.0)).is_some(),
            "seek forward"
        );
        assert!(
            jumped(&at(5.0, 50.0), &at(5.01, 40.0)).is_some(),
            "seek back"
        );
        assert!(
            jumped(&at(5.0, 50.0), &at(6.0, 51.0)).is_some(),
            "capped frame"
        );
        let another = PlaybackClock {
            play: 2,
            ..at(5.01, 50.01)
        };
        assert!(jumped(&at(5.0, 50.0), &another).is_some(), "another play");
        // Slow motion: the demo clock runs at its time scale.
        let slow = PlaybackClock {
            world: Some((50.0025, 0.25)),
            ..at(5.01, 0.0)
        };
        assert_eq!(jumped(&at(5.0, 50.0), &slow), None);
        // `playdemo`: no demo clock to compare.
        let no_clock = PlaybackClock {
            world: None,
            ..at(5.01, 0.0)
        };
        assert_eq!(jumped(&at(5.0, 50.0), &no_clock), None);
    }
}
