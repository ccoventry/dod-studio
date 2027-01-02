use super::ride::*;

const STEP: f64 = 0.01;

/// A demo of one test: the clock, who is where and what is out.
struct Play {
    ride: Ride,
    time: f64,
    whose: Whose,
    people: Vec<Person>,
    sounds_heard: bool,
}

fn player(index: i32, origin: V) -> Person {
    Person {
        index,
        origin: Some(origin),
        looking: [0.0, 90.0],
        holds_grenade: true,
    }
}

fn grenade(index: i32, owner: i32, drawn: V) -> Grenade {
    Grenade {
        index,
        owner,
        drawn,
        newest: [drawn[0] + 30.0, drawn[1], drawn[2]],
    }
}

impl Play {
    fn of(whose: Whose) -> Self {
        Self {
            ride: Ride::new(),
            time: 100.0,
            whose,
            people: vec![player(3, [0.0; 3]), player(7, [1000.0, 0.0, 0.0])],
            sounds_heard: true,
        }
    }

    fn frame(&mut self, grenades: &[Grenade]) -> Option<View> {
        self.time += STEP;
        self.ride.step(&Frame {
            time: self.time,
            whose: self.whose,
            grenades,
            people: &self.people,
            recorder: Some(12),
            viewer: Some(14),
            sounds_heard: self.sounds_heard,
        })
    }

    /// `seconds` of the same frame; the last one's view.
    fn pass(&mut self, seconds: f64, grenades: &[Grenade]) -> Option<View> {
        let mut last = None;
        for _ in 0..(seconds / STEP).round() as i32 {
            last = self.frame(grenades);
        }
        last
    }

    fn picks_up(&mut self, who: i32) {
        self.ride.note_pickup(who);
    }

    fn blast(&mut self, at: V) {
        self.ride.note_blast(0, at);
    }
}

fn place(view: Option<View>) -> V {
    match view {
        Some(View::At(at, _)) => at,
        other => panic!("not at a place: {other:?}"),
    }
}

#[test]
fn nothing_changes_until_that_players_grenade_is_out() {
    let mut play = Play::of(Whose::Player(Some(3)));
    assert_eq!(play.frame(&[]), None);
    assert_eq!(play.frame(&[grenade(200, 7, [5.0; 3])]), None);
    assert_eq!(
        place(play.frame(&[grenade(200, 7, [5.0; 3]), grenade(210, 3, [1.0, 2.0, 3.0])])),
        [1.0, 2.0, 3.0]
    );
    assert_eq!(play.ride.rides(), Some(210));
}

#[test]
fn a_name_nobody_has_takes_no_grenade_and_anyone_takes_the_first() {
    let out = [grenade(200, 7, [5.0; 3])];
    assert_eq!(Play::of(Whose::Player(None)).frame(&out), None);
    assert!(Play::of(Whose::Anyone).frame(&out).is_some());
}

#[test]
fn it_looks_where_the_thrower_looks_then_where_the_grenade_flies() {
    let mut play = Play::of(Whose::Player(Some(3)));
    let still = Grenade {
        newest: [0.0; 3],
        ..grenade(210, 3, [0.0; 3])
    };
    let Some(View::At(_, [pitch, yaw])) = play.frame(&[still]) else {
        panic!("no view");
    };
    assert!(
        pitch.abs() < 0.1 && (yaw - 90.0).abs() < 0.1,
        "{pitch} {yaw}"
    );
    // Down and along +x from then on.
    let mut looking = [0.0; 2];
    for i in 1..40 {
        let along = i as f32 * 6.0;
        let g = Grenade {
            index: 210,
            owner: 3,
            drawn: [along, 0.0, -along],
            newest: [along + 30.0, 0.0, -along - 30.0],
        };
        let Some(View::At(_, now)) = play.frame(&[g]) else {
            panic!("no view");
        };
        looking = now;
    }
    assert!(
        (looking[0] - 45.0).abs() < 0.5 && looking[1].abs() < 0.5,
        "{looking:?}"
    );
}

