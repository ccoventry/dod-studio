//! `dod-studio-cli`'s words for a demo that recorded more than one map (#217):
//! its output covers only the first.

/// The Markdown report's line on the maps, `None` for a demo of one map.
/// `names` are ready for Markdown. The app's text words them the same way
/// (`studio/src/several_maps.js`).
pub fn recorded_line(names: &[String]) -> Option<String> {
    let [first, rest @ ..] = names else {
        return None;
    };
    if rest.is_empty() {
        return None;
    }
    let listed = if rest.iter().all(|name| name == first) {
        format!("{first} each time")
    } else {
        names.join(", ")
    };
    Some(format!(
        "Maps recorded: {} ({listed}). This report covers only the first",
        names.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_demo_of_several_maps_gets_a_line() {
        let line = |names: &[&str]| {
            recorded_line(&names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>())
        };
        assert_eq!(line(&[]), None);
        assert_eq!(line(&["dod_anzio"]), None);
        assert_eq!(
            line(&["dod_anzio", "dod_flash"]).as_deref(),
            Some("Maps recorded: 2 (dod_anzio, dod_flash). This report covers only the first")
        );
        assert_eq!(
            line(&["dod_anzio", "dod_anzio", "dod_anzio"]).as_deref(),
            Some("Maps recorded: 3 (dod_anzio each time). This report covers only the first")
        );
    }
}
