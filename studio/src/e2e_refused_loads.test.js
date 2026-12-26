import { EventEmitter } from 'node:events';
import { describe, it, expect, vi } from 'vitest';
import { MAX_LOADS, retryRefusedLoads } from '../tests/e2e/refused_loads.js';

const REFUSED = 'net::ERR_CONNECTION_REFUSED';

/** A request of a page, failed with `error`, or answered when there is none. */
const request = (url, { type = 'script', error = null } = {}) => ({
  url: () => url,
  resourceType: () => type,
  failure: () => (error ? { errorText: error } : null),
});

/**
 * A stand-in for Playwright's page: load `n` (counted from 1) makes the
 * requests `requestsOf(n)`, then returns `load n`. `calls` lists the loads.
 */
function fakePage(requestsOf) {
  const page = new EventEmitter();
  page.calls = [];
  const load = (name) => async (...args) => {
    page.calls.push([name, ...args]);
    for (const made of requestsOf(page.calls.length)) {
      page.emit('request', made);
      page.emit(made.failure() ? 'requestfailed' : 'requestfinished', made);
    }
    return `load ${page.calls.length}`;
  };
  page.goto = load('goto');
  page.reload = load('reload');
  return page;
}

describe('retryRefusedLoads', () => {
  it('loads a page once when its scripts arrive', async () => {
    const page = fakePage(() => [request('/a.js'), request('/b.js')]);
    const report = vi.fn();
    retryRefusedLoads(page, report);
    expect(await page.goto('/page.html')).toBe('load 1');
    expect(page.calls).toEqual([['goto', '/page.html', undefined]]);
    expect(report).not.toHaveBeenCalled();
  });

  it('loads it again with the same options when one was refused a connection, and says which', async () => {
    const page = fakePage((n) => [request('/a.js'), request('/b.js', { error: n === 1 ? REFUSED : null })]);
    const report = vi.fn();
    retryRefusedLoads(page, report);
    const options = { timeout: 5000 };
    expect(await page.goto('/page.html', options)).toBe('load 2');
    expect(page.calls).toEqual([['goto', '/page.html', options], ['reload', options]]);
    expect(report.mock.calls).toEqual([[['/b.js']]]);
  });

  it('covers a reload the test asks for, and a stylesheet', async () => {
    const page = fakePage((n) => (n === 2 ? [request('/a.css', { type: 'stylesheet', error: REFUSED })] : []));
    retryRefusedLoads(page, () => {});
    await page.goto('/page.html');
    expect(await page.reload()).toBe('load 3');
  });

  it('stops after MAX_LOADS loads', async () => {
    const page = fakePage(() => [request('/a.js', { error: REFUSED })]);
    const report = vi.fn();
    retryRefusedLoads(page, report);
    await page.goto('/page.html');
    expect(page.calls).toHaveLength(MAX_LOADS);
    expect(report).toHaveBeenCalledTimes(MAX_LOADS - 1);
  });

  it('leaves every other failure to the test', async () => {
    const page = fakePage(() => [
      request('/a.js', { error: 'net::ERR_ABORTED' }),
      request('/api', { type: 'fetch', error: REFUSED }),
    ]);
    retryRefusedLoads(page, () => {});
    await page.goto('/page.html');
    expect(page.calls).toHaveLength(1);
  });

  it('forgets a script refused before the load', async () => {
    const page = fakePage(() => []);
    retryRefusedLoads(page, () => {});
    page.emit('requestfailed', request('/late.js', { error: REFUSED }));
    await page.goto('/page.html');
    expect(page.calls).toHaveLength(1);
  });
});