#[test]
fn a_bounce_turns_the_view_without_a_jump() {
    let mut play = Play::of(Whose::Anyone);
    let fly = |x: f32, way: f32| Grenade {
        index: 210,
        owner: 3,
        drawn: [x, 0.0, 0.0],
        newest: [x + way * 20.0, way * 5.0, 0.0],
    };
    for i in 0..20 {
        play.frame(&[fly(i as f32 * 6.0, 1.0)]);
    }
    let mut before = play.ride.last().1[1];
    for i in 0..20 {
        play.frame(&[fly(120.0 - i as f32 * 6.0, -1.0)]);
        let now = play.ride.last().1[1];
        let turned = (now - before + 540.0).rem_euclid(360.0) - 180.0;
        assert!(turned.abs() < 120.0, "{before} to {now}");
        before = now;
    }
    assert!(before.abs() > 150.0, "{before}");
}

#[test]
fn a_grenade_that_lies_still_keeps_the_way_it_came() {
    let mut play = Play::of(Whose::Anyone);
    play.pass(0.2, &[grenade(210, 3, [0.0; 3])]);
    let came = play.ride.last().1;
    let rest = Grenade {
        newest: [0.0; 3],
        ..grenade(210, 3, [0.0; 3])
    };
    play.pass(1.0, &[rest]);
    assert_eq!(play.ride.last().1, came);
}

#[test]
fn it_stays_at_the_blast_and_takes_no_other_grenade() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(2.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.blast([530.0, 0.0, 10.0]);
    // On to where the newest update had it, from the older place it was drawn
    // at, and not in one frame.
    assert!(place(play.frame(&[]))[0] < 510.0);
    assert_eq!(place(play.pass(GAP_SECONDS, &[])), [530.0, 0.0, 0.0]);
    let news = play.ride.take_news();
    assert!(
        matches!(news[..], [News::Taken { .. }, News::WentOff { .. }]),
        "{news:?}"
    );
    assert_eq!(
        place(play.pass(3.0, &[grenade(211, 3, [0.0; 3])])),
        [530.0, 0.0, 0.0]
    );
    play.ride.restart();
    assert_eq!(play.frame(&[]), None);
}

#[test]
fn one_left_out_for_a_while_is_still_the_same() {
    let mut play = Play::of(Whose::Anyone);
    let out = [grenade(210, 3, [500.0, 0.0, 0.0])];
    for missing in [0.2, 0.8] {
        play.pass(0.5, &out);
        play.pass(missing, &[]);
        play.pass(0.5, &out);
        assert_eq!(play.ride.rides(), Some(210), "{missing}");
    }
    assert_eq!(play.ride.take_news().len(), 1, "only taken");
}

#[test]
fn a_demo_that_stops_showing_it_is_said_to_have_lost_it() {
    let mut play = Play::of(Whose::Anyone);
    play.pass(1.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.take_news_after_a_gap();
    // A blast far away, or a pickup far away, explains nothing.
    let mut play = Play::of(Whose::Anyone);
    play.pass(1.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.blast([900.0, 0.0, 0.0]);
    play.picks_up(3);
    play.take_news_after_a_gap();
}

impl Play {
    fn take_news_after_a_gap(&mut self) {
        let stays = place(self.pass(LONGEST_FUSE_SECONDS, &[]));
        assert_eq!(stays, [530.0, 0.0, 0.0]);
        let news = self.ride.take_news();
        assert!(matches!(news[..], [_, News::Lost { .. }]), "{news:?}");
    }
}

/// Rolled out, caught and thrown again under another number: one grenade.
#[test]
fn a_primed_grenade_is_followed_through_the_hand_to_the_blast() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(0.13, &[grenade(210, 3, [20.0, 0.0, 0.0])]);
    play.picks_up(3);
    assert_eq!(play.frame(&[]), Some(View::InHand(3)));
    play.ride.held_at([10.0, 0.0, 40.0], [5.0, 30.0]);
    assert_eq!(play.pass(2.0, &[]), Some(View::InHand(3)));
    assert_eq!(play.ride.rides(), None);
    assert!(play.frame(&[grenade(222, 3, [12.0, 0.0, 50.0])]).is_some());
    assert_eq!(play.ride.rides(), Some(222));
    play.pass(2.0, &[grenade(222, 3, [700.0, 0.0, 0.0])]);
    play.blast([730.0, 0.0, 0.0]);
    play.frame(&[]);
    let news = play.ride.take_news();
    assert!(
        matches!(
            news[..],
            [
                News::Taken { index: 210, .. },
                News::PickedUp { by: 3, .. },
                News::ThrownAgain { index: 222, by: 3, .. },
                News::WentOff { age, heard: true },
            ] if (age - 4.15).abs() < 0.1
        ),
        "{news:?}"
    );
}

#[test]
fn someone_else_who_picks_it_up_has_it_from_then_on() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(1.0, &[grenade(210, 3, [970.0, 0.0, 0.0])]);
    play.picks_up(7);
    assert_eq!(play.frame(&[]), Some(View::InHand(7)));
    // The first thrower's next grenade is another one.
    assert_eq!(
        play.pass(0.5, &[grenade(215, 3, [0.0; 3])]),
        Some(View::InHand(7))
    );
    play.frame(&[
        grenade(215, 3, [0.0; 3]),
        grenade(210, 7, [1000.0, 0.0, 0.0]),
    ]);
    assert_eq!(play.ride.rides(), Some(210));
}

