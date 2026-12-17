//! What the hook DLL says the kill feed's layout shows (#1339), read off the
//! events pipe: when `ds_hud_deathmsg layout even` can't draw, the game's own
//! layout shows, and every clip the batch records has it.
//!
//! The hook sends `[dod-studio] KILLFEED_LAYOUT`, then tab-separated: the
//! state (`default`, `even`, `waiting`), for `even` and `waiting` the
//! `atlas=` the hook draws or tried (#2086: overrides, the style's own or
//! the shared one) and `passed=` when that load passed an atlas over (no HD
//! frames this session), and for `waiting` `reason=`, `style=` and `why=` fields (`goldsrc-hooks`' `deathmsg/layout_report.rs`
//! documents them). It sends one per change, and again at each batch's
//! start. Unknown fields are skipped, so either side can add one; a hook DLL
//! from before #1339 never sends the line.

use crate::messages::killfeed_layout as msg;

/// What the line's label starts with.
const LABEL: &str = "KILLFEED_LAYOUT";

/// The layout the hook says shows.
#[derive(Debug, PartialEq)]
pub(super) enum KillfeedLayout {
    /// `layout default`: the game's own, as asked.
    Default,
    /// `layout even`, drawing from `atlas` (empty from a hook before #2086);
    /// `passed` names an atlas the hook passed over for having no HD frames
    /// this session (empty: none), so the clips have another kill feed than
    /// a build just made.
    Even { atlas: String, passed: String },
    /// `layout even` asked for, the game's own showing.
    Waiting {
        reason: String,
        style: String,
        why: String,
        atlas: String,
    },
}

/// The `key=value` fields after the state, unknown keys skipped.
fn field<'a>(fields: &[&'a str], key: &str) -> &'a str {
    fields
        .iter()
        .filter_map(|f| f.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map_or("", |(_, v)| v.trim())
}

/// The report in `label` (the text after the tag), if it is one.
pub(super) fn parse(label: &str) -> Option<KillfeedLayout> {
    let mut fields = label.split('\t');
    if fields.next()?.trim() != LABEL {
        return None;
    }
    let state = fields.next()?.trim();
    let fields: Vec<&str> = fields.collect();
    let get = |key: &str| field(&fields, key).to_string();
    match state {
        "default" => Some(KillfeedLayout::Default),
        "even" => Some(KillfeedLayout::Even {
            atlas: get("atlas"),
            passed: get("passed"),
        }),
        "waiting" => Some(KillfeedLayout::Waiting {
            reason: get("reason"),
            style: get("style"),
            why: get("why"),
            atlas: get("atlas"),
        }),
        _ => None,
    }
}

impl KillfeedLayout {
    /// What is wrong and the step that fixes it, for a `waiting` report.
    fn reason_text(reason: &str, style: &str, why: &str, atlas: &str) -> String {
        match reason {
            "files" => msg::files(why),
            "hd_off" => msg::HD_OFF.to_string(),
            "no_hd" => msg::no_hd(style, atlas),
            "no_names" => msg::NO_NAMES.to_string(),
            "no_hooks" => msg::NO_HOOKS.to_string(),
            "slots" => msg::SLOTS.to_string(),
            other => msg::unknown(other),
        }
    }

    /// The warning a batch shows while the game's layout shows, or `None`
    /// when there is nothing to warn about (and a shown one goes).
    pub(super) fn warning(&self) -> Option<String> {
        match self {
            KillfeedLayout::Waiting {
                reason,
                style,
                why,
                atlas,
            } => Some(msg::warning(&Self::reason_text(reason, style, why, atlas))),
            KillfeedLayout::Even { atlas, passed } if !passed.is_empty() => {
                Some(msg::passed_over_warning(atlas, passed))
            }
            _ => None,
        }
    }

