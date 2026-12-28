use super::*;
use crate::anim_fix::tests::lock_statics;

fn book(body_change: f64) {
    THROW_AFTER.store((body_change + WINDUP_SECONDS).to_bits(), Ordering::Relaxed);
}

/// The throw is booked for the server's wind-up after the body change --
/// the grenade is still in the hand until then -- and consumed exactly
/// once when its time comes, not on every frame afterwards.
#[test]
fn a_booked_throw_fires_at_the_windup_and_not_before() {
    let _statics = lock_statics();
    forget("a test starting");
    assert!(!take_due_throw(0.0), "nothing booked at the start");

    book(10.0);
    assert!(!take_due_throw(10.0), "not on the frame of the body change");
    assert!(!take_due_throw(10.25));
    assert!(!take_due_throw(10.0 + WINDUP_SECONDS - 0.001));
    assert!(time(&THROW_AFTER).is_some(), "still booked");

    assert!(take_due_throw(10.0 + WINDUP_SECONDS), "due now");
    assert!(time(&THROW_AFTER).is_none(), "consumed");
    assert!(!take_due_throw(10.51), "not twice");
    assert!(!take_due_throw(9999.0));

    // A frame that lands a little late still fires it -- a hitch can hand
    // the clock up to 1.0s in one step -- but one that lands long after
    // means the camera was elsewhere, and the throw is dropped, not
    // played on whatever grenade is in hand by then.
    book(20.0);
    assert!(take_due_throw(20.0 + WINDUP_SECONDS + STALE_THROW_SECONDS));
    book(30.0);
    assert!(!take_due_throw(
        30.0 + WINDUP_SECONDS + STALE_THROW_SECONDS + 0.001
    ));
    assert!(time(&THROW_AFTER).is_none(), "dropped, not kept");
}

/// A booked throw belongs to the grenade that was wound up. If the
/// viewmodel is a different weapon by the time it would fire -- a death,
/// a switch, or the camera moving to another player -- it must not play,
/// and nothing of the throw before it may linger either.
#[test]
fn forgetting_cancels_the_booked_throw_and_what_followed_the_last_one() {
    let _statics = lock_statics();
    forget("a test starting");

    book(10.0);
    THROWN_AT.store(9.0f64.to_bits(), Ordering::Relaxed);
    CAUGHT_AT.store(9.1f64.to_bits(), Ordering::Relaxed);
    WATCHED.store(77, Ordering::Relaxed);
    WOUND_UP.store(true, Ordering::Relaxed);
    forget("weapon changed");
    assert!(!take_due_throw(10.0 + WINDUP_SECONDS), "cancelled");
    assert!(time(&THROWN_AT).is_none() && time(&CAUGHT_AT).is_none());
    assert_eq!(WATCHED.load(Ordering::Relaxed), -1);
    assert!(!WOUND_UP.load(Ordering::Relaxed));

    // And a wind-up after it books a fresh throw of its own.
    book(30.0);
    assert!(!take_due_throw(30.1));
    assert!(take_due_throw(30.0 + WINDUP_SECONDS));
}

/// A throw `since_throw` seconds old, the grenade found and still out.
fn out(since_throw: f64) -> Throw {
    Throw {
        since_throw,
        found: true,
        present: true,
        pickup_after: None,
        could_have_shown: true,
        unseen: Unseen::PlainUnlessPickup,
        since_catch: None,
        since_primed_throw: None,
        new_grenade: false,
        drew_next: false,
        wound_up: false,
        wind_up_after: WIND_UP_AFTER_CATCH_STICK,
    }
}

#[test]
fn a_grenade_that_leaves_the_world_at_once_was_caught() {
    // The median catch: gone 0.13s after it appeared.
    assert_eq!(
        next_step(Throw {
            present: false,
            ..out(0.13)
        }),
        Step::Catch(Caught::LeftTheWorld)
    );
    // The slowest catch measured.
    assert_eq!(
        next_step(Throw {
            present: false,
            ..out(1.5)
        }),
        Step::Catch(Caught::LeftTheWorld)
    );
    // One that lasted to its fuse exploded; nobody caught it.
    assert_ne!(
        next_step(Throw {
            present: false,
            drew_next: true,
            ..out(3.1)
        }),
        Step::Catch(Caught::LeftTheWorld)
    );
}

