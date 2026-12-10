// Test-only stand-in for `@tauri-apps/api/webview`, paired with `tauri-core.js`.
// demo_drop.js subscribes to file drops on the current webview; a test drops
// files by calling `window.__mockDrop(payload)` with the payload the real
// event carries (`{ type: 'drop', paths, position }`).
export function getCurrentWebview() {
  return {
    onDragDropEvent: (handler) => {
      window.__mockDrop = (payload) => handler({ payload });
      return Promise.resolve(() => {});
    },
  };
}
