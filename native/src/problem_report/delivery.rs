//! What happens to a report once the user presses Send (#2147): it goes in
//! the outbox, is posted, and leaves the outbox when it arrived, when the
//! relay refused it for good, or when it has waited too long. The posting
//! itself is passed in (`relay::send` in the app), so these rules are tested
//! without a network.

use super::envelope::ReportId;
use super::outbox::{self, Outbox, OutboxError, WaitingReport};
use super::outgoing::{OutgoingError, ReadyFolder};
use super::relay::{NotYet, SendOutcome};

/// Posts one report's envelope and says what came of it.
pub type Post<'a> = dyn FnMut(&ReportId, &[u8]) -> SendOutcome + 'a;

/// Why a report was not even posted.
#[derive(Debug)]
pub enum DeliveryError {
    /// It is not the report the user looked at last.
    Ready(OutgoingError),
    /// It could not be kept, read or removed.
    Outbox(OutboxError),
}

impl std::fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(e) => e.fmt(f),
            Self::Outbox(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for DeliveryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Ready(e) => Some(e),
            Self::Outbox(e) => Some(e),
        }
    }
}

impl From<OutgoingError> for DeliveryError {
    fn from(e: OutgoingError) -> Self {
        Self::Ready(e)
    }
}

impl From<OutboxError> for DeliveryError {
    fn from(e: OutboxError) -> Self {
        Self::Outbox(e)
    }
}

/// What came of sending one report.
#[derive(Debug)]
pub struct Delivery {
    pub outcome: SendOutcome,
    /// Why the report is still in the outbox although it is done with. It
    /// goes again at the next start, under the same ID.
    pub not_removed: Option<OutboxError>,
}

/// Sends the ready report `id`. It is in the outbox before this waits for any
/// other sending, so closing Studio meanwhile doesn't lose it. The ready copy
/// is left to the caller to remove. On an error the report is not kept: the
/// ready copy is what the user still has, and not sending that must be enough.
pub fn send_ready(
    ready: &ReadyFolder,
    outbox: &Outbox,
    id: &ReportId,
    post: &mut Post<'_>,
) -> Result<Delivery, DeliveryError> {
    outbox.keep(id, &ready.envelope(id)?)?;
    send_waiting(outbox, id, post).map_err(|e| {
        // When this fails too, the page finds the report among the waiting.
        let _ = outbox.remove(id);
        e.into()
    })
}

/// Sends the waiting report `id`, after any other sending has ended. One that
/// left the outbox by then is [`SendOutcome::NoLongerWaiting`].
pub fn send_waiting(
    outbox: &Outbox,
    id: &ReportId,
    post: &mut Post<'_>,
) -> Result<Delivery, OutboxError> {
    let _turn = outbox.take_turn()?;
    let Some(envelope) = outbox.read(id)? else {
        return Ok(Delivery {
            outcome: SendOutcome::NoLongerWaiting,
            not_removed: None,
        });
    };
    let outcome = post(id, &envelope);
    let is_done = matches!(outcome, SendOutcome::Sent | SendOutcome::Refused { .. });
    // A file that stays doesn't change what the relay said.
    let not_removed = is_done.then(|| outbox.remove(id).err()).flatten();
    Ok(Delivery {
        outcome,
        not_removed,
    })
}

/// What [`send_all`] did.
#[derive(Debug, Default)]
pub struct AllSent {
    pub sent: Vec<WaitingReport>,
    /// The relay won't take them; removed.
    pub refused: Vec<WaitingReport>,
    /// They waited too long and still didn't arrive; removed.
    pub dropped: Vec<WaitingReport>,
    /// What went wrong with single reports. The others were still sent.
    pub problems: Vec<OutboxError>,
}

/// Sends every waiting report, oldest first, as when Studio starts, until
/// there is no connection or the relay has had enough. Then removes the ones
/// that have waited too long: of those tried, so each has had one more try,
/// and any that is too old for Sentry, which is not tried
/// ([`outbox::is_too_old_to_send`]).
pub fn send_all(outbox: &Outbox, now_unix_secs: i64, post: &mut Post<'_>) -> AllSent {
    let mut done = AllSent::default();
    let mut not_arrived = Vec::new();
    for report in outbox.waiting() {
        if outbox::is_too_old_to_send(&report, now_unix_secs) {
            continue;
        }
        let delivery = match send_waiting(outbox, &report.id, post) {
            Ok(delivery) => delivery,
            Err(e) => {
                done.problems.push(e);
                continue;
            }
        };
        done.problems.extend(delivery.not_removed);
        match delivery.outcome {
            SendOutcome::Sent => done.sent.push(report),
            SendOutcome::Refused { .. } => done.refused.push(report),
            SendOutcome::NoLongerWaiting => {}
            SendOutcome::NotYet { reason, .. } => {
                not_arrived.push(report.id);
                // Any other reason can be this one report's (a large one on
                // a slow connection).
                if matches!(reason, NotYet::NoConnection | NotYet::TooMany) {
                    break;
                }
            }
        }
    }
    let (dropped, problems) = outbox.drop_old(now_unix_secs, &not_arrived);
    done.dropped = dropped;
    done.problems.extend(problems);
    done
}