/// A throw whose grenade is never seen, `since_throw` seconds old.
fn unseen(since_throw: f64) -> Throw {
    Throw {
        found: false,
        present: false,
        ..out(since_throw)
    }
}

#[test]
fn a_grenade_never_seen_with_the_throwers_pickup_sound_was_caught() {
    let heard = |since: f64, after: f64| Throw {
        pickup_after: Some(after),
        ..unseen(since)
    };
    assert_eq!(
        next_step(heard(0.25, 0.221)),
        Step::Catch(Caught::PickupSound { after: 0.221 })
    );
    // In the throw's own update, before the booked throw has played.
    assert_eq!(
        next_step(heard(0.0, -0.03)),
        Step::Catch(Caught::PickupSound { after: -0.03 })
    );
    // A slow catch after a stick's draw still counts.
    assert_eq!(
        next_step(Throw {
            drew_next: true,
            ..heard(1.3, 1.289)
        }),
        Step::Catch(Caught::PickupSound { after: 1.289 })
    );
}

/// A booked throw can play a few updates before the real one: a pickup
/// sound then waits until the grenade would have shown (#1817's review).
#[test]
fn a_pickup_sound_before_the_grenade_could_have_shown_waits() {
    let early = Throw {
        pickup_after: Some(0.0),
        could_have_shown: false,
        ..unseen(0.02)
    };
    assert_eq!(next_step(early), Step::Nothing);
    assert!(!could_have_shown(None, SETTLE_SECONDS - 0.01));
    assert!(could_have_shown(None, SETTLE_SECONDS));
    assert!(could_have_shown(Some(0.0), 0.0));
}

/// A spectator client's recording leaves out nearly every thrown grenade
/// (#1817): with no pickup sound either, the throw was a plain one, and a
/// stick still in hand is drawn as after any throw.
#[test]
fn a_grenade_never_seen_without_a_pickup_sound_is_a_plain_throw() {
    assert_eq!(next_step(unseen(0.1)), Step::Nothing);
    assert_eq!(next_step(unseen(0.2)), Step::Nothing);
    assert_eq!(next_step(unseen(0.5)), Step::DrawNext);
    assert_eq!(
        next_step(Throw {
            drew_next: true,
            ..unseen(1.4)
        }),
        Step::Nothing
    );
}

/// In a play that has shown thrown grenades beside their throwers, or
/// with no server sounds heard, a grenade never seen was caught before
/// the next update, as before #1817.
#[test]
fn where_unseen_means_caught_a_grenade_never_seen_was_caught_at_once() {
    let shown = |since: f64| Throw {
        unseen: Unseen::Caught,
        ..unseen(since)
    };
    assert_eq!(next_step(shown(0.1)), Step::Nothing);
    assert_eq!(next_step(shown(0.2)), Step::Catch(Caught::NeverSeen));
    // A pickup sound before then still dates the catch.
    assert_eq!(
        next_step(Throw {
            pickup_after: Some(0.05),
            ..shown(0.06)
        }),
        Step::Catch(Caught::PickupSound { after: 0.05 })
    );
    // A seen grenade still out is not caught.
    assert_eq!(
        next_step(Throw {
            unseen: Unseen::Caught,
            ..out(0.5)
        }),
        Step::DrawNext
    );
}

#[test]
fn unseen_means_caught_once_a_play_shows_thrown_grenades_or_no_sound_is_heard() {
    assert_eq!(unseen_means(true, false), Unseen::PlainUnlessPickup);
    assert_eq!(unseen_means(true, true), Unseen::Caught);
    assert_eq!(unseen_means(false, false), Unseen::Caught);
    assert_eq!(unseen_means(false, true), Unseen::Caught);
}

