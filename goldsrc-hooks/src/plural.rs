//! The hook's way of picking the singular or the plural word for a count in
//! its console and log lines (#2302): "1 decal", "2 decals", never
//! "decal(s)". The same rule as `native::utils::plural`, which the hook can't
//! use (it builds for i686 alone, without `native`); `studio/src/plural.js`
//! (added by #2322) is the frontend's. What decides is whether the count
//! prints as exactly `1`, so any integer, float or already-formatted count
//! works.

use std::fmt::Display;

/// The word for `count` of a thing: `plural(1, "decal", "decals")` is
/// `"decal"`, and any other count gets `many`.
pub(crate) fn plural<'a>(count: impl Display, one: &'a str, many: &'a str) -> &'a str {
    if count.to_string() == "1" { one } else { many }
}

/// The count and its word: `counted(3, "decal", "decals")` is `"3 decals"`.
pub(crate) fn counted(count: impl Display, one: &str, many: &str) -> String {
    let word = plural(&count, one, many);
    format!("{count} {word}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_gets_the_singular_word() {
        assert_eq!(plural(1u32, "decal", "decals"), "decal");
        assert_eq!(plural(1usize, "box", "boxes"), "box");
    }

    #[test]
    fn every_other_count_gets_the_plural_word() {
        assert_eq!(plural(0u32, "decal", "decals"), "decals");
        assert_eq!(plural(2i32, "decal", "decals"), "decals");
        assert_eq!(plural(1.5f32, "decal", "decals"), "decals");
    }

    #[test]
    fn counted_puts_the_count_before_its_word() {
        assert_eq!(counted(1u32, "line", "lines"), "1 line");
        assert_eq!(counted(4usize, "entry", "entries"), "4 entries");
    }
}
