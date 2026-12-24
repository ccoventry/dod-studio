use super::*;
use crate::settings_manager::AppSettings;
use crate::test_support::Scratch;
use serde_json::json;

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// A file as a build of `version` would save it: what it loaded at `path`,
/// saved back.
fn run_and_save(path: &Path, version: &str) {
    let mut settings = crate::settings_keep::read(&fs::read_to_string(path).unwrap()).unwrap();
    settings.save_to(path, version).unwrap();
}

/// A full settings file from a build before the stamp (made-up values).
fn full_unstamped() -> Value {
    let mut v = serde_json::to_value(AppSettings::default()).unwrap();
    v["recent_projects"] = json!(["D:/Projects/one.dodstudio", "D:/Projects/two.dodstudio"]);
    v["render_while_capturing"] = json!(true);
    v["take_after_finish"] = json!("delete");
    v["future_field"] = json!("from a newer build");
    v
}

/// What an older build without #1580 makes of it, as 0.2.0 did: fields it
/// doesn't have are gone (`recent_projects` is one this build has), values
/// it has no field for come back as defaults, and no stamp.
fn damaged(full: &Value) -> Value {
    let mut v = full.clone();
    let map = v.as_object_mut().unwrap();
    for gone in ["future_field", "recent_projects", SAVED_BY] {
        map.remove(gone);
    }
    v["render_while_capturing"] = json!(false);
    v["take_after_finish"] = json!("keep");
    v
}

#[test]
fn each_save_refreshes_this_versions_copy() {
    let dir = Scratch::new("settings_backup_rolling");
    let path = dir.path().join("settings.json");
    fs::write(&path, json!({ SAVED_BY: "0.3.0" }).to_string()).unwrap();
    run_and_save(&path, "0.3.0");
    let copy = dir.path().join("settings.0.3.0.json");
    assert_eq!(
        fs::read_to_string(&copy).unwrap(),
        fs::read_to_string(&path).unwrap()
    );
}

/// The #1580 sequence: a build with this code starts on a 0.2.1 file, the
/// channel goes to an older stable that drops what it doesn't know and
/// resets what it can't read, then back. This version's full copy survives.
#[test]
fn a_full_copy_survives_a_downgrade_and_back() {
    let dir = Scratch::new("settings_backup_1580");
    let path = dir.path().join("settings.json");
    let full = full_unstamped();
    fs::write(&path, full.to_string()).unwrap();
    run_and_save(&path, "0.3.0");
    let after_first_save = read_json(&path);

    // The older stable rewrites the file.
    fs::write(&path, damaged(&after_first_save).to_string()).unwrap();
    // Back on the build with this code.
    run_and_save(&path, "0.3.0");
    run_and_save(&path, "0.3.0");

    assert_eq!(
        read_json(&dir.path().join("settings.0.3.0.before-older.1.json")),
        after_first_save
    );
    assert_eq!(read_json(&dir.path().join("settings.older.json")), full);
}

/// After the set-aside, this version's copy follows its saves again.
#[test]
fn this_versions_copy_keeps_refreshing_after_a_downgrade() {
    let dir = Scratch::new("settings_backup_refresh_after");
    let path = dir.path().join("settings.json");
    fs::write(&path, full_unstamped().to_string()).unwrap();
    run_and_save(&path, "0.3.0");
    fs::write(&path, damaged(&read_json(&path)).to_string()).unwrap();
    run_and_save(&path, "0.3.0");

    let mut settings = crate::settings_keep::read(&fs::read_to_string(&path).unwrap()).unwrap();
    settings.capture_fps = 240;
    settings.save_to(&path, "0.3.0").unwrap();
    assert_eq!(
        read_json(&dir.path().join("settings.0.3.0.json"))["capture_fps"],
        json!(240)
    );
}

/// Writes what an older build of `older` (None: one from before the stamp)
/// makes of the file at `path`.
fn downgrade(path: &Path, older: Option<&str>) {
    let mut file = damaged(&read_json(path));
    if let Some(older) = older {
        stamp(&mut file, older);
    }
    fs::write(path, file.to_string()).unwrap();
}