/// They threw another one a moment before picking the live one up.
#[test]
fn a_grenade_the_holder_already_had_out_is_not_the_live_one() {
    let mut play = Play::of(Whose::Player(Some(3)));
    let earlier = grenade(230, 7, [1500.0, 0.0, 0.0]);
    play.pass(1.0, &[grenade(210, 3, [970.0, 0.0, 0.0]), earlier]);
    play.picks_up(7);
    assert_eq!(play.pass(0.5, &[earlier]), Some(View::InHand(7)));
    // It goes off far away, and its number comes back as the live one's.
    assert_eq!(play.pass(0.6, &[]), Some(View::InHand(7)));
    play.frame(&[grenade(230, 7, [1000.0, 0.0, 0.0])]);
    assert_eq!(play.ride.rides(), Some(230));
}

#[test]
fn it_can_go_off_in_the_hand() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(0.1, &[grenade(210, 3, [20.0, 0.0, 0.0])]);
    play.picks_up(3);
    play.frame(&[]);
    play.ride.held_at([10.0, 0.0, 40.0], [5.0, 30.0]);
    play.pass(4.0, &[]);
    play.blast([12.0, 0.0, 30.0]);
    assert_eq!(place(play.frame(&[])), [10.0, 0.0, 40.0]);
    assert!(matches!(
        play.ride.take_news()[..],
        [.., News::WentOff { .. }]
    ));
    // Not on to where it was caught.
    assert_eq!(place(play.pass(1.0, &[])), [10.0, 0.0, 40.0]);
}

/// A throw after the fuse has run out is another grenade.
#[test]
fn nothing_is_followed_past_the_longest_fuse() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(0.1, &[grenade(210, 3, [20.0, 0.0, 0.0])]);
    play.picks_up(3);
    play.pass(LONGEST_FUSE_SECONDS, &[]);
    play.frame(&[grenade(222, 3, [12.0, 0.0, 50.0])]);
    assert_eq!(play.ride.rides(), None);
    assert!(matches!(
        play.ride.take_news()[..],
        [.., News::EndedUnseen { .. }]
    ));
}