    /// The activity log's line.
    pub(super) fn log_line(&self) -> String {
        match self {
            KillfeedLayout::Default => msg::DEFAULT_LAYOUT_LOG_LINE.to_string(),
            KillfeedLayout::Even { atlas, passed } => msg::even_draws_log_line(atlas, passed),
            KillfeedLayout::Waiting {
                reason,
                style,
                why,
                atlas,
            } => {
                // The hook's words are the reason itself for `files`.
                let words = if reason == "files" { "" } else { why };
                msg::waiting_log_line(&Self::reason_text(reason, style, why, atlas), style, words)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_HD: &str = "KILLFEED_LAYOUT\twaiting\treason=no_hd\tstyle=ultrasharp\twhy=the atlas \
                         went up without its HD files: none for this ds_hd_style in \
                         dodstudio_hd\\sprites (run killfeed_icons.py --even)";

    #[test]
    fn a_waiting_report_reads_back_and_names_the_fix() {
        let layout = parse(NO_HD).expect("a report");
        let KillfeedLayout::Waiting { reason, style, .. } = &layout else {
            panic!("{layout:?}");
        };
        assert_eq!((reason.as_str(), style.as_str()), ("no_hd", "ultrasharp"));
        let warning = layout.warning().expect("a warning");
        assert!(warning.starts_with("Kill feed: the game's own layout is showing"));
        assert!(warning.contains("killfeed_icons.py --even with HD_STYLE=ultrasharp"));
        let line = layout.log_line();
        assert!(line.starts_with("⚠️ [HLAE] **Kill feed"));
        assert!(line.contains("The hook says: the atlas went up without its HD files"));
    }

    /// Every reason the hook sends gets its own fix, and one it doesn't know
    /// still warns.
    #[test]
    fn each_reason_warns_with_its_own_step() {
        let warn = |reason: &str| {
            parse(&format!(
                "KILLFEED_LAYOUT\twaiting\treason={reason}\tstyle=anime\twhy=no sprites\\dodstudio_killfeed.spr"
            ))
            .and_then(|l| l.warning())
            .unwrap()
        };
        assert!(warn("files").contains("didn't load: no sprites\\dodstudio_killfeed.spr"));
        assert!(warn("hd_off").contains("ds_hd_enabled 0"));
        assert!(warn("no_hd").contains("HD_STYLE=anime"));
        assert!(warn("no_names").contains("hud.txt"));
        assert!(warn("no_hooks").contains("icon draw"));
        assert!(warn("slots").contains("Start the game again"));
        assert!(warn("something_new").contains("(something_new)"));
        // The `files` reason is the hook's words already: not said twice.
        let files = parse("KILLFEED_LAYOUT\twaiting\treason=files\twhy=gone").unwrap();
        assert!(!files.log_line().contains("The hook says"));
    }

    #[test]
    fn the_layout_drawing_or_default_clears_the_warning() {
        let even = parse("KILLFEED_LAYOUT\teven").unwrap();
        assert_eq!(
            even,
            KillfeedLayout::Even {
                atlas: String::new(),
                passed: String::new()
            }
        );
        assert_eq!(even.warning(), None);
        assert!(even.log_line().contains("the even layout draws"));
        let default = parse("KILLFEED_LAYOUT\tdefault\tnew=1").unwrap();
        assert_eq!(default.warning(), None);
    }

    /// The atlas the hook draws (#2086) reaches the activity log, and a
    /// waiting overrides atlas names its own fix, not a style's build.
    #[test]
    fn the_atlas_is_named_and_the_overrides_one_gets_its_own_fix() {
        let even =
            parse("KILLFEED_LAYOUT\teven\tatlas=dodstudio_killfeed_ultrasharp").expect("a report");
        assert_eq!(
            even,
            KillfeedLayout::Even {
                atlas: "dodstudio_killfeed_ultrasharp".to_string(),
                passed: String::new()
            }
        );
        assert_eq!(even.warning(), None);
        assert!(
            even.log_line()
                .contains("from dodstudio_killfeed_ultrasharp.spr")
        );
        let over = parse(
            "KILLFEED_LAYOUT\twaiting\treason=no_hd\tstyle=anime\tatlas=dodstudio_killfeed_overrides\twhy=x",
        )
        .expect("a report");
        let warning = over.warning().expect("a warning");
        assert!(warning.contains("--to-overrides"), "{warning}");
        assert!(!warning.contains("HD_STYLE=anime"), "{warning}");
        let own = parse(
            "KILLFEED_LAYOUT\twaiting\treason=no_hd\tstyle=anime\tatlas=dodstudio_killfeed_anime\twhy=x",
        )
        .unwrap();
        assert!(own.warning().unwrap().contains("HD_STYLE=anime"));
    }

    /// A load that passed a newer atlas over (built while the game was
    /// open) is logged and warned about: the batch's clips keep the old kill
    /// feed (#2093's round 3).
    #[test]
    fn a_passed_over_atlas_is_logged_and_warned() {
        let even = parse(
            "KILLFEED_LAYOUT\teven\tatlas=dodstudio_killfeed\tpassed=dodstudio_killfeed_ultrasharp",
        )
        .expect("a report");
        let line = even.log_line();
        assert!(line.contains("from dodstudio_killfeed.spr"), "{line}");
        assert!(
            line.contains("dodstudio_killfeed_ultrasharp has no HD frames"),
            "{line}"
        );
        let warning = even.warning().expect("a warning");
        assert!(
            warning.contains("dodstudio_killfeed_ultrasharp"),
            "{warning}"
        );
        assert!(warning.contains("restarts"), "{warning}");
        // A frozen atlas whose frames were deleted is the older look, not a
        // newer one (#2093's round 4).
        let frozen = parse(
            "KILLFEED_LAYOUT\teven\tatlas=dodstudio_killfeed_ultrasharp\tpassed=dodstudio_killfeed_overrides",
        )
        .expect("a report");
        let warning = frozen.warning().expect("a warning");
        assert!(
            warning.contains("dodstudio_killfeed_overrides"),
            "{warning}"
        );
        assert!(!warning.contains("newer"), "{warning}");
    }

    #[test]
    fn other_markers_are_not_reports() {
        assert!(parse("CLIP_SUMMARY\tclip=1").is_none());
        assert!(parse("KILLFEED_LAYOUTX\teven").is_none());
        assert!(parse("KILLFEED_LAYOUT").is_none());
        assert!(parse("KILLFEED_LAYOUT\tsideways").is_none());
    }
}
