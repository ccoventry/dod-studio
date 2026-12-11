# web-analyzer

`analysis/` compiled to `wasm32-unknown-unknown`, with a static vanilla-JS
frontend (`www/`) that runs the demo parser and analytics entirely in the
browser — drop a `.dem` file in, no server-side upload. Dropping or picking
several demos at once analyses them one after another into a list: each can
be viewed, or downloaded as its own JSON file, and "Download all (JSON)" saves
one JSON array with an entry per demo (file name, size, modified time, then
the same `demo_info`/`state` the report is drawn from, or `error` for a demo
that failed to parse). Deployed to GitHub
Pages on every push to `main` (`.github/workflows/deploy_web.yml`).

The report tabs are Studio's own code, not a copy (#238): `www/main.js` imports
`studio/src/analyzer_report.js`, and `www/styles.css` imports
`studio/src/base.css` and `analyzer_report.css`. `www/` holds only what is the
site's own: the drop zone, the list of demos, the JSON export and the worker.
Vite bundles the two into `web-analyzer/dist/` (`studio/vite.config.web.js`),
which is what gets published. On purpose, the site differs from Studio's
Analyzer tab in four ways: no Kill Map tab (it needs the player's own overview
images), weapon names as the parser spells them (Studio reads them from the
game's language files), no File path row (a dropped file has no folder), and its
own "Drop a .dem file" text.

The analysis runs in a module Web Worker (`www/analyzer_worker.js`), so the
page keeps responding and shows progress while a demo is parsed; one worker,
and so one wasm instance, serves every demo. `src/heap.rs` wraps the wasm
allocator so memory grows in large steps: without it, a demo's first
analysis made thousands of small `memory.grow` calls, each slower than the
last in V8, and ran 5-80x slower than the same demo analysed again.

## Build and serve locally

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.126 --locked
    cargo build -p web-analyzer --target wasm32-unknown-unknown --release
    wasm-bindgen --target web --out-dir web-analyzer/www/pkg \
      target/wasm32-unknown-unknown/release/web_analyzer.wasm

`www/pkg/` is generated output (gitignored) — re-run `wasm-bindgen` after any
`src/lib.rs` change. Then, from `studio/` (Vite is in its `node_modules`; run
`npm install` there once):

    npm run dev:web       # the page from source, reloading on a change
    npm run build:web     # web-analyzer/dist/, as the deploy builds it
    npm run preview:web   # serves dist/ under /dod-studio/, as GitHub Pages does
    npm run test:web      # the built site on a real demo, in headless Chromium

`www/` on a plain file server doesn't work: it imports from `studio/src`, outside
its own folder. CI runs the build and `test:web` on every PR that touches the
site, the parser crates or `studio/src`, and the deploy runs them again before it
publishes. To try a change to the deploy, run `deploy_web.yml` on its branch (`gh
workflow run deploy_web.yml --ref <branch>`): it builds, tests and uploads the
site as an artifact, and only main publishes it.

The export helpers in `www/export.js` have no DOM dependency and are unit
tested under plain Node (CI's "Web analyzer and Python" job runs them):

    node --test web-analyzer/tests/export.test.mjs

The `wasm-bindgen` crate dependency and CLI version **must match exactly** —
a mismatch fails at the bindgen step. Bump both together (the pin and its
comment are in the root `Cargo.toml`, and the CLI version is also set in
`.github/actions/build-web-analyzer/action.yml`, the build CI and the deploy share).
