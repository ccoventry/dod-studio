//! What happens to a report once the user presses Send (#2147): it goes in
//! the outbox, is posted, and leaves the outbox when it arrived, when the
//! relay refused it for good, or when it has waited too long. The posting
//! itself is passed in (`relay::send` in the app), so these rules are tested
//! without a network.

use super::envelope::ReportId;
use super::outbox::{Outbox, OutboxError, WaitingReport};
use super::outgoing::{OutgoingError, ReadyFolder};
use super::relay::SendOutcome;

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

/// Sends the ready report `id`. It is in the outbox before this waits for any
/// other sending, so closing Studio meanwhile doesn't lose it. The ready copy
/// is left to the caller to remove.
pub fn send_ready(
    ready: &ReadyFolder,
    outbox: &Outbox,
    id: &ReportId,
    post: &mut Post<'_>,
) -> Result<SendOutcome, DeliveryError> {
    outbox.keep(id, &ready.envelope(id)?)?;
    Ok(send_waiting(outbox, id, post)?)
}

/// Sends the waiting report `id`, after any other sending has ended. One that
/// left the outbox by then is [`SendOutcome::NoLongerWaiting`].
pub fn send_waiting(
    outbox: &Outbox,
    id: &ReportId,
    post: &mut Post<'_>,
) -> Result<SendOutcome, OutboxError> {
    let _turn = outbox.take_turn()?;
    let Some(envelope) = outbox.read(id)? else {
        return Ok(SendOutcome::NoLongerWaiting);
    };
    let outcome = post(id, &envelope);
    if matches!(outcome, SendOutcome::Sent | SendOutcome::Refused { .. }) {
        outbox.remove(id)?;
    }
    Ok(outcome)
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

/// Sends every waiting report, oldest first, as when Studio starts. Stops
/// posting at the first that doesn't arrive, since the next would go the same
/// way. Only then are the ones that have waited too long removed, so each has
/// had one more try.
pub fn send_all(outbox: &Outbox, now_unix_secs: i64, post: &mut Post<'_>) -> AllSent {
    let mut done = AllSent::default();
    for report in outbox.waiting() {
        match send_waiting(outbox, &report.id, post) {
            Ok(SendOutcome::Sent) => done.sent.push(report),
            Ok(SendOutcome::Refused { .. }) => done.refused.push(report),
            Ok(SendOutcome::NotYet { .. }) => break,
            Ok(SendOutcome::NoLongerWaiting) => {}
            Err(e) => done.problems.push(e),
        }
    }
    let (dropped, problems) = outbox.drop_old(now_unix_secs);
    done.dropped = dropped;
    done.problems.extend(problems);
    done
}

#[cfg(test)]
mod tests {
    use super::super::outbox::tests::{DAY, envelope, titles};
    use super::*;
    use crate::problem_report::relay::NotYet;
    use crate::test_support::Scratch;

    const NOW: i64 = 1_000 * DAY;

    fn not_yet() -> SendOutcome {
        SendOutcome::NotYet {
            reason: NotYet::NoConnection,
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
        assert_eq!(outcome.unwrap(), not_yet());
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
        assert_eq!(outcome.unwrap(), SendOutcome::NoLongerWaiting);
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
            assert_eq!(sending.join().unwrap().unwrap(), SendOutcome::Sent);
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
}
