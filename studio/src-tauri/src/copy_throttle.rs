//! How often a job that copies or compares demos tells the page how far it is: the copies
//! of Google Drive demos (`local_copies_manager.rs`) and the backups
//! (`demo_backup_manager.rs`).

use std::time::{Duration, Instant};

/// The least time between two progress events (CLAUDE.md's ~33 ms).
const PROGRESS_EVERY: Duration = Duration::from_millis(33);

/// What one progress is about: the demo's number, what is done with it, and
/// whether the job has no more to do.
#[derive(Clone, Copy, Debug)]
pub struct Moment<S> {
    pub demo: usize,
    pub step: S,
    pub finished: bool,
}

/// Calls `send` with each progress, at most every [`PROGRESS_EVERY`] while it
/// is about one demo's one step, and at once when the demo or the step changes
/// or the job is finished. `moment` reads a progress.
pub fn throttled<P, S: PartialEq>(
    moment: impl Fn(&P) -> Moment<S>,
    mut send: impl FnMut(&P),
) -> impl FnMut(&P) {
    let mut last: Option<(Instant, Moment<S>)> = None;
    move |p: &P| {
        let now = moment(p);
        let same_step = last.as_ref().is_some_and(|(at, was)| {
            was.demo == now.demo && was.step == now.step && at.elapsed() < PROGRESS_EVERY
        });
        if same_step && !now.finished {
            return;
        }
        last = Some((Instant::now(), now));
        send(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_demo_a_new_step_and_the_end_are_sent_at_once() {
        let mut sent = Vec::new();
        let moment = |&(step, demo, done): &(&'static str, usize, u64)| Moment {
            demo,
            step,
            finished: done == 100,
        };
        let mut send = throttled(moment, |p| sent.push(*p));
        for p in [
            ("comparing", 1, 0),
            ("copying", 1, 0),
            ("copying", 1, 10),
            ("copying", 2, 50),
            ("copying", 2, 100),
        ] {
            send(&p);
        }
        drop(send);
        assert_eq!(
            sent,
            [
                ("comparing", 1, 0),
                ("copying", 1, 0),
                ("copying", 2, 50),
                ("copying", 2, 100),
            ]
        );
    }
}
