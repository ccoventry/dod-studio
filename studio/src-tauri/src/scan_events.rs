//! The queue scan's `scan_progress` event (#1737). Every scan has an id the
//! frontend chose, and every event carries it back, so a scan's last event
//! cannot be taken for the next scan's. `ScanEvents::emit` is the only place
//! that names the event, so an emit cannot go out without the id.

use tauri::Emitter;

/// Puts the scan's id on a `scan_progress` payload.
fn with_scan_id(scan_id: u64, mut payload: serde_json::Value) -> serde_json::Value {
    if let Some(fields) = payload.as_object_mut() {
        fields.insert("scan_id".to_string(), serde_json::json!(scan_id));
    }
    payload
}

/// One scan's way to send `scan_progress`: its app handle and its id.
pub struct ScanEvents {
    app: tauri::AppHandle,
    scan_id: u64,
}

impl ScanEvents {
    pub fn new(app: tauri::AppHandle, scan_id: u64) -> Self {
        Self { app, scan_id }
    }

    pub fn scan_id(&self) -> u64 {
        self.scan_id
    }

    /// Sends one `scan_progress` event with this scan's id on it.
    pub fn emit(&self, payload: serde_json::Value) {
        let _ = self
            .app
            .emit("scan_progress", with_scan_id(self.scan_id, payload));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_id_is_put_on_every_kind_of_event_and_nothing_else_changes() {
        // A line of each kind the scan emits: listing, keying, parsing, the end.
        for fields in [
            serde_json::json!({ "scanned": 0, "found": 0, "listing": true }),
            serde_json::json!({ "scanned": 0, "found": 0, "keying": true }),
            serde_json::json!({ "scanned": 2, "found": 1, "total": 5 }),
            serde_json::json!({ "status": "Complete", "skipped": [] }),
        ] {
            let tagged = with_scan_id(41, fields.clone());
            assert_eq!(
                tagged["scan_id"], 41,
                "the id the frontend passed comes back"
            );
            for (key, value) in fields.as_object().unwrap() {
                assert_eq!(&tagged[key], value, "{key} is left as it was");
            }
        }
    }

    /// The event is named here and nowhere else: any other emit would go out
    /// without the scan's id, and the page would drop it.
    #[test]
    fn no_other_code_names_the_scan_progress_event() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let quoted = format!("\"{}\"", "scan_progress");
        let mut stack = vec![src];
        let mut named = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && path.file_name().is_some_and(|n| n != "scan_events.rs")
                    && std::fs::read_to_string(&path).unwrap().contains(&quoted)
                {
                    named.push(path.display().to_string());
                }
            }
        }
        assert!(
            named.is_empty(),
            "name the event only in scan_events.rs: {named:?}"
        );
    }

    /// The pages read `p.scan_id`, and this side writes it: a rename on one
    /// side only would make both listeners drop every event.
    #[test]
    fn the_pages_read_the_field_name_this_side_writes() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src");
        for page in ["queue_scan.js", "rescan_recent.js"] {
            let text = std::fs::read_to_string(src.join(page)).unwrap();
            assert!(
                text.contains("p.scan_id"),
                "{page} reads the scan id from the event"
            );
        }
        assert!(with_scan_id(1, serde_json::json!({}))["scan_id"] == 1);
    }
}