/// The nearer of two pickup sounds in the same update.
#[test]
fn the_pickup_is_the_nearest_players() {
    let mut play = Play::of(Whose::Anyone);
    play.people.push(player(9, [560.0, 0.0, 0.0]));
    play.people.push(player(8, [600.0, 0.0, 0.0]));
    play.pass(0.1, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.picks_up(8);
    play.picks_up(9);
    assert_eq!(play.frame(&[]), Some(View::InHand(9)));
}

/// A POV demo has no place for its recorder.
#[test]
fn a_pickup_by_the_recorder_of_a_pov_demo_counts() {
    let mut play = Play::of(Whose::Anyone);
    play.pass(0.1, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.picks_up(12);
    assert_eq!(play.frame(&[]), Some(View::InHand(12)));
    // Nor what they hold, so they have it until the fuse is out.
    assert_eq!(play.pass(4.0, &[]), Some(View::InHand(12)));
}

/// Nor for another player who has the viewer's slot.
#[test]
fn a_pickup_by_who_has_the_viewers_slot_counts_and_their_throw_is_followed() {
    let mut play = Play::of(Whose::Anyone);
    play.people.push(Person {
        origin: None,
        ..player(14, [0.0; 3])
    });
    play.pass(0.1, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.picks_up(14);
    assert_eq!(play.pass(1.0, &[]), Some(View::InHand(14)));
    play.frame(&[grenade(222, 14, [510.0, 0.0, 50.0])]);
    assert_eq!(play.ride.rides(), Some(222));
}

/// Another player the demo has no place for could be anywhere.
#[test]
fn a_pickup_by_an_unseen_player_who_is_not_the_recorder_is_not_this_grenades() {
    let mut play = Play::of(Whose::Anyone);
    play.pass(0.1, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.picks_up(13);
    play.take_news_after_a_gap();
}

#[test]
fn with_no_sounds_the_one_standing_there_with_a_grenade_has_it() {
    let mut play = Play::of(Whose::Anyone);
    play.sounds_heard = false;
    play.people.push(player(9, [560.0, 0.0, 0.0]));
    play.people.push(Person {
        holds_grenade: false,
        ..player(8, [535.0, 0.0, 0.0])
    });
    play.pass(0.1, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.pass(0.3, &[]);
    assert_eq!(play.ride.holder(), Some(9));
}

#[test]
fn a_paused_demo_keeps_the_view() {
    let mut play = Play::of(Whose::Anyone);
    let out = [grenade(210, 3, [500.0, 0.0, 0.0])];
    let before = play.pass(0.5, &out);
    for _ in 0..1000 {
        play.time -= STEP;
        assert_eq!(play.frame(&out), before);
    }
}

/// The demo's clock stands still, however long the pause.
#[test]
fn a_pause_in_the_hand_does_not_burn_the_fuse() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(0.1, &[grenade(210, 3, [20.0, 0.0, 0.0])]);
    play.picks_up(3);
    play.pass(1.0, &[]);
    for _ in 0..1000 {
        play.time -= STEP;
        assert_eq!(play.frame(&[]), Some(View::InHand(3)));
    }
}

/// Two lie together, one goes off and the other is picked up later.
#[test]
fn another_grenades_blast_before_a_pickup_is_not_this_ones() {
    for wait in [0.0, 1.5] {
        let mut play = Play::of(Whose::Player(Some(3)));
        let out = [grenade(210, 3, [20.0, 0.0, 0.0])];
        play.pass(0.5, &out);
        play.blast([60.0, 0.0, 0.0]);
        play.pass(wait, &out);
        play.picks_up(3);
        assert_eq!(play.pass(1.0, &[]), Some(View::InHand(3)), "{wait}");
    }
}

impl Play {
    fn held_by_player_3(holds_grenade: bool) -> Self {
        let mut play = Self::of(Whose::Player(Some(3)));
        play.pass(0.1, &[grenade(210, 3, [20.0, 0.0, 0.0])]);
        play.picks_up(3);
        play.pass(1.0, &[]);
        play.people[0].holds_grenade = holds_grenade;
        play
    }
}

/// They threw it where the demo doesn't show it, and got another out.
#[test]
fn a_grenade_in_a_hand_that_was_long_empty_is_another_one() {
    let mut play = Play::held_by_player_3(false);
    assert_eq!(play.pass(2.0, &[]), Some(View::InHand(3)));
    play.people[0].holds_grenade = true;
    place(play.frame(&[]));
    assert!(matches!(
        play.ride.take_news()[..],
        [.., News::EndedUnseen { .. }]
    ));
}

/// The throw can take a while to come into the demo.
#[test]
fn a_throw_seen_late_is_still_this_grenades() {
    let mut play = Play::held_by_player_3(false);
    play.pass(1.8, &[]);
    play.frame(&[grenade(222, 3, [12.0, 0.0, 50.0])]);
    assert_eq!(play.ride.rides(), Some(222));
}

/// An HLTV demo drops many blasts, the one in a hand too.
#[test]
fn one_that_goes_as_its_fuse_runs_out_went_off() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(5.15, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.pass(0.3, &[]);
    assert!(matches!(
        play.ride.take_news()[..],
        [_, News::WentOff { heard: false, .. }]
    ));
    let mut play = Play::held_by_player_3(true);
    play.pass(4.05, &[]);
    play.people[0].holds_grenade = false;
    play.pass(0.3, &[]);
    assert!(matches!(
        play.ride.take_news()[..],
        [.., News::WentOff { heard: false, .. }]
    ));
}

/// Most of a POV demo's grenades are left out just before they go off.
#[test]
fn a_blast_after_the_demo_lost_it_is_its_blast() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(4.5, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.pass(0.5, &[]);
    // It rolled on meanwhile, but the blast has its number.
    play.ride.note_blast(210, [700.0, 0.0, 0.0]);
    assert_eq!(place(play.frame(&[])), [530.0, 0.0, 0.0]);
    assert!(matches!(
        play.ride.take_news()[..],
        [_, News::WentOff { heard: true, .. }]
    ));
}

/// Long after it was lost, with its number on someone else's.
#[test]
fn a_blast_under_its_number_far_away_is_another_grenades() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(1.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.pass(1.0, &[]);
    play.pass(1.0, &[grenade(210, 7, [510.0, 0.0, 0.0])]);
    play.ride.note_blast(210, [520.0, 300.0, 0.0]);
    play.frame(&[]);
    assert_eq!(play.ride.take_news().len(), 1, "only taken");
}

/// The dead grenade's number, given to the same player's next one.
#[test]
fn a_new_throw_under_the_same_number_is_not_the_old_grenade() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(1.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.pass(1.0, &[]);
    let view = play.pass(0.5, &[grenade(210, 3, [20.0, 0.0, 0.0])]);
    assert_eq!(place(view), [530.0, 0.0, 0.0]);
}

/// They threw a new one while the live one went unseen.
#[test]
fn a_throw_with_the_throw_sound_is_another_grenade() {
    let mut play = Play::held_by_player_3(true);
    play.ride.note_throw(3);
    let new = [grenade(222, 3, [12.0, 0.0, 50.0])];
    assert_eq!(play.pass(1.0, &new), Some(View::InHand(3)));
    // Someone else's throw says nothing.
    let mut play = Play::held_by_player_3(true);
    play.ride.note_throw(7);
    play.frame(&new);
    assert_eq!(play.ride.rides(), Some(222));
}

#[test]
fn the_blast_of_another_grenade_beside_it_is_not_its_own() {
    let mut play = Play::of(Whose::Player(Some(3)));
    let other = grenade(215, 7, [510.0, 0.0, 0.0]);
    play.pass(1.0, &[grenade(210, 3, [500.0, 0.0, 0.0]), other]);
    play.ride.note_blast(215, other.newest);
    play.pass(0.5, &[]);
    assert_eq!(play.ride.rides(), Some(210), "still waited for");
}

/// Theirs from before is left out for a moment, and is not the next throw.
#[test]
fn an_earlier_grenade_of_the_holders_that_comes_back_is_not_the_live_one() {
    let mut play = Play::of(Whose::Player(Some(3)));
    let earlier = grenade(230, 7, [1500.0, 0.0, 0.0]);
    play.pass(1.0, &[grenade(210, 3, [970.0, 0.0, 0.0]), earlier]);
    play.picks_up(7);
    play.pass(0.5, &[earlier]);
    play.pass(0.3, &[]);
    assert_eq!(play.pass(0.5, &[earlier]), Some(View::InHand(7)));
}

/// The throw can come an update after the hand is seen empty.
#[test]
fn a_hand_just_emptied_waits_for_the_throw() {
    let mut play = Play::held_by_player_3(false);
    play.pass(0.1, &[]);
    play.frame(&[grenade(222, 3, [12.0, 0.0, 50.0])]);
    assert_eq!(play.ride.rides(), Some(222));
    let mut play = Play::held_by_player_3(false);
    play.pass(0.3, &[]);
    play.people[0].holds_grenade = true;
    assert_eq!(play.pass(1.0, &[]), Some(View::InHand(3)), "seen again");
}

/// They died with it and turn up at their spawn, with another one in hand.
#[test]
fn a_holder_who_left_the_frame_is_not_followed_to_their_spawn() {
    let mut play = Play::held_by_player_3(false);
    play.pass(0.3, &[]);
    let gone = play.people.remove(0);
    play.pass(1.7, &[]);
    play.people.push(Person {
        origin: Some([5000.0, 0.0, 0.0]),
        holds_grenade: true,
        ..gone
    });
    place(play.pass(0.3, &[]));
}

/// Guns make the same sound, and one lies where the grenade goes off.
#[test]
fn a_gun_picked_up_beside_the_blast_is_not_a_pickup_of_the_grenade() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.people.push(Person {
        holds_grenade: false,
        ..player(8, [600.0, 0.0, 0.0])
    });
    play.pass(2.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.blast([530.0, 0.0, 0.0]);
    play.picks_up(8);
    play.frame(&[]);
    play.frame(&[]);
    let news = play.ride.take_news();
    assert!(matches!(news[..], [_, News::WentOff { .. }]), "{news:?}");
}

/// A POV demo has no place for its recorder, but says where they look and
/// what they hold.
fn recorder(holds_grenade: bool) -> Person {
    Person {
        index: 12,
        origin: None,
        looking: [0.0, 90.0],
        holds_grenade,
    }
}

#[test]
fn the_recorders_throw_starts_the_way_they_look() {
    let mut play = Play::of(Whose::Player(Some(12)));
    play.people.push(recorder(false));
    let still = Grenade {
        newest: [0.0; 3],
        ..grenade(210, 12, [0.0; 3])
    };
    let Some(View::At(_, [_, yaw])) = play.frame(&[still]) else {
        panic!("no view");
    };
    assert!((yaw - 90.0).abs() < 0.1, "{yaw}");
}

#[test]
fn a_gun_the_recorder_picks_up_is_not_the_grenade() {
    for (holds_grenade, in_the_hand) in [(false, false), (true, true)] {
        let mut play = Play::of(Whose::Player(Some(3)));
        play.people.push(recorder(holds_grenade));
        play.pass(2.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
        play.blast([530.0, 0.0, 0.0]);
        play.picks_up(12);
        play.frame(&[]);
        assert_eq!(play.ride.holder().is_some(), in_the_hand);
    }
    // Nor when the demo doesn't have them at all.
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(2.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.blast([530.0, 0.0, 0.0]);
    play.picks_up(12);
    play.frame(&[]);
    assert_eq!(play.ride.holder(), None);
}

/// Turned on, or a seek landed, with it in the air.
#[test]
fn a_grenade_already_out_is_taken() {
    let mut play = Play::of(Whose::Player(Some(3)));
    let halfway = grenade(210, 3, [400.0, 0.0, 200.0]);
    assert_eq!(place(play.frame(&[halfway])), halfway.drawn);
}

/// Drawn 0.1 s behind the newest update, as the game draws it.
fn flying(x: f32) -> Grenade {
    Grenade {
        newest: [x + 80.0, 0.0, 0.0],
        ..grenade(210, 3, [x, 0.0, 0.0])
    }
}

/// The view's way along x, a frame at a time.
fn steps(play: &mut Play, frames: &[Option<Grenade>]) -> Vec<f32> {
    let mut before = play.ride.last().0[0];
    frames
        .iter()
        .map(|g| {
            let now = place(play.frame(g.as_slice()))[0];
            let step = now - before;
            before = now;
            step
        })
        .collect()
}

#[test]
fn a_frame_without_it_in_flight_is_no_leap() {
    let mut play = Play::of(Whose::Player(Some(3)));
    let mut frames: Vec<Option<Grenade>> = (0..40).map(|i| Some(flying(i as f32 * 8.0))).collect();
    play.frame(&[flying(-8.0)]);
    // One frame, then three in a row.
    for gone in [10, 20, 21, 22] {
        frames[gone] = None;
    }
    for step in steps(&mut play, &frames) {
        assert!((step - 8.0).abs() < 0.1, "{step}");
    }
}

#[test]
fn left_out_for_longer_it_flies_to_the_newest_place_and_waits() {
    let mut play = Play::of(Whose::Player(Some(3)));
    for i in 0..10 {
        play.frame(&[flying(i as f32 * 8.0)]);
    }
    for step in steps(&mut play, &[None; 20]) {
        assert!((-0.1..8.1).contains(&step), "{step}");
    }
    assert_eq!(play.ride.last().0, [152.0, 0.0, 0.0]);
    // One seen once only has no speed yet.
    let mut play = Play::of(Whose::Player(Some(3)));
    play.frame(&[flying(0.0)]);
    play.pass(GAP_SECONDS + STEP, &[]);
    assert_eq!(play.ride.last().0, [80.0, 0.0, 0.0]);
}

/// The demo leaves it out as someone beside it picks a gun up.
#[test]
fn a_gun_picked_up_beside_a_gap_does_not_take_the_view_off_it() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.people.push(player(8, [560.0, 0.0, 0.0]));
    play.pass(1.0, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
    play.picks_up(8);
    assert_eq!(play.pass(0.03, &[]), Some(View::InHand(8)));
    play.pass(1.0, &[grenade(210, 3, [600.0, 0.0, 0.0])]);
    assert_eq!(play.ride.rides(), Some(210));
    play.ride.note_blast(210, [630.0, 0.0, 0.0]);
    play.frame(&[]);
    let news = play.ride.take_news();
    assert!(
        matches!(
            news[..],
            [
                _,
                News::PickedUp { by: 8, .. },
                News::NotPickedUp { .. },
                News::WentOff { heard: true, .. }
            ]
        ),
        "{news:?}"
    );
}

/// Picked up by someone else, and its number soon on the thrower's next one.
#[test]
fn its_number_on_the_throwers_next_grenade_does_not_end_the_hold() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.pass(1.0, &[grenade(210, 3, [970.0, 0.0, 0.0])]);
    play.picks_up(7);
    play.pass(0.5, &[]);
    let next = [grenade(210, 3, [0.0; 3])];
    assert_eq!(play.pass(0.5, &next), Some(View::InHand(7)));
}

/// A fuse is 5.08 to 5.20 s, so the wait for its blast can outlast the
/// longest one: it still went off.
#[test]
fn however_late_in_its_fuse_it_goes_it_went_off() {
    for gone in [4.95, 5.08, 5.14, 5.17, 5.2, 5.3] {
        let mut play = Play::of(Whose::Player(Some(3)));
        play.pass(gone, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
        play.pass(0.5, &[]);
        let news = play.ride.take_news();
        assert!(
            matches!(news[..], [_, News::WentOff { heard: false, .. }]),
            "{gone}: {news:?}"
        );
        // In a hand, which is then empty. Taken at 0.1 s, held for 1 s.
        let mut play = Play::held_by_player_3(true);
        play.pass(gone - 1.1, &[]);
        play.people[0].holds_grenade = false;
        play.pass(0.5, &[]);
        let news = play.ride.take_news();
        assert!(
            matches!(news[..], [.., News::WentOff { heard: false, .. }]),
            "{gone}, in the hand: {news:?}"
        );
    }
}

/// Out for 0.13 s, as in `dodstudio_benchmark_anzio`, and no further ahead
/// than the view can make good.
#[test]
fn back_from_a_short_gap_the_view_catches_up_without_a_leap() {
    let mut play = Play::of(Whose::Player(Some(3)));
    let mut frames: Vec<Option<Grenade>> = (0..60).map(|i| Some(flying(i as f32 * 8.0))).collect();
    play.frame(&[flying(-8.0)]);
    frames[20..33].fill(None);
    for step in steps(&mut play, &frames) {
        assert!((-0.1..20.0).contains(&step), "{step}");
    }
    assert_eq!(play.ride.last().0, [59.0 * 8.0, 0.0, 0.0], "on it again");
}

/// What it did meanwhile is not known, so nothing is made up.
#[test]
fn back_from_a_long_gap_or_from_far_off_the_view_goes_there_at_once() {
    for (gone, at) in [(0.13, 700.0), (0.4, 120.0)] {
        let mut play = Play::of(Whose::Player(Some(3)));
        play.pass(0.5, &[flying(0.0)]);
        play.pass(gone, &[]);
        assert_eq!(place(play.frame(&[flying(at)])), [at, 0.0, 0.0], "{gone}");
    }
}

#[test]
fn a_grenade_caught_before_it_was_shown_is_followed_from_the_hand() {
    for whose in [Whose::Anyone, Whose::Player(Some(3))] {
        let mut play = Play::of(whose);
        play.ride.note_throw(3);
        assert_eq!(play.pass(0.1, &[]), None);
        // The server can say it more than once.
        play.picks_up(3);
        play.picks_up(3);
        assert_eq!(play.frame(&[]), Some(View::InHand(3)));
        assert!(play.ride.only_seen_in_hand());
        play.pass(3.0, &[]);
        play.frame(&[grenade(222, 3, [12.0, 0.0, 50.0])]);
        assert_eq!(play.ride.rides(), Some(222));
        assert!(!play.ride.only_seen_in_hand());
        play.pass(1.95, &[grenade(222, 3, [700.0, 0.0, 0.0])]);
        play.pass(0.4, &[]);
        let news = play.ride.take_news();
        assert!(
            matches!(
                news[..],
                [
                    News::TakenInHand { by: 3 },
                    News::ThrownAgain { by: 3, .. },
                    News::WentOff { heard: false, age },
                ] if age > 5.1
            ),
            "{news:?}"
        );
    }
}

/// Everything short of a throw and a catch by the same player asked for.
#[test]
fn a_throw_alone_or_a_gun_picked_up_later_is_no_catch() {
    let never = |sounds: &dyn Fn(&mut Play)| {
        let mut play = Play::of(Whose::Player(Some(3)));
        sounds(&mut play);
        assert_eq!(play.pass(0.5, &[]), None);
    };
    never(&|play| play.ride.note_throw(3));
    never(&|play| play.picks_up(3));
    never(&|play| {
        play.ride.note_throw(3);
        play.picks_up(7);
    });
    never(&|play| {
        play.ride.note_throw(7);
        play.picks_up(7);
    });
    never(&|play| {
        play.ride.note_throw(3);
        play.pass(0.3, &[]);
        play.picks_up(3);
    });
    never(&|play| {
        play.people[0].holds_grenade = false;
        play.ride.note_throw(3);
        play.picks_up(3);
    });
}

/// The grenade shows after all: what they picked up was a gun.
#[test]
fn a_grenade_that_shows_late_is_followed_through_the_air() {
    let mut play = Play::of(Whose::Player(Some(3)));
    play.ride.note_throw(3);
    play.picks_up(3);
    assert_eq!(play.frame(&[]), Some(View::InHand(3)));
    play.frame(&[grenade(210, 3, [20.0, 0.0, 0.0])]);
    assert_eq!(play.ride.rides(), Some(210));
}

/// The client gives no number, so a place a little way off has to do once its
/// time is up.
#[test]
fn a_blast_with_no_number_counts_further_off_only_when_it_is_due() {
    let heard = |out: f64| {
        let mut play = Play::of(Whose::Player(Some(3)));
        play.pass(out, &[grenade(210, 3, [500.0, 0.0, 0.0])]);
        play.pass(0.3, &[]);
        play.blast([700.0, 0.0, 0.0]);
        play.frame(&[]);
        matches!(
            play.ride.take_news()[..],
            [_, News::WentOff { heard: true, .. }]
        )
    };
    assert!(heard(4.8));
    assert!(!heard(3.0), "another one's");
}