#[cfg(test)]
mod tests {
    use super::super::outbox::tests::{DAY, envelope, titles};
    use super::*;
    use crate::test_support::Scratch;

    const NOW: i64 = 1_000 * DAY;

    fn not_yet() -> SendOutcome {
        not_yet_because(NotYet::NoConnection)
    }

    fn not_yet_because(reason: NotYet) -> SendOutcome {
        SendOutcome::NotYet {
            reason,
            wait_secs: None,
            detail: "x".into(),
        }
    }

    fn refused() -> SendOutcome {
        SendOutcome::Refused { detail: "x".into() }
    }

    /// An outbox with one report per title, written `days` before [`NOW`].
    fn outbox(dir: &Scratch, reports: &[(&str, i64)]) -> (Outbox, Vec<ReportId>) {
        let outbox = Outbox::at(dir.path().join("outbox"));
        let ids = reports
            .iter()
            .map(|(title, days)| {
                let id = ReportId::random();
                outbox
                    .keep(&id, &envelope(title, NOW - days * DAY))
                    .unwrap();
                id
            })
            .collect();
        (outbox, ids)
    }

    #[test]
    fn a_report_leaves_the_outbox_when_it_arrived_or_was_refused_and_not_before() {
        let dir = Scratch::new("delivery_outcomes");
        let (outbox, ids) = outbox(&dir, &[("a", 1)]);
        let id = &ids[0];
        let outcome = send_waiting(&outbox, id, &mut |_, bytes| {
            assert_eq!(bytes, envelope("a", NOW - DAY));
            not_yet()
        });
        assert_eq!(outcome.unwrap().outcome, not_yet());
        assert_eq!(titles(&outbox.waiting()), ["a"]);
        send_waiting(&outbox, id, &mut |_, _| SendOutcome::Sent).unwrap();
        assert!(outbox.waiting().is_empty());

        outbox.keep(id, &envelope("a", NOW)).unwrap();
        send_waiting(&outbox, id, &mut |_, _| refused()).unwrap();
        assert!(outbox.waiting().is_empty());
    }

    #[test]
    fn a_report_that_is_gone_is_not_called_sent() {
        let dir = Scratch::new("delivery_gone");
        let (outbox, _) = outbox(&dir, &[("a", 1)]);
        let outcome = send_waiting(&outbox, &ReportId::random(), &mut |_, _| unreachable!());
        assert_eq!(outcome.unwrap().outcome, SendOutcome::NoLongerWaiting);
    }

    #[test]
    fn a_ready_report_is_in_the_outbox_before_it_waits_its_turn() {
        let dir = Scratch::new("delivery_turn");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let id = ready.with_envelope(&envelope("mine", NOW));
        let outbox = Outbox::at(dir.path().join("outbox"));
        let turn = outbox.take_turn().unwrap();
        std::thread::scope(|scope| {
            let sending =
                scope.spawn(|| send_ready(&ready, &outbox, &id, &mut |_, _| SendOutcome::Sent));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while outbox.waiting().is_empty() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(titles(&outbox.waiting()), ["mine"]);
            assert!(!sending.is_finished());
            drop(turn);
            let delivery = sending.join().unwrap().unwrap();
            assert_eq!(delivery.outcome, SendOutcome::Sent);
        });
        assert!(outbox.waiting().is_empty());
    }

    #[test]
    fn a_report_that_was_not_the_ready_one_is_not_kept() {
        let dir = Scratch::new("delivery_not_ready");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let outbox = Outbox::at(dir.path().join("outbox"));
        let outcome = send_ready(
            &ready,
            &outbox,
            &ReportId::random(),
            &mut |_, _| unreachable!(),
        );
        assert!(matches!(outcome, Err(DeliveryError::Ready(_))));
        assert!(outbox.waiting().is_empty());
    }