fn asides_in(dir: &Path) -> Vec<String> {
    names(dir)
        .into_iter()
        .filter(|n| n.contains(".before-"))
        .collect()
}

/// The last three set-aside copies stay, numbered in order.
#[test]
fn a_version_keeps_its_last_three_set_aside_copies() {
    let dir = Scratch::new("settings_backup_three_asides");
    let path = dir.path().join("settings.json");
    fs::write(&path, full_unstamped().to_string()).unwrap();
    run_and_save(&path, "0.3.0");
    for older in ["0.2.0", "0.2.1", "0.2.2", "0.2.3"] {
        downgrade(&path, Some(older));
        run_and_save(&path, "0.3.0");
    }
    assert_eq!(
        asides_in(dir.path()),
        [
            "settings.0.3.0.before-0.2.1.2.json",
            "settings.0.3.0.before-0.2.2.3.json",
            "settings.0.3.0.before-0.2.3.4.json",
        ]
    );
}

/// Going down twice with nothing done in between, on a file that was
/// already stamped (so there is no full `settings.older.json`): the full
/// copy survives.
#[test]
fn a_full_copy_survives_two_quick_downgrades() {
    let dir = Scratch::new("settings_backup_double_flip");
    let path = dir.path().join("settings.json");
    let mut full = full_unstamped();
    stamp(&mut full, "0.3.0");
    fs::write(&path, full.to_string()).unwrap();
    run_and_save(&path, "0.3.0");
    let before_downgrades = read_json(&path);
    for _ in 0..2 {
        downgrade(&path, None);
        run_and_save(&path, "0.3.0");
    }
    assert_eq!(
        read_json(&dir.path().join("settings.0.3.0.before-older.1.json")),
        before_downgrades
    );
}

/// When the copy can't be set aside, that save leaves it as it is.
#[test]
fn a_failed_set_aside_keeps_this_versions_copy() {
    let dir = Scratch::new("settings_backup_aside_fails");
    let path = dir.path().join("settings.json");
    fs::write(&path, full_unstamped().to_string()).unwrap();
    run_and_save(&path, "0.3.0");
    let full_copy = read_json(&dir.path().join("settings.0.3.0.json"));
    // A folder where the set-aside copy would go makes the move fail.
    fs::create_dir(dir.path().join("settings.0.3.0.before-older.1.json")).unwrap();
    downgrade(&path, None);
    run_and_save(&path, "0.3.0");
    assert_eq!(
        read_json(&dir.path().join("settings.0.3.0.json")),
        full_copy
    );
}

#[test]
fn a_file_from_before_the_stamp_is_copied_as_older() {
    let dir = Scratch::new("settings_backup_older");
    let path = dir.path().join("settings.json");
    let text = json!({ "language": "en" }).to_string();
    before_save(&path, text.as_bytes()).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("settings.older.json")).unwrap(),
        text
    );
}

#[test]
fn a_stamped_file_is_not_copied_before_the_save() {
    let dir = Scratch::new("settings_backup_stamped");
    let path = dir.path().join("settings.json");
    let text = json!({ SAVED_BY: "0.2.2" }).to_string();
    before_save(&path, text.as_bytes()).unwrap();
    assert!(names(dir.path()).is_empty());
}

#[test]
fn an_unreadable_file_is_copied_before_the_save() {
    let dir = Scratch::new("settings_backup_unreadable");
    let path = dir.path().join("settings.json");
    before_save(&path, b"{\"language\": \"e").unwrap();
    assert_eq!(
        fs::read(dir.path().join("settings.unreadable.json")).unwrap(),
        b"{\"language\": \"e"
    );
    let empty = Scratch::new("settings_backup_empty");
    before_save(&empty.path().join("settings.json"), b" ").unwrap();
    assert!(names(empty.path()).is_empty());
}

