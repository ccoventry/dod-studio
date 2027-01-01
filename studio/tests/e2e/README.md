# Frontend e2e tests

Playwright, run in headless Chromium against minimal test harnesses — not the
real app shell. Each `*.spec.js` loads its own `*.html` harness, usually the
one of the same name beside it (`render-studio.html`, `setup.html`, ...).
The exceptions load the real `index.html` and `main.js`: `app-boot.spec.js`
checks main.js's startup wiring (#683), and a few others (`grep -l
"goto('/index.html')" *.spec.js`) test layout and wiring that only exist in the
real shell. Every one of them calls `waitForBoot(page)` from `fixtures.js` right
after its `goto`, or it acts before the boot has wired the page (#1523); `src/e2e_boot_wait.test.js` fails a spec that loads
`index.html` and leaves it out (a test that must not wait says why in a
`no-waitForBoot:` comment, #1625).
Tauri's IPC (`invoke`/`listen`) is mocked (`mocks/`, wired in via
`../vite.config.e2e.js`), so the pane modules under test and `ipc_bridge.js`
run completely unmodified with no Rust backend at all. Pure-logic unit tests
are separate: `npm run test:unit` (vitest, `src/*.test.js`).

## Run it

```
npm run test:e2e
```

Playwright starts `npm run dev:e2e` (Vite on port 5183, using
`vite.config.e2e.js`'s IPC aliasing) itself and tears it down after.

CI deals the tests out one by one to five jobs (`.github/scripts/e2e_shard.py`, whose first lines hold the
commands that rerun one job's share). So:
- **Each test runs alone.** No `describe.serial`, `beforeAll` or `afterAll`: the tests of one file run in
  different jobs (`src/e2e_tests_stand_alone.test.js` checks it).
- **A title can't hold a `›`, or start or end with a space.** Playwright couldn't find that test by its title,
  and CI fails with its name.

## Page errors fail the test

Specs import `test`/`expect` from `./fixtures.js`, not `@playwright/test`. Its
auto fixture fails any test whose page throws or leaves a promise rejection
unhandled, except what `ALLOWED_PAGE_ERRORS` lists (each entry says why).
The IPC mock answers an unstubbed command with `undefined`; `DEFAULT_HANDLERS`
in `mocks/tauri-core.js` gives the boot-time commands an empty answer instead.
The e2e server (`vite.config.e2e.js`) sends the real app shell (`index.html`)
with the content security policy from `src-tauri/tauri.conf.json`, and the same
fixtures fail a test in which the browser refuses anything under it (#2157);
the harness pages keep their inline module scripts and get no policy.
`csp-refusal.spec.js` shows the fixture catches a refusal, and
`built-shell.spec.js` boots the bundle `vite build` makes, served by
`npm run preview:e2e` on port 5184 under the same policy, since the bundle
differs from the dev server's modules (inlined assets, module preload, hashed
paths).
A test that boots `index.html` and is not about the first-run Setup window
saves `setup_dismissed: true`, or that window covers the page.

## A script refused a connection

On the Windows CI runners the connection for one of a page's scripts is refused
now and then, and a page missing one module never starts. The shared fixture
makes `page.goto` and `page.reload` load the page again when that happens, and
says so in the log (`refused_loads.js`, #1801). A test that fails also logs which
of its page's requests failed or got no answer.

## A menu that closes on a scroll

The app's ⋯ and right-click menus close when the page scrolls. Playwright's own
`click()` scrolls once more when something covers the button, a message at the
bottom of the window for example, and the page can hear of that scroll after the
press. Open a menu in a list with `pressMenuButton` (`menu_press.js`), which
leaves no scroll to come.

## What this covers

Frontend/DOM behavior only: does the right HTML render for a given
`RenderJobView[]` snapshot, does clicking a button call the right IPC command
with the right arguments, does a row survive an unrelated update instead of
being torn down and rebuilt. This is specifically the class of bug that
motivated adding this suite — issue #80 (rapid Cancel clicks getting eaten
during an active render) was a pure DOM-identity bug that unit tests couldn't
have caught and that was previously only verifiable by clicking through the
real app.

## What this does NOT cover

- Real Rust command execution, real `run_render_job`/scanner behavior — that's
  `cargo test -p native` (see `native/src/hlcr/*.rs`'s own test modules).
- The real native window, real file dialogs, real filesystem access.
- Any pane without a harness here — each harness only wires up what its
  module touches.

For that level of coverage, the fallback is still a real
`npm run tauri dev` session and manual clicking, or investing further in a
`tauri-driver`/WebDriver setup (a real end-to-end route, deliberately not
what this is — see the PR that introduced this suite for the tradeoff).

## Adding a fixture the harness doesn't have yet

Each harness carries only the DOM elements its module queries. If a change
starts querying a new element id, add it to that module's harness too —
for example `grep "querySelector('#" src/render_pane.js` finds the full current
list for `render-studio.html`.
