// messages/analyzer.rs
// Activity-log lines of opening a demo in the Demo Analyzer
// (`analyzer_cmd.rs`) (#237).

use std::fmt::Display;
use std::path::Path;

pub fn demo_opened(demo: &Path, from_cache: bool) -> String {
    let how = if from_cache {
        "from the cache"
    } else {
        "parsed"
    };
    format!("[analyzer] opened {} ({how})", demo.display())
}

pub fn demo_unreadable(demo: &Path, err: impl Display) -> String {
    format!("[analyzer] could not read {}: {err}", demo.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzer_lines_keep_their_wording() {
        let demo = Path::new("a.dem");
        assert_eq!(
            demo_opened(demo, true),
            "[analyzer] opened a.dem (from the cache)"
        );
        assert_eq!(demo_opened(demo, false), "[analyzer] opened a.dem (parsed)");
        assert_eq!(
            demo_unreadable(demo, "cut off"),
            "[analyzer] could not read a.dem: cut off"
        );
    }
}
