//! The problems the Problems tab lists: one line each with its time, the
//! newest first, and how many the player hasn't seen. No game here.

use std::collections::VecDeque;

use super::Said;

/// How many it keeps. Past that the oldest goes: the console has them all.
pub(crate) const KEPT_MAX: usize = 100;
/// What the tab says while it has none.
const NONE_YET: &str = "No problems.";

/// One problem.
#[derive(Debug)]
struct Problem {
    said: Said,
    /// The PC's clock when it was last said, as `20:41`.
    at: String,
    /// How many times it has been said.
    count: u32,
    /// Not on the tab yet while the player had it open.
    new: bool,
}

/// The problems since the game started, oldest first.
#[derive(Debug)]
pub(super) struct List {
    problems: VecDeque<Problem>,
    /// Goes up with every change to [`List::text`].
    version: u32,
}

impl List {
    pub(super) const fn new() -> Self {
        Self {
            problems: VecDeque::new(),
            version: 0,
        }
    }

    /// Adds `said`, at the time `at`. One already here is counted instead,
    /// and is the newest again.
    pub(super) fn add(&mut self, said: Said, at: String) {
        let same = self.problems.iter().position(|p| p.said == said);
        let count = same
            .and_then(|i| self.problems.remove(i))
            .map_or(1, |p| p.count.saturating_add(1));
        if self.problems.len() == KEPT_MAX {
            self.problems.pop_front();
        }
        self.problems.push_back(Problem {
            said,
            at,
            count,
            new: true,
        });
        self.version = self.version.wrapping_add(1);
    }

    pub(super) fn clear(&mut self) {
        self.problems.clear();
        self.version = self.version.wrapping_add(1);
    }

    /// The player has the tab open: none is new any more.
    pub(super) fn seen(&mut self) {
        for problem in &mut self.problems {
            problem.new = false;
        }
    }

    pub(super) fn new_count(&self) -> usize {
        self.problems.iter().filter(|p| p.new).count()
    }

    pub(super) fn version(&self) -> u32 {
        self.version
    }

    /// The tab's text: a line for each problem, the newest first.
    pub(super) fn text(&self) -> String {
        if self.problems.is_empty() {
            return NONE_YET.to_string();
        }
        let lines: Vec<String> = self
            .problems
            .iter()
            .rev()
            .map(|p| match p.count {
                1 => format!("{}  {}", p.at, p.said.text),
                times => format!("{}  (x{times}) {}", p.at, p.said.text),
            })
            .collect();
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(texts: &[&str]) -> List {
        let mut list = List::new();
        for (i, text) in texts.iter().enumerate() {
            list.add((*text).into(), format!("20:{i:02}"));
        }
        list
    }

    #[test]
    fn each_problem_is_a_line_with_its_time_and_the_newest_is_first() {
        assert_eq!(list(&[]).text(), NONE_YET);
        assert_eq!(list(&["a", "b"]).text(), "20:01  b\n20:00  a");
    }

    #[test]
    fn a_repeat_is_counted_on_its_one_line_with_its_last_time() {
        let list = list(&["a", "b", "a", "a"]);
        assert_eq!(list.text(), "20:03  (x3) a\n20:01  b");
        assert_eq!(list.new_count(), 2, "lines, not times");
    }

    #[test]
    fn the_same_problem_in_two_demos_is_two_lines() {
        let mut list = List::new();
        for (demo, at) in [("a", "20:00"), ("b", "20:01"), ("a", "20:02")] {
            list.add(Said::of_file(demo, demo, "It broke."), at.to_string());
        }
        assert_eq!(list.text(), "20:02  (x2) a: It broke.\n20:01  b: It broke.");
    }

    #[test]
    fn opening_the_tab_leaves_nothing_new_until_the_next() {
        let mut list = list(&["a", "b"]);
        assert_eq!(list.new_count(), 2);
        let before = list.version();
        list.seen();
        assert_eq!(list.new_count(), 0);
        assert_eq!(list.version(), before, "the text is as it was");
        // One seen before counts again when it comes back.
        list.add("a".into(), "21:00".to_string());
        assert_eq!(list.new_count(), 1);
        assert_ne!(list.version(), before);
    }

    #[test]
    fn clear_empties_it() {
        let mut list = list(&["a"]);
        let before = list.version();
        list.clear();
        assert_eq!((list.text().as_str(), list.new_count()), (NONE_YET, 0));
        assert_ne!(list.version(), before);
        list.add("a".into(), "20:09".to_string());
        assert_eq!(list.text(), "20:09  a", "counted afresh");
    }

    #[test]
    fn only_so_many_are_kept() {
        let texts: Vec<String> = (0..KEPT_MAX + 5).map(|i| i.to_string()).collect();
        let list = list(&texts.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(list.text().lines().count(), KEPT_MAX);
        assert!(list.text().ends_with("  5"), "the oldest go");
    }
}
