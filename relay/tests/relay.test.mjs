// Tests for src/relay.mjs. Run with: node --test "relay/tests/*.test.mjs"
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DAY_CAP, SENDER_CAP } from '../src/caps.mjs';
import { MAX_REPORT_BYTES, REPORT_PATH, handleRequest } from '../src/relay.mjs';
import { EVENT_ID, attachmentItem, envelope, eventItem } from './report.mjs';

const KEY = '0123456789abcdef0123456789abcdef';
const RELAY = 'https://dod-studio-relay.example.workers.dev';

/** The relay's settings, with a caps object that throws `error` `failures` times, then answers `waitSeconds`. */
function environment({ waitSeconds = 0, failures = 0, error = new Error('restarted'), dsn = `https://${KEY}@o12.ingest.us.sentry.io/345` } = {}) {
  const taken = [];
  const getByName = (name) => ({
    take: async (sender, bytes) => {
      taken.push({ name, sender, bytes });
      if (taken.length <= failures) throw error;
      return waitSeconds;
    },
  });
  return { SENTRY_DSN: dsn, REPORT_CAPS: { getByName }, taken };
}

/** A stand-in for Sentry that keeps what it was sent. */
function sentry(answer = () => Response.json({ id: 'x' })) {
  const sent = [];
  const send = async (url, options) => {
    sent.push({ url, ...options });
    return answer();
  };
  return { send, sent };
}

function post(body = envelope(), headers = {}) {
  return new Request(RELAY + REPORT_PATH, {
    method: 'POST',
    headers: { 'Content-Length': String(body.byteLength), 'CF-Connecting-IP': '203.0.113.7', ...headers },
    body,
  });
}

/** Sends `request` through the relay; nothing may reach Sentry when refused. */
async function refusal(request, env = environment()) {
  const { send, sent } = sentry();
  const response = await handleRequest(request, env, send);
  assert.deepEqual(sent, []);
  return { status: response.status, retryAfter: response.headers.get('Retry-After'), ...(await response.json()) };
}

test('a report reaches Sentry unchanged, with the relay key and none of the sender headers', async () => {
  const body = envelope([eventItem(), attachmentItem()]);
  const { send, sent } = sentry();
  const env = environment();
  const headers = {
    'X-Sentry-Auth': 'Sentry sentry_key=placeholder',
    'X-Forwarded-For': '203.0.113.7',
    'User-Agent': 'dod-studio',
    Cookie: 'a=b',
  };
  const response = await handleRequest(post(body, headers), env, send);
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { id: EVENT_ID });
  assert.equal(sent.length, 1);
  assert.equal(sent[0].url, 'https://o12.ingest.us.sentry.io/api/345/envelope/');
  assert.deepEqual(new Uint8Array(sent[0].body), body);
  assert.deepEqual(sent[0].headers, {
    'Content-Type': 'application/x-sentry-envelope',
    'CF-Connecting-IP': '0.0.0.0',
    'X-Sentry-Auth': `Sentry sentry_version=7, sentry_client=dod-studio-relay/1, sentry_key=${KEY}`,
  });
  // The key must not follow a redirect, and a report must not hang for ever.
  assert.equal(sent[0].redirect, 'manual');
  assert.ok(sent[0].signal instanceof AbortSignal);
  assert.deepEqual(env.taken, [{ name: 'all', sender: '203.0.113.7', bytes: body.byteLength }]);
});

test('the status page says whether the key is set, and never the key', async () => {
  const page = async (env) => (await handleRequest(new Request(`${RELAY}/`), env)).text();
  assert.equal(await page(environment()), '{"service":"dod-studio-relay","ready":true}');
  assert.equal(await page({}), '{"service":"dod-studio-relay","ready":false}');
  assert.equal(await page(environment({ dsn: 'mistyped' })), '{"service":"dod-studio-relay","ready":false}');
});

test('without a usable key every report is refused with a time to retry', async () => {
  const { status, error, retryAfter } = await refusal(post(), environment({ dsn: 'mistyped' }));
  assert.deepEqual({ status, error, retryAfter }, { status: 503, error: 'not_set_up', retryAfter: '3600' });
});

