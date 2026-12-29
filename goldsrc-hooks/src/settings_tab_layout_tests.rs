use super::*;

// Design pixels, as the pre-Anniversary window draws them; the 25th
// Anniversary build scales them with its menus.
const LEFT: i32 = 8;
const COLUMN: i32 = 254;
const CELL_WIDE: i32 = 246;
const LINE: i32 = 22;
const HEADING_TALL: i32 = 20;
const GAP: i32 = 6;
/// A dropdown's label takes this much of its cell; the box takes the rest.
const CHOICE_LABEL_WIDE: i32 = 104;
/// Where the scroll buttons sit: right of both columns.
const SCROLL_X: i32 = LEFT + 2 * COLUMN - 2;
const SCROLL_WIDE: i32 = 20;

/// The buttons at the right of the two lines at the top.
const COPY_WIDE: i32 = 130;
const COPY_X: i32 = LEFT + 2 * COLUMN - GAP - COPY_WIDE;

/// What the help line says over each control that isn't a setting's own.
pub(super) const NOTE_HELP: &str =
    "A change lasts until the game closes, or a config or Studio's Initial Commands set it again.";
pub(super) const COPY_HELP: &str =
    "Copies your changes here, for autoexec.cfg or your own cfg (the game rewrites config.cfg).";
pub(super) const SAVED_HELP: &str =
    "This tab used to save. Your configs decide the look now, so what it saved isn't applied.";
pub(super) const COPY_SAVED_HELP: &str =
    "Copies them, for autoexec.cfg or your own cfg. Their file stays, renamed settings_old.cfg.";
pub(super) const RESET_HELP: &str = "Puts every setting changed here back to what it was before.";

fn control(out: &mut String, name: &str, fields: &[(&str, String)]) {
    out.push_str(&format!("\t\"{name}\"\n\t{{\n"));
    for (key, value) in fields {
        out.push_str(&format!("\t\t\"{key}\"\t\t\"{value}\"\n"));
    }
    out.push_str("\t}\n");
}

fn place(kind: &str, name: &str, at: (i32, i32, i32, i32)) -> Vec<(&'static str, String)> {
    vec![
        ("ControlName", kind.to_string()),
        ("fieldName", name.to_string()),
        ("xpos", at.0.to_string()),
        ("ypos", at.1.to_string()),
        ("wide", at.2.to_string()),
        ("tall", at.3.to_string()),
        ("visible", "1".to_string()),
        ("enabled", "1".to_string()),
    ]
}

fn cell(out: &mut String, row: &Row, x: i32, y: i32) {
    let name = format!("cvar_{}", row.cvar);
    let help = format!("{}: {}", row.cvar, row.help);
    match row.kind {
        Kind::Check => {
            let mut f = place("CheckButton", &name, (x, y, CELL_WIDE, LINE));
            f.push(("labelText", row.label.to_string()));
            f.push(("textAlignment", "west".to_string()));
            f.push(("helptext", help));
            control(out, &name, &f);
        }
        Kind::Choice(_) | Kind::Styles => {
            let label = format!("label_{}", row.cvar);
            let mut f = place("Label", &label, (x + 4, y, CHOICE_LABEL_WIDE - 4, LINE));
            f.push(("labelText", row.label.to_string()));
            f.push(("textAlignment", "west".to_string()));
            f.push(("helptext", help.clone()));
            control(out, &label, &f);
            let mut f = place(
                "ComboBox",
                &name,
                (
                    x + CHOICE_LABEL_WIDE,
                    y + 1,
                    CELL_WIDE - CHOICE_LABEL_WIDE,
                    LINE - 2,
                ),
            );
            f.push(("editable", "0".to_string()));
            f.push(("helptext", help));
            control(out, &name, &f);
        }
    }
}

fn heading(out: &mut String, area: &Area, x: i32, y: i32, wide: i32) {
    let name = format!("Heading{}", area.key);
    let mut f = place("Label", &name, (x, y, wide, HEADING_TALL));
    f.push(("labelText", area.title.to_string()));
    f.push(("textAlignment", "west".to_string()));
    control(out, &name, &f);
}

