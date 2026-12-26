// What a page asked its dev server for, kept for the page's whole life so a
// stalled boot can say which request got no answer (#1801). The auto fixture in
// fixtures.js starts it before `goto`; `waitForBoot` starts it late on a page
// that did not (then it only sees what comes after). `retryRefusedLoads`
// (refused_loads.js) reads it too.

const trackers = new WeakMap();

// What Chromium reports when the machine refuses the connection for a request:
// the dev server never saw it.
const CONNECTION_REFUSED = 'net::ERR_CONNECTION_REFUSED';

/** Starts watching `page`'s requests, once, and returns the tracker. */
export function trackRequests(page) {
  const existing = trackers.get(page);
  if (existing) return existing;
  // Keyed by the request itself: a reload asks for the same URL again, and a
  // URL key would let the old request's end erase the new one's entry.
  const unanswered = new Set();
  const state = { failed: [], refused: [], scriptsDone: 0 };
  page.on('request', (request) => unanswered.add(request));
  page.on('requestfinished', (request) => {
    unanswered.delete(request);
    if (/\.js(\?|$)/.test(request.url())) state.scriptsDone += 1;
  });
  page.on('requestfailed', (request) => {
    unanswered.delete(request);
    const error = request.failure()?.errorText;
    state.failed.push(`${request.url()} (${error})`);
    if (error === CONNECTION_REFUSED && ['script', 'stylesheet'].includes(request.resourceType())) state.refused.push(request.url());
  });
  const tracker = {
    /** URLs asked for and not answered yet. */
    unanswered: () => [...unanswered].map((request) => request.url()),
    failed: () => [...state.failed],
    /** URLs of the page's own files (scripts, styles) whose connection was refused. */
    refused: () => [...state.refused],
    /** Scripts that arrived since the last `reset`, every request Playwright saw; the page's own count reads its resource-timing buffer, which a page can fill or clear. */
    scripts: () => state.scriptsDone,
    /** Forgets everything: called when the page is reloaded, so the new load is read on its own. */
    reset() {
      unanswered.clear();
      state.failed = [];
      state.refused = [];
      state.scriptsDone = 0;
    },
  };
  trackers.set(page, tracker);
  return tracker;
}