/// A frame of `apply()` at `client` seconds, the demo clock at `world`,
/// play `play`, sounds heard.
fn frame(client: f64, world: f64, play: u64) -> Playback {
    Playback {
        client,
        world: Some((world, 1.0)),
        play,
        sounds_heard: true,
    }
}

/// The flag that a play shows thrown grenades lasts that play only.
#[test]
fn a_play_that_showed_thrown_grenades_says_so_until_the_next_play() {
    let _statics = lock_statics();
    forget("a test starting");
    LAST_CLIENT.store(0, Ordering::Relaxed);
    follow_playback(frame(10.0, 100.0, 5));
    WORLD_GRENADES_PLAY.store(0, Ordering::Relaxed);
    assert_eq!(unseen_now(), Unseen::PlainUnlessPickup);
    WORLD_GRENADES_PLAY.store(5 + 1, Ordering::Relaxed);
    assert_eq!(unseen_now(), Unseen::Caught);
    follow_playback(frame(10.01, 0.0, 6));
    assert_eq!(unseen_now(), Unseen::PlainUnlessPickup);
    // No server sounds: caught, whatever the play shows.
    follow_playback(Playback {
        sounds_heard: false,
        ..frame(10.02, 0.01, 6)
    });
    assert_eq!(unseen_now(), Unseen::Caught);
    WORLD_GRENADES_PLAY.store(0, Ordering::Relaxed);
    LAST_CLIENT.store(0, Ordering::Relaxed);
}

#[test]
fn a_seek_another_play_or_a_capped_frame_is_a_jump() {
    let at = |client: f64, world: f64| frame(client, world, 1);
    assert_eq!(
        jumped(&frame(0.0, 0.0, 1), &at(5.0, 50.0)),
        None,
        "first frame"
    );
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
    assert!(
        jumped(&at(5.0, 50.0), &frame(5.01, 50.01, 2)).is_some(),
        "another play"
    );
    // Slow motion: the demo clock runs at its time scale.
    let slow = Playback {
        world: Some((50.0025, 0.25)),
        ..at(5.01, 0.0)
    };
    assert_eq!(jumped(&at(5.0, 50.0), &slow), None);
    // `playdemo`: no demo clock to compare.
    let no_clock = Playback {
        world: None,
        ..at(5.01, 0.0)
    };
    assert_eq!(jumped(&at(5.0, 50.0), &no_clock), None);
}

/// A seek in the middle of a throw's window forgets it: the frames after
/// it are another moment of the demo (#1817's review).
#[test]
fn a_seek_in_the_middle_of_a_throw_forgets_it() {
    let _statics = lock_statics();
    forget("a test starting");
    LAST_CLIENT.store(0, Ordering::Relaxed);
    follow_playback(frame(20.0, 300.0, 3));
    THROWN_AT.store(20.0f64.to_bits(), Ordering::Relaxed);
    follow_playback(frame(20.1, 300.1, 3));
    assert_eq!(time(&THROWN_AT), Some(20.0), "an ordinary frame keeps it");
    follow_playback(frame(20.11, 250.0, 3));
    assert!(time(&THROWN_AT).is_none());
    book(20.2);
    follow_playback(frame(20.12, 400.0, 3));
    assert!(!take_due_throw(20.2 + WINDUP_SECONDS), "the booked one too");
    LAST_CLIENT.store(0, Ordering::Relaxed);
}

/// A grenade still out is no catch, whatever the thrower picks up
/// meanwhile: a catch takes it out of the world in the same update.
#[test]
fn a_pickup_sound_while_the_grenade_is_still_out_is_not_a_catch() {
    let t = Throw {
        pickup_after: Some(0.3),
        ..out(0.3)
    };
    assert_eq!(next_step(t), Step::Nothing);
}

