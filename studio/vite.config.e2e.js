// Vite config used only for the Playwright frontend test harness
// (tests/e2e/). Never used by `npm run dev`/`build`/`tauri dev` — those keep
// using Vite's zero-config defaults against the real `@tauri-apps/*`
// packages. This one exists solely to redirect the Tauri IPC imports panel
// code makes to the mocks in tests/e2e/mocks/, so the same unmodified
// render_pane.js/ipc_bridge.js can run in a plain browser with no Rust
// backend. See tests/e2e/README.md.
import { defineConfig } from 'vite';
import path from 'node:path';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

// Studio's content security policy, as tauri.conf.json gives it (#2157).
const STUDIO_CSP = JSON.parse(readFileSync(path.resolve(__dirname, 'src-tauri/tauri.conf.json'), 'utf8')).app
  .security.csp;

/** Sends the real app shell (index.html) with Studio's policy, as the built
 *  app's window loads it; the specs' own harness pages keep their inline
 *  module scripts and get none. tests/e2e/fixtures.js fails a test on any
 *  refusal the browser logs. The preview server does the same for the built
 *  shell (`npm run preview:e2e`), whose bundle differs from the dev server's
 *  modules: inlined assets, the module preload, hashed paths (#2195's review). */
function studioCsp() {
  const sendPolicy = (server) => {
    server.middlewares.use((req, res, next) => {
      const { pathname } = new URL(req.url ?? '/', 'http://localhost');
      if (pathname === '/' || pathname === '/index.html') res.setHeader('Content-Security-Policy', STUDIO_CSP);
      next();
    });
  };
  return { name: 'studio-csp', configureServer: sendPolicy, configurePreviewServer: sendPolicy };
}

export default defineConfig({
  plugins: [studioCsp()],
  // The built shell for the e2e suite, kept apart from the app's own `dist`.
  build: { outDir: 'dist-e2e' },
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
