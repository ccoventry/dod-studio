//! The one way `native` and Studio's backend pick the singular or the plural
//! word for a count (#2302): text says "1 take" and "2 takes", never
//! "take(s)". The frontend's twin is `studio/src/plural.js` (added by #2322);
//! both forms are passed in, so an irregular word ("copy", "copies") needs
//! nothing more.
//! `source-checks/tests/plural_brackets_rs.rs` keeps "(s)" out of the text.
//!
//! The count is anything the message prints (`impl Display`), so a message
//! whose count arrives as `impl Display` needs no change of type: what decides
//! is whether it prints as exactly `1`, as the reader sees it.

use std::fmt::Display;

/// The word for `count` of a thing: `plural(1, "take", "takes")` is `"take"`,
/// and any other count (0, 2, 1.5, a formatted "1,204") gets `many`.
pub fn plural<'a>(count: impl Display, one: &'a str, many: &'a str) -> &'a str {
    if count.to_string() == "1" { one } else { many }
}

/// The count and its word: `counted(3, "take", "takes")` is `"3 takes"`,
/// `counted(1, "take", "takes")` is `"1 take"`.
pub fn counted(count: impl Display, one: &str, many: &str) -> String {
    let word = plural(&count, one, many);
    format!("{count} {word}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_gets_the_singular_word() {
        assert_eq!(plural(1u32, "take", "takes"), "take");
        assert_eq!(plural(1usize, "copy", "copies"), "copy");
        assert_eq!(plural(1.0f64, "second", "seconds"), "second");
        assert_eq!(plural("1", "demo", "demos"), "demo");
    }

    #[test]
    fn every_other_count_gets_the_plural_word() {
        assert_eq!(plural(0u64, "take", "takes"), "takes");
        assert_eq!(plural(2i32, "take", "takes"), "takes");
        assert_eq!(plural(-1i64, "take", "takes"), "takes");
        assert_eq!(plural(1.5f64, "take", "takes"), "takes");
        assert_eq!(plural("1,204", "take", "takes"), "takes");
    }

    #[test]
    fn counted_puts_the_count_before_its_word() {
        assert_eq!(counted(1u32, "take", "takes"), "1 take");
        assert_eq!(counted(0usize, "take", "takes"), "0 takes");
        assert_eq!(counted(3u8, "entry", "entries"), "3 entries");
    }
}