#[test]
fn only_a_pickup_sound_near_the_throw_is_its_catch() {
    assert_eq!(pickup_after_throw(None, None, 50.0), None);
    assert_eq!(pickup_after_throw(Some(50.25), None, 50.0), Some(0.25));
    assert_eq!(
        pickup_after_throw(Some(50.0 + CAUGHT_WITHIN_SECONDS), None, 50.0),
        Some(CAUGHT_WITHIN_SECONDS)
    );
    // Later than the slowest catch: something else was picked up.
    assert_eq!(pickup_after_throw(Some(51.6), None, 50.0), None);
    // In the throw's own update, heard before the booked throw played.
    let sound = Some(49.95);
    assert!(pickup_after_throw(Some(49.95), sound, 50.0).is_some());
    // Before the throw's sound, or before the booking with none heard.
    assert_eq!(pickup_after_throw(Some(49.9), sound, 50.0), None);
    assert_eq!(pickup_after_throw(Some(49.95), None, 50.0), None);
}

#[test]
fn only_a_throw_sound_near_the_booked_throw_is_its_own() {
    assert_eq!(throw_sound_of(Some(50.03), 50.0), Some(50.03));
    assert_eq!(throw_sound_of(Some(49.9), 50.0), Some(49.9));
    // The last throw's, a wind-up or more before.
    assert_eq!(throw_sound_of(Some(49.0), 50.0), None);
    assert_eq!(throw_sound_of(None, 50.0), None);
}

/// Two throws in a row (#1817's review): the first one's catch, and a
/// pickup during the second's wind-up, are not the second's catch.
#[test]
fn the_last_throws_catch_is_not_the_next_ones() {
    // First throw at 10.0, caught (pickup) at 10.3. The second's pin pull
    // at 10.6, its throw at 11.1 with its sound.
    let second = throw_sound_of(Some(11.1), 11.1);
    assert_eq!(pickup_after_throw(Some(10.3), second, 11.1), None);
    // A pickup 0.35-0.5 s after the second pin pull, during its wind-up.
    assert_eq!(pickup_after_throw(Some(10.95), second, 11.1), None);
    assert_eq!(pickup_after_throw(Some(11.09), second, 11.1), None);
    // Its own catch.
    assert!(pickup_after_throw(Some(11.3), second, 11.1).is_some_and(|d| (d - 0.2).abs() < 1e-9));
    // With the throw sound not heard, the booking is the earliest.
    assert_eq!(pickup_after_throw(Some(11.05), None, 11.1), None);
}

#[test]
fn the_pickup_and_throw_sounds_are_noted_for_the_player_they_came_from() {
    let _statics = lock_statics();
    on_server_sound(7, b"items/weaponpickup.wav", 12.5);
    assert_eq!(heard_at(&PICKUP_HEARD_AT, 7), Some(12.5));
    on_server_sound(7, b"weapons/grenthrow.wav", 13.0);
    assert_eq!(heard_at(&THROW_SOUND_AT, 7), Some(13.0));
    assert_eq!(heard_at(&PICKUP_HEARD_AT, 7), Some(12.5));
    // Another sound, or one from an entity that is not a player, is not.
    on_server_sound(7, b"weapons/garand_shoot.wav", 14.0);
    on_server_sound(0, b"items/weaponpickup.wav", 13.0);
    on_server_sound(-1, b"items/weaponpickup.wav", 13.0);
    on_server_sound(400, b"items/weaponpickup.wav", 13.0);
    assert_eq!(heard_at(&PICKUP_HEARD_AT, 7), Some(12.5));
    assert_eq!(heard_at(&PICKUP_HEARD_AT, 0), None);
    assert_eq!(heard_at(&PICKUP_HEARD_AT, 400), None);
    PICKUP_HEARD_AT[7].store(0, Ordering::Relaxed);
    THROW_SOUND_AT[7].store(0, Ordering::Relaxed);
}

