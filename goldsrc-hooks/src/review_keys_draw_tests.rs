use super::*;

/// A stand-in for the engine's console font: 8 pixels a character.
fn measure(text: &CString) -> i32 {
    text.as_bytes().len() as i32 * 8
}

/// Wide enough for either key line on one row.
const WIDE: i32 = 2000;
/// 640x480's room, about: too narrow for either key line on one row.
const NARROW: i32 = 400;

fn english(key: &Key) -> String {
    key.label.to_string()
}

fn panel() -> Panel {
    Panel {
        status: "Loading the demo...".to_string(),
        keys: true,
        ..Panel::default()
    }
}

fn text(line: &BoxLine) -> String {
    line.runs
        .iter()
        .map(|r| r.text.to_str().unwrap_or_default())
        .collect()
}

/// The key rows' text: every line after the status line.
fn key_rows(max: i32) -> Vec<String> {
    fit_keys(lines(&panel(), english), max, measure)
        .iter()
        .skip(1)
        .map(text)
        .collect()
}

#[test]
fn a_narrow_screen_breaks_the_key_lines_into_more_rows_each_inside_it() {
    assert_eq!(key_rows(WIDE).len(), 2);
    let narrow = key_rows(NARROW);
    assert!(narrow.len() > 2, "{narrow:?}");
    for row in &narrow {
        assert!(row.len() as i32 * 8 <= NARROW, "{row:?}");
    }
}

#[test]
fn no_key_row_starts_or_ends_with_a_gap_or_doubles_one() {
    for row in key_rows(WIDE).iter().chain(&key_rows(NARROW)) {
        assert_eq!(row.trim(), row, "{row:?}");
        assert!(!row.contains(&KEY_GAP.repeat(2)), "{row:?}");
    }
}

#[test]
fn breaking_the_key_lines_keeps_every_key_with_its_word() {
    let keys = |rows: Vec<String>| -> Vec<String> {
        rows.iter()
            .flat_map(|row| row.split(KEY_GAP))
            .map(str::to_string)
            .collect()
    };
    let wide = keys(key_rows(WIDE));
    assert_eq!(wide.len(), KEYS_LIST.len() + LAST_LINE.len());
    for (k, shown) in KEYS_LIST.iter().zip(&wide) {
        assert_eq!(shown, &format!("{} {}", k.label, k.word));
    }
    assert_eq!(keys(key_rows(NARROW)), wide);
}

#[test]
fn a_line_without_keys_is_left_as_it_is() {
    let fitted = fit_keys(lines(&panel(), english), NARROW, measure);
    assert_eq!(text(&fitted[0]), "Loading the demo...");
}

#[test]
fn the_key_line_lists_the_demo_keys() {
    assert!(LAST_LINE.iter().any(|k| k.label(english) == "PgUp/PgDn"
        && k.word == "demo"
        && k.action == Some(Action::NextDemo)));
}

#[test]
fn the_box_shows_what_the_keys_say_on_the_players_keyboard() {
    let russian = |key: &Key| match key.label {
        "Y" => "Н".to_string(),
        "X" => "Ч".to_string(),
        "Up" => "W".to_string(),
        _ => english(key),
    };
    let rows: Vec<String> = fit_keys(lines(&panel(), russian), WIDE, measure)
        .iter()
        .skip(1)
        .map(text)
        .collect();
    assert!(rows[0].starts_with("Н Yes    M Maybe"), "{rows:?}");
    assert!(rows[1].contains("Ч X-ray off    W/Down speed"), "{rows:?}");
}
