// Builds the web analyzer (web-analyzer/www) into web-analyzer/dist, the folder
// deploy_web.yml publishes. The page imports Studio's own report modules and
// stylesheets from src/ (#238), which a plain file server can't reach outside
// www/, so Vite bundles them in. It sits here because Studio's node_modules has
// Vite. Needs www/pkg first (wasm-bindgen; web-analyzer/README.md): without it
// the build stops on the missing import.
import { defineConfig } from 'vite';
import { fileURLToPath } from 'node:url';

const fromHere = (relative) => fileURLToPath(new URL(relative, import.meta.url));

export default defineConfig({
  root: fromHere('../web-analyzer/www'),
  // GitHub Pages serves the site from /dod-studio/, so every URL is relative.
  base: './',
  publicDir: false,
  // The default, with no package.json beside the page, is a .vite folder in www/.
  cacheDir: fromHere('./node_modules/.vite-web'),
  build: {
    outDir: fromHere('../web-analyzer/dist'),
    // Emptied first, so a file from an earlier build is never published.
    emptyOutDir: true,
  },
  // The worker imports the wasm bindings, so it has to stay a module.
  worker: { format: 'es' },
  // The dev server: www/ imports from studio/src.
  server: { fs: { allow: [fromHere('../web-analyzer/www'), fromHere('./src')] } },
});
