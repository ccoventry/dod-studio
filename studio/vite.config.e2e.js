// Vite config used only for the Playwright frontend test harness
// (tests/e2e/). Never used by `npm run dev`/`build`/`tauri dev` — those keep
// using Vite's zero-config defaults against the real `@tauri-apps/*`
// packages. This one exists solely to redirect the Tauri IPC imports panel
// code makes to the mocks in tests/e2e/mocks/, so the same unmodified
// render_pane.js/ipc_bridge.js can run in a plain browser with no Rust
// backend. See tests/e2e/README.md.
import { defineConfig } from 'vite';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { registeredCommands, registeredPlugins } from './tests/e2e/mocks/registered_commands.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const LIB_RS = readFileSync(path.resolve(__dirname, 'src-tauri/src/lib.rs'), 'utf8');

export default defineConfig({
  // What lib.rs registers, for the core mock to refuse a handler for any other
  // command (#2170). A define, not an import: Vite pre-bundles the mock with
  // the plugin packages that import `@tauri-apps/api/core`, and that bundler
  // can't load a `?raw` import.
  define: {
    __E2E_REGISTERED_COMMANDS__: JSON.stringify([...registeredCommands(LIB_RS)]),
    __E2E_REGISTERED_PLUGINS__: JSON.stringify([...registeredPlugins(LIB_RS)]),
  },
  resolve: {
    alias: {
      '@tauri-apps/api/core': path.resolve(__dirname, 'tests/e2e/mocks/tauri-core.js'),
      '@tauri-apps/api/event': path.resolve(__dirname, 'tests/e2e/mocks/tauri-event.js'),
      '@tauri-apps/api/app': path.resolve(__dirname, 'tests/e2e/mocks/tauri-app.js'),
      '@tauri-apps/api/window': path.resolve(__dirname, 'tests/e2e/mocks/tauri-window.js'),
      '@tauri-apps/api/webview': path.resolve(__dirname, 'tests/e2e/mocks/tauri-webview.js'),
    },
  },
});