/// What the frames after one throw decide, played at 100 fps: the time
/// of the catch, or `None` for a plain throw. `grenade` is when the
/// thrown grenade appeared beside the thrower and how long it stayed, as
/// a recording carries it; `throw_sound` when the throw's sound came,
/// `pickup` when the thrower's pickup sound came, all from the booked
/// throw; `unseen` what a grenade never seen means in this play.
fn catch_time(
    grenade: Option<(f64, f64)>,
    throw_sound: Option<f64>,
    pickup: Option<f64>,
    unseen: Unseen,
) -> Option<f64> {
    let mut drew_next = false;
    let mut found = false;
    for frame in 0..300 {
        let since_throw = f64::from(frame) / 100.0;
        let in_world =
            grenade.is_some_and(|(born, life)| since_throw >= born && since_throw < born + life);
        found |= in_world && since_throw <= FIND_WITHIN_SECONDS;
        let sound = throw_sound_of(throw_sound.filter(|at| *at <= since_throw), 0.0);
        let heard = pickup.filter(|at| *at <= since_throw);
        let step = next_step(Throw {
            since_throw,
            found,
            present: in_world,
            pickup_after: pickup_after_throw(heard, sound, 0.0),
            could_have_shown: could_have_shown(sound, since_throw),
            unseen,
            drew_next,
            ..out(0.0)
        });
        match step {
            Step::Catch(_) => return Some(since_throw),
            Step::DrawNext => drew_next = true,
            _ => {}
        }
    }
    None
}

/// Every throw in `rolyat5k.dem` (a spectator client's recording of a
/// KTP proxy, 17 `grenthrow.wav` throws, no thrown grenade in the world
/// beside any): the thrower's pickup sound after each, as
/// `grenade_prime_probe --list` reads it from the throw's sound. The old
/// rule read all 17 as caught at 0.2 s; every catch now lands when its
/// sound did. Entity 10's at 50.81 s has no pickup sound, so the sound
/// reads no catch: it was his last grenade, and [`weapon_changed`] catches
/// it on its own when it comes back into his hand 0.70 s later (seen in
/// the game).
#[test]
fn a_spectator_clients_recording_reads_catches_from_the_pickup_sound() {
    let pickups = [
        Some(0.221),
        Some(0.114),
        Some(0.221),
        Some(0.279),
        Some(0.557),
        Some(0.193),
        Some(0.168),
        Some(0.618),
        Some(0.336), // gskiLL, viewdemo bar 18:31:41, caught at 18:31:75
        None,        // entity 10 at 50.81 s, his last grenade
        Some(0.225),
        Some(0.221),
        Some(0.054),
        Some(1.289),
        Some(0.618),
        Some(0.111),
        Some(0.225),
    ];
    let read: Vec<Option<f64>> = pickups
        .iter()
        .map(|p| catch_time(None, Some(0.0), *p, Unseen::PlainUnlessPickup))
        .collect();
    assert_eq!(read.iter().filter(|c| c.is_some()).count(), 16);
    assert_eq!(read[9], None, "entity 10's throw has no pickup sound");
    for (pickup, caught) in pickups.iter().zip(&read) {
        if let (Some(pickup), Some(caught)) = (pickup, caught) {
            assert!(
                (caught - pickup).abs() <= 0.011,
                "caught at {caught}, the sound at {pickup}"
            );
        }
    }
}

/// The same rules on a proxy's own recording
/// (`wsod25_grp1_h1_hltv`), where the thrown grenade is in the world and
/// the play has shown it: a catch seen leaving at the pickup sound's
/// update, a grenade caught in the throw's own update (never seen, the
/// sound at once), one never seen and no sound (caught, as before #1817),
/// one left to its fuse with an unrelated pickup, and one with none.
#[test]
fn a_proxys_recording_reads_the_same_catches_as_before() {
    let shown = Unseen::Caught;
    // Caught after 0.130 s, pickup +0.130 s.
    assert!(catch_time(Some((0.0, 0.13)), Some(0.0), Some(0.13), shown).is_some_and(|t| t <= 0.14));
    // Caught after 0.784 s.
    assert!(
        catch_time(Some((0.0, 0.784)), Some(0.0), Some(0.784), shown).is_some_and(|t| t <= 0.8)
    );
    // Never in the world, pickup +0.000 s.
    assert_eq!(catch_time(None, Some(0.0), Some(0.0), shown), Some(0.0));
    // Never in the world, no pickup (6 of 8,413 throws).
    assert_eq!(catch_time(None, Some(0.0), None, shown), Some(0.2));
    // Left to its fuse; a pickup 1.789 s on is something else.
    assert_eq!(
        catch_time(Some((0.0, 2.5)), Some(0.0), Some(1.789), shown),
        None
    );
    // Left to its fuse; the thrower picked something up 0.553 s on.
    assert_eq!(
        catch_time(Some((0.0, 2.5)), Some(0.0), Some(0.553), shown),
        None
    );
    assert_eq!(catch_time(Some((0.0, 2.5)), Some(0.0), None, shown), None);
}

