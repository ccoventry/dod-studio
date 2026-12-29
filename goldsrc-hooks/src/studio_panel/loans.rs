//! What the game's own windows lend DoD Studio's while it is open: the VCR
//! bar its slider, time and buttons, the console its history and input line,
//! and our hidden Load Demo windows their lists. Moving them is `hook::borrow`.

use super::*;

/// A control another GameUI window lends one of our tabs: it is moved onto
/// the tab, into the slot (an empty control in that tab's `.res`) whose place
/// it takes, and handed back when our window closes. It keeps working for its
/// own window: the VCR bar keeps updating its time label and slider through
/// its own pointers, and the slider keeps seeking through the bar; the
/// console keeps printing into its history and running what its input line
/// submits, wherever they are drawn. The bar's buttons keep the icons its own
/// layout draws on them.
pub(super) struct Loan {
    /// The lending window's panel name.
    pub source: &'static str,
    pub control: &'static str,
    pub slot: &'static str,
    /// Which of [`PAGES`] it goes on.
    pub page: usize,
}

pub(super) const LOANS: &[Loan] = &[
    Loan {
        source: VCR_BAR,
        control: "TimeSlider",
        slot: "TimeSliderSlot",
        page: PLAYBACK_PAGE,
    },
    Loan {
        source: VCR_BAR,
        control: "TimeLabel",
        slot: "TimeLabelSlot",
        page: PLAYBACK_PAGE,
    },
    vcr_button("StartButton", "startButton"),
    vcr_button("SlowerButton", "slowerButton"),
    vcr_button("StepBButton", "stepbButton"),
    vcr_button("PauseButton", "pauseButton"),
    vcr_button("PlayButton", "playButton"),
    vcr_button("StepFButton", "stepfButton"),
    vcr_button("FasterButton", "fasterButton"),
    vcr_button("EndButton", "endButton"),
    vcr_button("StopButton", "stopButton"),
    Loan {
        source: CONSOLE,
        control: "ConsoleHistory",
        slot: HISTORY_SLOT,
        page: CONSOLE_PAGE,
    },
    Loan {
        source: CONSOLE,
        control: CONSOLE_ENTRY,
        slot: "ConsoleEntrySlot",
        page: CONSOLE_PAGE,
    },
    Loan {
        source: CONSOLE,
        control: "ConsoleSubmit",
        slot: "ConsoleSubmitSlot",
        page: CONSOLE_PAGE,
    },
    // The Demos tab: our own (hidden) Load Demo window's list and Load
    // button. Its own OnCommand is ours, so Load runs viewdemo itself.
    Loan {
        source: DEMO_LIST,
        control: "DemoList",
        slot: "DemoListSlot",
        page: DEMOS_PAGE,
    },
    Loan {
        source: DEMO_LIST,
        control: "LoadButton",
        slot: "DemoLoadSlot",
        page: DEMOS_PAGE,
    },
    Loan {
        source: STREAK_LIST,
        control: "DemoList",
        slot: "StreakListSlot",
        page: STREAKS_PAGE,
    },
    Loan {
        source: STREAK_LIST,
        control: "LoadButton",
        slot: "StreakGoSlot",
        page: STREAKS_PAGE,
    },
    // The type-ahead list under the input line: a popup the console places
    // itself, next to its input line wherever that is. It only needs a
    // parent that is showing (the console window is hidden), so no slot.
    Loan {
        source: CONSOLE,
        control: TYPE_AHEAD,
        slot: "",
        page: CONSOLE_PAGE,
    },
];

/// One of the VCR bar's buttons, into the place of ours with its command.
const fn vcr_button(control: &'static str, slot: &'static str) -> Loan {
    Loan {
        source: VCR_BAR,
        control,
        slot,
        page: PLAYBACK_PAGE,
    }
}
/// The console's panel name, its input line and its type-ahead list.
pub(super) const CONSOLE: &str = "GameConsole";
pub(super) const CONSOLE_ENTRY: &str = "ConsoleEntry";
pub(super) const TYPE_AHEAD: &str = "CompletionList";
/// The button that brings another window's controls over to a page, that page
/// and that window: shown while the window's setting is off.
pub(super) const ENABLE_BUTTONS: &[(&str, usize, &str)] = &[
    ("EnablePlaybackButton", PLAYBACK_PAGE, VCR_BAR),
    ("EnableConsoleButton", CONSOLE_PAGE, CONSOLE),
];

/// Whether `source`'s controls are lent to our tabs: only while its setting
/// is on.
pub(super) fn lends(source: &str) -> bool {
    match source {
        VCR_BAR => viewdemo_in_panel(),
        CONSOLE => console_in_panel(),
        _ => true,
    }
}

/// Whether a loan is one of the VCR bar's buttons, whose slot is a button of
/// ours (`playButton`) rather than an empty label.
pub(super) fn is_vcr_button(loan: &Loan) -> bool {
    loan.source == VCR_BAR && loan.slot.ends_with("Button")
}

/// Where a press the playback strip hears of was made, going by the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pressed {
    /// On a control of the strip's own.
    Ours,
    /// On one of the VCR bar's, on the strip or back on the bar.
    Bars,
    /// On neither: from the keyboard, say.
    Unknown,
}

/// Whether `command`, heard by the playback strip, is the copy of a press the
/// VCR bar acts on itself. A panel hears every button that was ever put on
/// it, so once the bar has lent its buttons (`ever_lent`) the strip gets a
/// copy of each press of them, whatever command the bar's layout gives them.
/// Our own buttons say `vcr play`; one in a layout edited before #899, or
/// added by the player, may say `play` as the bar's do.
pub(super) fn is_copy(command: &str, ever_lent: bool, pressed: Pressed) -> bool {
    ever_lent
        && !command.starts_with("vcr ")
        && match pressed {
            Pressed::Ours => false,
            Pressed::Bars => true,
            Pressed::Unknown => is_lent_command(command),
        }
}

/// Whether `command` is one of those buttons' own.
pub(super) fn is_lent_command(command: &str) -> bool {
    LOANS.iter().filter(|l| is_vcr_button(l)).any(|l| {
        l.slot
            .strip_suffix("Button")
            .is_some_and(|c| c.eq_ignore_ascii_case(command))
    })
}
