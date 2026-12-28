//! The form history of Studio's window (#2459).
//!
//! The window is a WebView2 one, whose browser saves what is typed into a
//! text box and offers it again, whatever the box's `autocomplete` says. A
//! Scheduled Command can hold a password, so `generalAutofillEnabled` is off
//! in `tauri.conf.json`, and this version saves nothing. Each start clears
//! what a version without that setting saved: they all share one browser
//! folder, so going back to an older one fills it again. Only the form
//! history goes, never the window's stored choices, the settings or anything
//! of the browsers the player uses.

use std::io::ErrorKind;
use std::path::Path;
use std::time::Instant;

use native::log_markdown;
use tauri::Manager;
use webview2_com::ClearBrowsingDataCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL, ICoreWebView2_13, ICoreWebView2Controller,
    ICoreWebView2Profile2,
};
use windows_core::Interface;

use crate::messages::form_history as text;

/// The app's identifier before the rename to DoD Studio (#258), which named
/// its browser folder. The installer copies the pane choices out of it and
/// leaves the rest, which nothing uses any more.
const OLD_IDENTIFIER: &str = "com.dodtools.studio";

/// The files of a browser profile that hold its form history.
const FORM_HISTORY_FILES: &[&str] = &["Web Data", "Web Data-journal"];

/// Moves the browser folder of a WebView2 app elsewhere, as a test's
/// throwaway Studio does. The old name's folder isn't that Studio's to touch.
const BROWSER_FOLDER_ENV: &str = "WEBVIEW2_USER_DATA_FOLDER";

/// Clears the form history of earlier versions, today's name's and the old
/// one's. Returns at once: both go on in the background, and one that fails
/// is logged and tried again at the next start.
pub(crate) fn clear_at_start(app: &tauri::AppHandle) {
    match app.get_webview_window("main") {
        Some(window) => {
            let asked = window.with_webview(|webview| {
                if let Err(e) = start_clearing(&webview.controller()) {
                    log_markdown(&text::not_cleared(e));
                }
            });
            if let Err(e) = asked {
                log_markdown(&text::not_cleared(e));
            }
        }
        None => log_markdown(&text::not_cleared(text::NO_WINDOW)),
    }
    if std::env::var_os(BROWSER_FOLDER_ENV).is_some() {
        return;
    }
    match app.path().local_data_dir() {
        Ok(local) => {
            std::thread::spawn(move || remove_old_names(&local));
        }
        Err(e) => log_markdown(&text::old_not_looked_for(e)),
    }
}

/// Asks the browser of `controller` to clear its form history, and logs how
/// that ended. Fails on a WebView2 too old to be asked.
fn start_clearing(controller: &ICoreWebView2Controller) -> windows_core::Result<()> {
    log_markdown(text::CLEARING);
    let started = Instant::now();
    let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
        log_markdown(&match result {
            Ok(()) => text::cleared(started.elapsed()),
            Err(e) => text::not_cleared(e),
        });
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

/// Deletes the form history in the old name's browser folder under `local`
/// (`%LOCALAPPDATA%`), and nothing else there.
fn remove_old_names(local: &Path) {
    let profile = local.join(OLD_IDENTIFIER).join("EBWebView").join("Default");
    let mut removed = 0;
    for name in FORM_HISTORY_FILES {
        let file = profile.join(name);
        match std::fs::remove_file(&file) {
            Ok(()) => removed += 1,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => log_markdown(&text::old_not_removed(&file, e)),
        }
    }
    if removed > 0 {
        log_markdown(text::OLD_REMOVED);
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
    fn the_old_names_form_history_goes_and_its_pane_choices_stay() {
        let local = Scratch::new("form_history_old_name");
        let profile = |app: &str| local.path().join(app).join("EBWebView").join("Default");
        for app in [OLD_IDENTIFIER, "com.dodstudio.app"] {
            std::fs::create_dir_all(profile(app).join("Local Storage")).unwrap();
            std::fs::write(profile(app).join("Web Data"), "typed").unwrap();
        }
        remove_old_names(local.path());
        assert!(!profile(OLD_IDENTIFIER).join("Web Data").exists());
        assert!(profile(OLD_IDENTIFIER).join("Local Storage").is_dir());
        assert!(
            profile("com.dodstudio.app").join("Web Data").exists(),
            "the browser clears its own while it runs"
        );
    }
}
