//! The form history of Studio's window (#2459).
//!
//! The window is a WebView2 one, whose browser saves what is typed into a
//! text box and offers it again, whatever the box's `autocomplete` says. A
//! Scheduled Command can hold a password, so `generalAutofillEnabled` is off
//! in `tauri.conf.json`, and nothing new is saved. What earlier versions
//! saved is cleared here, once: only the form history, in Studio's own
//! browser folder, never the settings, the window's stored data or anything
//! of the browsers the player uses.

use std::path::{Path, PathBuf};

use native::log_markdown;
use tauri::Manager;
use webview2_com::ClearBrowsingDataCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL, ICoreWebView2_13, ICoreWebView2Controller,
    ICoreWebView2Profile2,
};
use windows_core::Interface;

use crate::messages::form_history as text;

/// The empty file that says the history was cleared. It sits beside the
/// browser folder it is about, so a folder removed by hand takes it along.
const CLEARED_MARKER: &str = "form_history_cleared";

/// Clears the form history earlier versions saved, unless an earlier start
/// did. Returns at once: the browser clears in the background, and a clear
/// that fails is logged and tried again at the next start.
pub(crate) fn clear_saved_once(app: &tauri::AppHandle) {
    // Tauri keeps the window's browser folder here.
    let marker = match app.path().app_local_data_dir() {
        Ok(folder) => folder.join(CLEARED_MARKER),
        Err(e) => return log_markdown(&text::not_cleared(e)),
    };
    if marker.exists() {
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        return log_markdown(&text::not_cleared(text::NO_WINDOW));
    };
    let asked = window.with_webview(move |webview| {
        if let Err(e) = start_clearing(&webview.controller(), marker) {
            log_markdown(&text::not_cleared(e));
        }
    });
    if let Err(e) = asked {
        log_markdown(&text::not_cleared(e));
    }
}

/// Asks the browser of `controller` to clear its form history, and notes the
/// end at `marker`. Fails on a WebView2 too old to be asked.
fn start_clearing(
    controller: &ICoreWebView2Controller,
    marker: PathBuf,
) -> windows_core::Result<()> {
    let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
        note_cleared(&marker, result);
        Ok(())
    }));
    // SAFETY: COM calls on the window's own browser, on the window's thread,
    // where `with_webview` runs its closure.
    unsafe {
        controller
            .CoreWebView2()?
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile2>()?
            .ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL, &done)
    }
}

/// Logs how the clear ended, and writes `marker` once it worked.
fn note_cleared(marker: &Path, result: windows_core::Result<()>) {
    if let Err(e) = result {
        return log_markdown(&text::not_cleared(e));
    }
    log_markdown(text::CLEARED);
    if let Err(e) = std::fs::write(marker, "") {
        log_markdown(&text::marker_not_written(marker, e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    /// Every window of the app: one added later without the setting would
    /// save what is typed again.
    #[test]
    fn every_window_has_the_browsers_form_history_off() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = config["app"]["windows"].as_array().unwrap();
        assert!(!windows.is_empty());
        for window in windows {
            assert_eq!(window["generalAutofillEnabled"], false, "{window}");
        }
    }

    #[test]
    fn a_clear_that_failed_is_tried_again_at_the_next_start() {
        let folder = Scratch::new("form_history_failed");
        let marker = folder.path().join(CLEARED_MARKER);
        note_cleared(&marker, Err(windows_core::Error::empty()));
        assert!(!marker.exists());
        note_cleared(&marker, Ok(()));
        assert!(marker.exists());
    }
}
