// Loads a page again when the machine refused the connection for one of its
// scripts (#1801, #2139).
//
// A page's modules are static imports: when one can't be fetched the browser
// runs none of them and never asks again, so main.js's boot stays 'waiting', or
// a harness never sets `__harnessReady`, until the test times out. That happens
// on the Windows CI runners: in 802 e2e shard logs of 2026-12-10 to 12-24, 20
// boots stalled, and each time one script out of about 300 had failed with
// net::ERR_CONNECTION_REFUSED while the same dev server went on answering the
// rest. Why Windows refuses that one connection is not known, and nothing in the
// app causes it. Any other failure is left for the test to meet, and so are the
// page errors of a load that is repeated. What a repeated load can't undo: with
// only a stylesheet refused, the app has run once and its localStorage stays.
// Modules a page asks for later, by `await import()`, are not watched.
import { trackRequests } from './boot_requests.js';

/** How often a page is loaded in all before a refused script is left to fail the test. */
export const MAX_LOADS = 3;

/**
 * Makes `page.goto` and `page.reload` load the page again while a script or
 * stylesheet of the load just made was refused a connection, up to `MAX_LOADS`
 * loads. `report(urls)` is called before each repeat with what was refused.
 *
 * It judges what had failed when the load returned. The default waits for the
 * page's `load` event, which comes after every static import has arrived or
 * failed; a caller that asks for less (`waitUntil: 'commit'`) is hardly covered.
 */
export function retryRefusedLoads(page, report) {
  const tracker = trackRequests(page);
  const goto = page.goto.bind(page);
  const reload = page.reload.bind(page);
  const load = async (first, options) => {
    tracker.reset();
    let response = await first();
    for (let loads = 1; loads < MAX_LOADS && tracker.refused().length; loads += 1) {
      report(tracker.refused());
      tracker.reset();
      response = await reload(options);
    }
    return response;
  };
  page.goto = (url, options) => load(() => goto(url, options), options);
  page.reload = (options) => load(() => reload(options), options);
}
