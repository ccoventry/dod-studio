//! The demos Studio remembers (#1584, `native::known_demos`): what a scan read
//! goes in, and the Demos page asks for the other copies of a project's demos.

use crate::scan_manager::SerializedDemo;
use native::known_demos::{self, Opened, OtherCopy, ProjectDemo, ScannedAs, Stores};
use native::match_demos::{self, MatchDemo, OpenDemo};
use native::messages::known_demos as lines;

/// What a scan said of `demo`, as the memory keeps it.
pub fn scanned_as(demo: &SerializedDemo) -> ScannedAs {
    let has_length = demo.playback_frames > 0 && demo.tickrate > 0.0;
    ScannedAs {
        length_secs: has_length.then(|| demo.playback_frames as f32 / demo.tickrate),
        maps: demo.signon_maps.clone(),
        damaged: demo.damage.is_some(),
        no_camera_data: demo.no_camera_data == Some(true),
        stalls: demo.stall_stop_secs.is_some_and(|secs| secs > 0.0),
        is_hltv: !demo.is_pov,
    }
}

/// Writes what a scan read to the memory. A failure costs only a hint later on.
pub fn remember_scanned(demos: Vec<Opened>) {
    if demos.is_empty() {
        return;
    }
    let (count, file) = (demos.len(), known_demos::store_file());
    native::log_markdown(&match known_demos::remember(&file, demos) {
        Ok(()) => lines::remembered(count),
        Err(e) => lines::not_saved(&file.display(), &e),
    });
}

/// For each of `demos`, in order, the other files of its recording that Studio
/// knows of. `opened`: they were opened, not only listed (`known_demos::other_copies`).
/// Looks at each such file on disk, which takes a while on a drive that is asleep.
#[tauri::command]
pub async fn other_demo_copies(
    demos: Vec<ProjectDemo>,
    opened: bool,
) -> Result<Vec<Vec<OtherCopy>>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let stores = Stores::of_studio();
        let look = known_demos::other_copies(&stores, &demos, opened);
        if let Some(e) = &look.not_saved {
            native::log_markdown(&lines::not_saved(&stores.known.display(), e));
        }
        native::log_markdown(&lines::looked(
            demos.len(),
            look.copies.iter().filter(|c| !c.is_empty()).count(),
            look.forgotten,
            started.elapsed().as_millis(),
        ));
        look.copies
    }))
    .await
}

/// The demos of the open demo's match that Studio knows of, HLTV for a POV demo and POV
/// for an HLTV one; `loads` is how many map loads it goes through. Looks at each on disk,
/// as [`other_demo_copies`] does.
#[tauri::command]
pub async fn match_demos_of(
    path: String,
    is_hltv: bool,
    loads: usize,
) -> Result<Vec<MatchDemo>, String> {
    crate::messages::spawn_blocking_result(tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let open = OpenDemo {
            path: std::path::Path::new(&path),
            is_hltv,
            loads,
        };
        let found = match_demos::match_demos(&Stores::of_studio(), &open);
        let ms = started.elapsed().as_millis();
        let offered = found.iter().filter(|demo| demo.path.is_some()).count();
        native::log_markdown(&lines::match_looked(is_hltv, offered, ms));
        found
    }))
    .await
}