/// One of the lines at the top: its text, and a button at its right.
struct TopLine {
    label: &'static str,
    text: &'static str,
    help: &'static str,
    button: &'static str,
    button_text: &'static str,
    command: &'static str,
    button_help: &'static str,
}

const TOP_LINES: [TopLine; 2] = [
    TopLine {
        label: NOTE_LABEL,
        text: NOTE,
        help: NOTE_HELP,
        button: "CopySettingsButton",
        button_text: "Copy as commands",
        command: COPY_COMMAND,
        button_help: COPY_HELP,
    },
    // The hook writes how many there are, and hides the line with none.
    TopLine {
        label: SAVED_NOTE,
        text: "Settings you saved before aren't used any more.",
        help: SAVED_HELP,
        button: COPY_SAVED_BUTTON,
        button_text: "Copy old settings",
        command: COPY_SAVED_COMMAND,
        button_help: COPY_SAVED_HELP,
    },
];

fn top_line(out: &mut String, line: &TopLine, y: i32) {
    let mut f = place("Label", line.label, (LEFT, y, COPY_X - GAP - LEFT, LINE));
    f.push(("labelText", line.text.to_string()));
    f.push(("textAlignment", "west".to_string()));
    f.push(("helptext", line.help.to_string()));
    control(out, line.label, &f);
    let mut f = place("Button", line.button, (COPY_X, y, COPY_WIDE, LINE));
    f.push(("labelText", line.button_text.to_string()));
    f.push(("textAlignment", "center".to_string()));
    f.push(("Command", line.command.to_string()));
    f.push(("helptext", line.button_help.to_string()));
    control(out, line.button, &f);
}

/// `ui/Settings.res`, from [`AREAS`]: the lines at the top, then each area's
/// heading and its rows two to a line (a paired area takes a column each),
/// then Reset, and the scroll buttons beside it all.
pub(super) fn settings_res() -> String {
    let mut out = String::from("\"dodstudio_ui/Settings.res\"\n{\n");
    let mut y = 4;
    for line in &TOP_LINES {
        top_line(&mut out, line, y);
        y += LINE + 2;
    }
    y += GAP - 2;
    let mut areas = AREAS.iter();
    while let Some(area) = areas.next() {
        if area.pair
            && let Some(other) = areas.next()
        {
            let mut bottom = y;
            for (column, a) in [area, other].into_iter().enumerate() {
                let x = LEFT + column as i32 * COLUMN;
                heading(&mut out, a, x, y, CELL_WIDE);
                let mut row_y = y + HEADING_TALL;
                for row in a.rows {
                    cell(&mut out, row, x, row_y);
                    row_y += LINE;
                }
                bottom = bottom.max(row_y);
            }
            y = bottom + GAP;
            continue;
        }
        heading(&mut out, area, LEFT, y, 2 * COLUMN - GAP);
        y += HEADING_TALL;
        for pair in area.rows.chunks(2) {
            for (column, row) in pair.iter().enumerate() {
                cell(&mut out, row, LEFT + column as i32 * COLUMN, y);
            }
            y += LINE;
        }
        y += GAP;
    }
    let mut f = place("Button", "ResetSettingsButton", (LEFT, y, 128, 24));
    f.push(("labelText", "Undo my changes".to_string()));
    f.push(("textAlignment", "center".to_string()));
    f.push(("Command", "reset_settings".to_string()));
    f.push(("helptext", RESET_HELP.to_string()));
    control(&mut out, "ResetSettingsButton", &f);
    for (name, command, text, at_y) in [
        (SCROLL_UP, SCROLL_UP_COMMAND, "▲", 4),
        (SCROLL_DOWN, SCROLL_DOWN_COMMAND, "▼", 218),
    ] {
        let mut f = place("Button", name, (SCROLL_X, at_y, SCROLL_WIDE, LINE));
        f.push(("labelText", text.to_string()));
        f.push(("textAlignment", "center".to_string()));
        f.push(("Command", command.to_string()));
        f.push((
            "helptext",
            "Scroll the settings (the mouse wheel does too).".to_string(),
        ));
        control(&mut out, name, &f);
    }
    out.push_str("}\n");
    out
}