test('other paths and methods are refused', async () => {
  assert.equal((await refusal(new Request(`${RELAY}/api/2/envelope/`, { method: 'POST' }))).status, 404);
  assert.equal((await refusal(new Request(RELAY + REPORT_PATH))).status, 405);
  assert.equal((await refusal(new Request(`${RELAY}/`, { method: 'POST' }))).status, 405);
});

test('a request from a web page is refused', async () => {
  assert.equal((await refusal(post(envelope(), { Origin: 'https://example.com' }))).status, 403);
});

test('a compressed body is refused', async () => {
  assert.equal((await refusal(post(envelope(), { 'Content-Encoding': 'gzip' }))).status, 415);
});

test('a body with no length, or one over the limit, is refused', async () => {
  const noLength = new Request(RELAY + REPORT_PATH, { method: 'POST', body: envelope() });
  assert.equal((await refusal(noLength)).status, 411);
  const declared = { 'Content-Length': String(MAX_REPORT_BYTES + 1) };
  assert.equal((await refusal(post(envelope(), declared))).status, 413);
  assert.equal((await refusal(post(envelope(), { 'Content-Length': 'ten' }))).status, 411);
  assert.equal((await refusal(post(envelope(), { 'Content-Length': '10' }))).status, 400);
});

test('a malformed report says why, and counts against its sender', async () => {
  const env = environment();
  const answer = await refusal(post(envelope([attachmentItem()])), env);
  assert.equal(answer.status, 400);
  assert.equal(answer.reason, 'no event');
  assert.equal(env.taken.length, 1);
});

test('a report over a cap is refused with the wait, and never read', async () => {
  const request = post();
  const { status, error, retryAfter } = await refusal(request, environment({ waitSeconds: 42 }));
  assert.equal(request.bodyUsed, false);
  assert.deepEqual({ status, error, retryAfter }, { status: 429, error: 'too_many_reports', retryAfter: '42' });
});

test('when the caps cannot be counted the report waits', async () => {
  const { status, error, retryAfter } = await refusal(post(), environment({ failures: 2 }));
  assert.deepEqual({ status, error, retryAfter }, { status: 503, error: 'caps_unavailable', retryAfter: '60' });
});

test('an overloaded caps object is asked once', async () => {
  const env = environment({ failures: 1, error: Object.assign(new Error('busy'), { overloaded: true }) });
  assert.equal((await refusal(post(), env)).status, 503);
  assert.equal(env.taken.length, 1);
});

test('the largest report fits its sender cap, and a sender cap fits the day three times', () => {
  assert.ok(MAX_REPORT_BYTES <= SENDER_CAP.bytes);
  assert.ok(SENDER_CAP.bytes * 3 <= DAY_CAP.bytes);
});

test('one failed count is tried again', async () => {
  const { send, sent } = sentry();
  const response = await handleRequest(post(), environment({ failures: 1 }), send);
  assert.equal(response.status, 200);
  assert.equal(sent.length, 1);
});

test("Sentry's slow-down headers reach Studio, on a success too", async () => {
  const limits = { 'X-Sentry-Rate-Limits': '60:attachment:organization', 'Retry-After': '60' };
  for (const [sentryStatus, status] of [[200, 200], [429, 429]]) {
    const { send } = sentry(() => new Response('{}', { status: sentryStatus, headers: limits }));
    const response = await handleRequest(post(), environment(), send);
    assert.equal(response.status, status);
    assert.equal(response.headers.get('X-Sentry-Rate-Limits'), limits['X-Sentry-Rate-Limits']);
    assert.equal(response.headers.get('Retry-After'), '60');
  }
});

test("Sentry's other answers give a status, never its words", async () => {
  const answers = [[413, 413, 'too_large_for_sentry'], [403, 502, 'sentry_refused'], [302, 502, 'sentry_refused']];
  for (const [sentryStatus, status, error] of answers) {
    const { send } = sentry(() => new Response(`bad key ${KEY}`, { status: sentryStatus }));
    const response = await handleRequest(post(), environment(), send);
    const words = await response.text();
    assert.equal(response.status, status);
    assert.equal(JSON.parse(words).error, error);
    assert.equal(words.includes(KEY), false);
  }
});

test('Sentry out of reach is a 502', async () => {
  const send = async () => {
    throw new TypeError('network');
  };
  const response = await handleRequest(post(), environment(), send);
  assert.equal(response.status, 502);
  assert.deepEqual(await response.json(), { error: 'sentry_unreachable' });
});
