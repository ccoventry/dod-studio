// Test-only stand-in for `@tauri-apps/api/window`, paired with `tauri-core.js`.
// Covers exactly what main.js/updater_pane.js call on the current window:
// onCloseRequested (a test closes the window with __mockCloseWindow), destroy
// (counted in __mockWindowDestroyed), and setTitle.
export function getCurrentWindow() {
  return {
    onCloseRequested: (handler) => {
      window.__mockCloseWindow = () => { handler({ preventDefault: () => {} }); };
      return Promise.resolve(() => {});
    },
    destroy: () => {
      window.__mockWindowDestroyed = (window.__mockWindowDestroyed || 0) + 1;
      return Promise.resolve();
    },
    setTitle: (title) => {
      document.title = title;
      return Promise.resolve();
    },
  };
}