    #[test]
    fn the_start_sends_the_oldest_first_and_stops_when_one_does_not_arrive() {
        let dir = Scratch::new("delivery_all");
        let (outbox, _) = outbox(&dir, &[("new", 1), ("bad", 2), ("old", 3), ("newest", 0)]);
        let mut answers = [SendOutcome::Sent, refused(), not_yet()].into_iter();
        let done = send_all(&outbox, NOW, &mut |_, _| answers.next().unwrap());
        assert_eq!(titles(&done.sent), ["old"]);
        assert_eq!(titles(&done.refused), ["bad"]);
        assert!(done.dropped.is_empty() && done.problems.is_empty());
        assert_eq!(titles(&outbox.waiting()), ["new", "newest"]);
    }

    #[test]
    fn a_report_that_waited_too_long_gets_one_more_try_before_it_is_dropped() {
        let dir = Scratch::new("delivery_old");
        let (outbox, _) = outbox(&dir, &[("old", 15), ("new", 1)]);
        let done = send_all(&outbox, NOW, &mut |_, _| not_yet());
        assert_eq!(titles(&done.dropped), ["old"]);
        assert_eq!(titles(&outbox.waiting()), ["new"]);

        outbox
            .keep(&ReportId::random(), &envelope("old", NOW - 15 * DAY))
            .unwrap();
        let done = send_all(&outbox, NOW, &mut |_, _| SendOutcome::Sent);
        assert_eq!(titles(&done.sent), ["old", "new"]);
        assert!(done.dropped.is_empty());
    }

    #[test]
    fn one_report_the_relay_cannot_take_now_does_not_stop_the_others() {
        let dir = Scratch::new("delivery_one_bad");
        for reason in [NotYet::Unavailable, NotYet::BrokeOff] {
            let (outbox, ids) = outbox(&dir, &[("bad", 16), ("fine", 15)]);
            let done = send_all(&outbox, NOW, &mut |id, _| {
                if *id == ids[0] {
                    not_yet_because(reason)
                } else {
                    SendOutcome::Sent
                }
            });
            assert_eq!(titles(&done.sent), ["fine"]);
            assert_eq!(titles(&done.dropped), ["bad"]);
        }
    }

    #[test]
    fn an_error_before_sending_leaves_nothing_waiting() {
        let dir = Scratch::new("delivery_undone");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let id = ready.with_envelope(&envelope("mine", NOW));
        let outbox_dir = dir.path().join("outbox");
        // A folder where the lock file goes: no turn can be taken.
        std::fs::create_dir_all(outbox_dir.join("sending.lock")).unwrap();
        let outbox = Outbox::at(outbox_dir);
        let result = send_ready(&ready, &outbox, &id, &mut |_, _| unreachable!());
        assert!(matches!(result, Err(DeliveryError::Outbox(_))));
        assert!(outbox.waiting().is_empty());
        assert!(ready.envelope(&id).is_ok());
    }

    #[test]
    fn an_old_report_that_was_not_tried_stays() {
        for reason in [NotYet::NoConnection, NotYet::TooMany] {
            let dir = Scratch::new("delivery_untried");
            let (outbox, _) = outbox(&dir, &[("first", 16), ("second", 15)]);
            let mut posts = 0;
            let done = send_all(&outbox, NOW, &mut |_, _| {
                posts += 1;
                not_yet_because(reason)
            });
            assert_eq!(posts, 1);
            assert_eq!(titles(&done.dropped), ["first"]);
            assert_eq!(titles(&outbox.waiting()), ["second"]);
        }
    }

    #[test]
    fn a_report_too_old_for_sentry_is_dropped_and_never_called_sent() {
        let dir = Scratch::new("delivery_too_old");
        let (outbox, _) = outbox(&dir, &[("ancient", 31), ("old", 29)]);
        let done = send_all(&outbox, NOW, &mut |_, _| SendOutcome::Sent);
        assert_eq!(titles(&done.sent), ["old"]);
        assert_eq!(titles(&done.dropped), ["ancient"]);
    }

    #[test]
    fn a_report_that_arrived_is_sent_even_when_its_file_stays() {
        let dir = Scratch::new("delivery_not_removed");
        let (outbox, ids) = outbox(&dir, &[("a", 15)]);
        // A folder in the file's place, put there while it is sent, can't be
        // removed as a file.
        let path = outbox.path(&ids[0]);
        let mut block = |_: &ReportId, _: &[u8]| {
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
            SendOutcome::Sent
        };
        let done = send_all(&outbox, NOW, &mut block);
        assert_eq!(titles(&done.sent), ["a"]);
        assert_eq!(done.problems.len(), 1);
        assert!(done.dropped.is_empty());
    }
}
