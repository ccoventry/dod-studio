//! How much bigger a window is laid out than its layout file says, for text
//! that GameUI draws bigger on a taller screen. No game in it:
//! `hook/text_scale.rs` reads the numbers.

/// The screen height the layout files' sizes are drawn for, and the base a
/// GameUI that scales its font with the screen ships with: at and below it the
/// font is the size the layouts are made for. Its list rows are 22 px there, as
/// on the pre-Anniversary build, and 44 px at 1440 (#781). Its text box font is
/// taller than the pre-Anniversary one even there (24 px against 16 px,
/// measured for #1311), which `review_form::fit_boxes` makes room for.
const LAYOUT_SCREEN_TALL: i32 = 720;

/// How much bigger to make a window than its layout file says, as a fraction,
/// on a build whose font grows with the screen: by as much as the font, so the
/// text fits its boxes (the review form drew its text past them at 1440 lines),
/// and never smaller. The font grows by the screen's height over `base`, the
/// scheme's; `None`, or one no scheme would have, counts as the shipped one.
pub(crate) fn layout_scale(screen_tall: i32, base: Option<i32>) -> (i32, i32) {
    let base = base
        .filter(|base| (240..=20_000).contains(base))
        .unwrap_or(LAYOUT_SCREEN_TALL);
    if screen_tall > base {
        (screen_tall, base)
    } else {
        (1, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_grows_as_much_as_its_text() {
        assert_eq!(layout_scale(1440, Some(720)), (1440, 720));
        assert_eq!(layout_scale(1440, Some(1080)), (1440, 1080));
        // A base as tall as the screen or taller keeps the font at its size,
        // as Studio's setting for the menus' size does (#985).
        assert_eq!(layout_scale(1440, Some(4320)), (1, 1));
        // Not a base, or not known: the shipped one.
        assert_eq!(layout_scale(1440, Some(0)), (1440, 720));
        assert_eq!(layout_scale(1440, None), (1440, 720));
        // Never smaller than laid out.
        assert_eq!(layout_scale(600, Some(720)), (1, 1));
    }
}