/// The booked throw ran ahead of the real one, whose grenade appears at
/// +0.05 s with its sound; a pickup heard at -0.1 s is not its catch
/// (#1817's review), whether or not the throw's sound is heard.
#[test]
fn a_pickup_before_the_real_throw_is_not_its_catch() {
    for unseen in [Unseen::PlainUnlessPickup, Unseen::Caught] {
        assert_eq!(
            catch_time(Some((0.05, 2.5)), Some(0.05), Some(-0.1), unseen),
            None
        );
        assert_eq!(
            catch_time(Some((0.05, 2.5)), None, Some(-0.1), unseen),
            None
        );
    }
}

#[test]
fn with_the_grenade_still_out_the_next_one_is_drawn_at_half_a_second() {
    assert_eq!(next_step(out(0.3)), Step::Nothing);
    assert_eq!(next_step(out(0.5)), Step::DrawNext);
    assert_eq!(
        next_step(Throw {
            drew_next: true,
            ..out(0.6)
        }),
        Step::Nothing
    );
    // A late catch still counts after the draw.
    assert_eq!(
        next_step(Throw {
            drew_next: true,
            present: false,
            ..out(0.9)
        }),
        Step::Catch(Caught::LeftTheWorld)
    );
}

#[test]
fn a_caught_grenade_is_wound_up_at_the_median_and_only_once() {
    let caught = |since: f64| Throw {
        present: false,
        since_catch: Some(since),
        ..out(0.13 + since)
    };
    assert_eq!(next_step(caught(0.3)), Step::Nothing);
    assert_eq!(next_step(caught(0.7)), Step::WindUp);
    assert_eq!(
        next_step(Throw {
            wound_up: true,
            ..caught(0.9)
        }),
        Step::Nothing
    );
    // A hand grenade waits longer.
    let hand = Throw {
        wind_up_after: WIND_UP_AFTER_CATCH_HAND,
        ..caught(0.7)
    };
    assert_eq!(next_step(hand), Step::Nothing);
    // No draw while a caught grenade is held.
    assert_ne!(next_step(caught(0.6)), Step::DrawNext);
}

#[test]
fn a_new_grenade_beside_a_player_holding_a_caught_one_is_the_primed_throw() {
    let t = Throw {
        present: false,
        since_catch: Some(2.4),
        new_grenade: true,
        wound_up: true,
        ..out(2.5)
    };
    assert_eq!(next_step(t), Step::PrimedThrow);
    // Before any catch, a second grenade nearby is somebody else's.
    assert_ne!(
        next_step(Throw {
            new_grenade: true,
            ..out(0.2)
        }),
        Step::PrimedThrow
    );
}

#[test]
fn after_the_primed_throw_a_grenade_left_in_hand_is_drawn() {
    let thrown = |since: f64, drew_next: bool| Throw {
        present: false,
        since_catch: Some(2.4 + since),
        since_primed_throw: Some(since),
        wound_up: true,
        drew_next,
        ..out(2.5 + since)
    };
    assert_eq!(next_step(thrown(0.2, false)), Step::Nothing);
    assert_eq!(next_step(thrown(0.5, false)), Step::DrawNext);
    assert_eq!(next_step(thrown(0.6, true)), Step::Nothing);
}

