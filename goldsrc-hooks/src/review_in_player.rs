//! Which demo file the demo player holds when a review starts, and whether
//! it is the first highlight's: a review seeks in a demo the player has read
//! (#1400) and waits for one it is still loading (#1578) rather than loading
//! it again. `review` asks once, in `ds_demo_review start`.

/// The file in the demo player, by the player's own name for it, and whether
/// it has been read yet: one a review seeks in, or waits for, instead of
/// loading it again.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum InPlayer {
    /// Read to its end: the review seeks in it at once (#1400).
    Read(std::path::PathBuf),
    /// Still loading: the review waits for that load, then seeks (#1578).
    Loading(std::path::PathBuf),
}

impl InPlayer {
    fn file(&self) -> &std::path::Path {
        match self {
            InPlayer::Read(file) | InPlayer::Loading(file) => file,
        }
    }
}

/// The `viewdemo` file in the demo player, read or loading. `Err` says why
/// there is none. `LoadGame` writes the name once it has opened the file, in
/// the same call that starts the load, so a loading player already names
/// the file it is reading.
pub(crate) fn demo_in_player() -> Result<InPlayer, String> {
    let loading = match crate::demo_seek::clock() {
        Some(c) if c.loading => true,
        Some(c) if c.active => false,
        _ => return Err("no viewdemo demo is in the player".into()),
    };
    let name = crate::demo_player_file::name()?;
    let file = crate::demo_locate::locate(&name)
        .map(|p| crate::review_ask::demo_path(&p))
        .map_err(|_| format!("the player's {name} is in none of the game's folders"))?;
    Ok(if loading {
        InPlayer::Loading(file)
    } else {
        InPlayer::Read(file)
    })
}

/// What the player holds when it is the queued demo's file: the review then
/// counts that demo as loaded (or loading) and never sends its own
/// `viewdemo` for it. `Err` says why not.
pub(crate) fn reuse_demo(queued: &str, held: Result<InPlayer, String>) -> Result<InPlayer, String> {
    let held = held?;
    if same_file(std::path::Path::new(queued), held.file()) {
        Ok(held)
    } else {
        Err(format!(
            "the player holds another file, {}",
            held.file().display()
        ))
    }
}

/// Whether two full paths name the same demo file: Studio's path for a
/// queued highlight against `review_ask::demo_path`'s for the one the game
/// opened (#1400). Windows paths: either slash, any case, `..` worked out.
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    let key = |p: &std::path::Path| {
        crate::review_ask::demo_path(p)
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase()
    };
    key(a) == key(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_of_the_demo_in_the_player_seeks_instead_of_loading_it_again() {
        let file = std::path::PathBuf::from(r"C:\Steam\common\Half-Life\dod\match1.dem");
        let playing = || Ok(InPlayer::Read(file.clone()));
        // Studio's path for the queued demo, in its own spelling: the review keeps
        // it, so every later highlight of that demo matches it too.
        let queued = "c:/steam/common/half-life/dod/Match1.dem";
        assert_eq!(reuse_demo(queued, playing()), playing());
        // Another demo, or a trimmed copy of this one (#207), is loaded.
        let other = reuse_demo(r"C:\Steam\common\Half-Life\dod\match2.dem", playing());
        assert!(
            other
                .unwrap_err()
                .starts_with("the player holds another file")
        );
        assert!(reuse_demo(r"C:\dodstudio\review-copies\match1.dem", playing()).is_err());
        // No demo to reuse: the reason is what the log says.
        let why = "no viewdemo demo is in the player".to_string();
        assert_eq!(reuse_demo(queued, Err(why.clone())), Err(why));
    }
    #[test]
    fn a_review_of_the_demo_still_loading_waits_for_that_load() {
        let file = std::path::PathBuf::from(r"C:\Steam\common\Half-Life\dod\match1.dem");
        let loading = || Ok(InPlayer::Loading(file.clone()));
        assert_eq!(
            reuse_demo("c:/steam/common/half-life/dod/Match1.dem", loading()),
            loading()
        );
        // Another file loading is replaced by the review's own load, as before.
        assert!(
            reuse_demo(r"C:\Steam\common\Half-Life\dod\match2.dem", loading())
                .unwrap_err()
                .starts_with("the player holds another file")
        );
    }
    #[test]
    fn the_same_demo_matches_whatever_its_slashes_case_or_dots() {
        let game = std::path::Path::new(r"C:\Steam\common\Half-Life\dod\..\dod\Match1.dem");
        assert!(same_file(
            std::path::Path::new("c:/steam/common/half-life/dod/match1.dem"),
            game
        ));
        assert!(same_file(
            std::path::Path::new(r"C:\Steam\common\Half-Life\dod\match1.dem"),
            game
        ));
        // Another folder, or a trimmed or converted copy (#207, #1549), is
        // another file.
        assert!(!same_file(
            std::path::Path::new(r"C:\Steam\common\Half-Life\dod_addon\match1.dem"),
            game
        ));
        assert!(!same_file(
            std::path::Path::new(r"C:\Steam\common\Half-Life\dod\match1_trimmed.dem"),
            game
        ));
    }
}