#[test]
fn a_file_that_is_not_utf8_is_copied_as_it_is() {
    let dir = Scratch::new("settings_backup_not_utf8");
    let path = dir.path().join("settings.json");
    let bytes = [b'{', 0xff, 0xfe, b'}'];
    before_save(&path, &bytes).unwrap();
    assert_eq!(
        fs::read(dir.path().join("settings.unreadable.json")).unwrap(),
        bytes
    );
}

#[test]
fn only_version_copies_are_trimmed_to_the_newest() {
    let dir = Scratch::new("settings_backup_trim");
    let path = dir.path().join("settings.json");
    // Copies made by hand, a version-shaped one among them, and one whose
    // stamp doesn't match its name.
    for keep in [
        "settings.2026-11-01 good.json",
        "settings.2026.11.01.json",
        "settings.1.2.3.json",
        "settings.older.json",
        "settings.1.2.json",
    ] {
        fs::write(dir.path().join(keep), "{}").unwrap();
    }
    fs::write(
        dir.path().join("settings.0.0.9.json"),
        json!({ SAVED_BY: "0.1.0" }).to_string(),
    )
    .unwrap();
    // 0.1.0's set-aside copy goes with it; 0.1.1's is the newest of all
    // and stays.
    fs::write(dir.path().join("settings.0.1.0.before-older.1.json"), "{}").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(dir.path().join("settings.0.1.1.before-older.1.json"), "{}").unwrap();
    for v in ["0.1.0", "0.1.1", "0.1.2", "0.1.3", "0.1.4"] {
        fs::write(&path, json!({ SAVED_BY: v }).to_string()).unwrap();
        run_and_save(&path, v);
        // Distinct modified times on file systems with coarse clocks.
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        names(dir.path()),
        [
            "settings.0.0.9.json",
            "settings.0.1.1.before-older.1.json",
            "settings.0.1.2.json",
            "settings.0.1.3.json",
            "settings.0.1.4.json",
            "settings.1.2.3.json",
            "settings.1.2.json",
            "settings.2026-11-01 good.json",
            "settings.2026.11.01.json",
            "settings.json",
            "settings.older.json",
        ]
    );
}

/// A dev build and an installed one open at once save in turn: each only
/// rewrites its own copy, so the other copies stay.
#[test]
fn two_versions_saving_in_turn_keep_the_other_copies() {
    let dir = Scratch::new("settings_backup_pingpong");
    let path = dir.path().join("settings.json");
    fs::write(&path, full_unstamped().to_string()).unwrap();
    run_and_save(&path, "0.2.0");
    std::thread::sleep(std::time::Duration::from_millis(20));
    for _ in 0..4 {
        for v in ["0.2.2", "0.2.3-dev"] {
            run_and_save(&path, v);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    assert_eq!(
        names(dir.path()),
        [
            "settings.0.2.0.json",
            "settings.0.2.2.json",
            "settings.0.2.3-dev.json",
            "settings.json",
            "settings.older.json",
        ]
    );
}

#[test]
fn a_debug_build_says_dev_in_its_version() {
    let dev = format!("{}-dev", env!("CARGO_PKG_VERSION"));
    assert_eq!(this_version() == dev, cfg!(debug_assertions));
}

#[test]
fn version_shaped_names() {
    for name in [
        "settings.0.2.1.json",
        "settings.0.2.1-18.json",
        "settings.0.2.1-18+h3.json",
        "settings.0.2.2-dev.json",
    ] {
        assert!(named_version(name).is_some(), "{name}");
    }
    for name in [
        "settings.json",
        "settings.older.json",
        "settings.2026-11-01 good.json",
        "settings.1.2.json",
        "settings.0.2.x.json",
        "settings.0.3.0.before-older.1.json",
        "settings.json.bak",
    ] {
        assert!(named_version(name).is_none(), "{name}");
    }
}

#[test]
fn a_version_is_made_safe_for_a_file_name() {
    assert_eq!(file_safe("0.2.1-18+h3"), "0.2.1-18+h3");
    assert_eq!(file_safe("a/b:c"), "a_b_c");
}