#[test]
fn a_throw_is_forgotten_in_the_end() {
    assert_eq!(
        next_step(Throw {
            drew_next: true,
            ..out(12.1)
        }),
        Step::Forget
    );
}

#[test]
fn only_world_grenade_models_count() {
    assert!(is_world_grenade("models/w_stick.mdl"));
    assert!(is_world_grenade("models/w_grenade.mdl"));
    assert!(is_world_grenade("models/w_mills.mdl"));
    assert!(is_world_grenade("models/w_mills2.mdl"));
    assert!(!is_world_grenade("models/p_stick.mdl"));
    assert!(!is_world_grenade("models/v_grenade.mdl"));
    assert!(!is_world_grenade("models/w_garand.mdl"));
    assert!(!is_world_grenade("models/player/us-inf/us-inf.mdl"));
}

/// The Allied case: the last hand grenade retires at the throw, the rifle
/// comes up, and the catch is the grenade coming back.
#[test]
fn a_grenade_back_in_hand_right_after_a_throw_is_a_catch() {
    assert!(back_in_hand_is_a_catch(0.65));
    assert!(back_in_hand_is_a_catch(0.0));
    assert!(back_in_hand_is_a_catch(CAUGHT_WITHIN_SECONDS));
    // Later than any catch: the player picked a grenade up, or drew a
    // second one.
    assert!(!back_in_hand_is_a_catch(3.0));
    assert!(!back_in_hand_is_a_catch(-0.1));
}

#[test]
fn a_throw_is_remembered_across_the_weapon_it_gave_way_to() {
    let _statics = lock_statics();
    forget("a test starting");
    let nothing = std::ptr::null_mut();

    // Thrown at 10.0, rifle up at 10.0: remembered.
    THROWN_AT.store(10.0f64.to_bits(), Ordering::Relaxed);
    assert!(!weapon_changed(10.0, None, nothing, false));
    assert_eq!(time(&THREW_THEN_SWITCHED_AT), Some(10.0));
    assert!(time(&THROWN_AT).is_none());

    // A booked throw the weapon change beat by a frame counts as thrown.
    forget("between cases");
    book(20.0);
    assert!(!weapon_changed(20.47, None, nothing, false));
    assert_eq!(time(&THREW_THEN_SWITCHED_AT), Some(20.5));

    // One still a long way off does not: the player changed their mind.
    forget("between cases");
    book(30.0);
    assert!(!weapon_changed(30.1, None, nothing, false));
    assert!(time(&THREW_THEN_SWITCHED_AT).is_none());

    // A grenade already caught is not remembered: the change away from
    // it is the primed throw.
    forget("between cases");
    THROWN_AT.store(50.0f64.to_bits(), Ordering::Relaxed);
    CAUGHT_AT.store(50.1f64.to_bits(), Ordering::Relaxed);
    assert!(!weapon_changed(50.6, None, nothing, false));
    assert!(time(&THREW_THEN_SWITCHED_AT).is_none());

    // And the camera moving to another player forgets it.
    THREW_THEN_SWITCHED_AT.store(40.0f64.to_bits(), Ordering::Relaxed);
    forget("spectated player changed");
    assert!(time(&THREW_THEN_SWITCHED_AT).is_none());
}

#[test]
fn the_hand_grenades_draw_at_once_and_the_stick_does_not() {
    assert!(draws_at_once("models/v_grenade.mdl"));
    assert!(draws_at_once("models/v_mills.mdl"));
    assert!(!draws_at_once("models/v_stick.mdl"));
}

#[test]
fn the_stick_winds_up_sooner_than_the_hand_grenades() {
    assert_eq!(
        wind_up_after_catch("models/v_stick.mdl"),
        WIND_UP_AFTER_CATCH_STICK
    );
    assert_eq!(
        wind_up_after_catch("models/v_grenade.mdl"),
        WIND_UP_AFTER_CATCH_HAND
    );
    assert_eq!(
        wind_up_after_catch("models/v_mills.mdl"),
        WIND_UP_AFTER_CATCH_HAND
    );
}
