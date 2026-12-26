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
/// Reset to defaults and Use recommended, side by side under the rows.
const RESET_WIDE: i32 = 128;

/// The note at the top of the tab, on how its values are kept.
const NOTE: &str = "Kept for the next launch. Studio's Initial Commands still win.";
const NOTE_HELP: &str = "A change is saved to dodstudio_ui/settings.cfg, never config.cfg, and applied when the game starts. Studio's Initial Commands, and any .cfg they exec, run at every demo load and win for the session.";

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
    cell_wide(out, row, (x, y), CELL_WIDE);
}

/// A recommended row: a line of its own, so its label has room for the
/// mark (#1824).
fn recommended_cell(out: &mut String, row: &Row, y: i32) {
    cell_wide(out, row, (LEFT, y), 2 * COLUMN - GAP);
}

fn cell_wide(out: &mut String, row: &Row, (x, y): (i32, i32), wide: i32) {
    let name = format!("cvar_{}", row.cvar);
    let help = format!("{}: {}", row.cvar, row.help);
    match row.kind {
        Kind::Check => {
            let label = if is_recommended(row.cvar) {
                format!("{} {RECOMMENDED_MARK}", row.label)
            } else {
                row.label.to_string()
            };
            let mut f = place("CheckButton", &name, (x, y, wide, LINE));
            f.push(("labelText", label));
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

/// `ui/Settings.res`, from [`AREAS`]: the note, then each area's heading
/// and its rows two to a line (a paired area takes a column each; a
/// recommended row leads its area on a line of its own), then Reset and Use
/// recommended, and the scroll buttons beside it all.
pub(super) fn settings_res() -> String {
    let mut out = String::from("\"dodstudio_ui/Settings.res\"\n{\n");
    let mut f = place("Label", "Note", (LEFT, 4, 2 * COLUMN - GAP, HEADING_TALL));
    f.push(("labelText", NOTE.to_string()));
    f.push(("textAlignment", "west".to_string()));
    f.push(("helptext", NOTE_HELP.to_string()));
    control(&mut out, "Note", &f);
    let mut y = 4 + HEADING_TALL + GAP;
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
        let (marked, rest): (Vec<&Row>, Vec<&Row>) =
            area.rows.iter().partition(|r| is_recommended(r.cvar));
        for row in marked {
            recommended_cell(&mut out, row, y);
            y += LINE;
        }
        for pair in rest.chunks(2) {
            for (column, row) in pair.iter().enumerate() {
                cell(&mut out, row, LEFT + column as i32 * COLUMN, y);
            }
            y += LINE;
        }
        y += GAP;
    }
    let mut f = place("Button", "ResetSettingsButton", (LEFT, y, RESET_WIDE, 24));
    f.push(("labelText", "Reset to defaults".to_string()));
    f.push(("textAlignment", "center".to_string()));
    f.push(("Command", "reset_settings".to_string()));
    f.push((
        "helptext",
        "Put every setting changed here back to its default, and forget the saved values."
            .to_string(),
    ));
    control(&mut out, "ResetSettingsButton", &f);
    let mut f = place(
        "Button",
        "UseRecommendedButton",
        (LEFT + RESET_WIDE + GAP, y, RESET_WIDE, 24),
    );
    f.push(("labelText", "Use recommended".to_string()));
    f.push(("textAlignment", "center".to_string()));
    f.push(("Command", USE_RECOMMENDED_COMMAND.to_string()));
    f.push((
        "helptext",
        "Turn on every setting marked Recommended, and only those. Reset to defaults turns them off."
            .to_string(),
    ));
    control(&mut out, "UseRecommendedButton", &f);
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
