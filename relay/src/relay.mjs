// What the relay does with a request: check a report, count it, and pass it to
// Sentry with the key that only the relay has.

import { BadEnvelope, checkEnvelope } from './envelope.mjs';
import { parseDsn } from './dsn.mjs';
import { senderKey } from './caps.mjs';

/**
 * Where Studio posts: the path Sentry's own libraries use for the DSN
 * `https://<any key>@<relay address>/1`. The 1 stands in for Sentry's project
 * number, which only the relay knows.
 */
export const REPORT_PATH = '/api/1/envelope/';

/**
 * Room for a crash dump and every log compressed (four at most, cut to 8 MB
 * each). Well under Sentry's 40 MB because the relay holds the report in memory
 * (128 MB, shared by the requests running at once). No higher than SENDER_CAP's
 * bytes, or a report between the two would be told to wait for ever.
 */
export const MAX_REPORT_BYTES = 10 * 1024 * 1024;

const SENTRY_CLIENT = 'dod-studio-relay/1';
const SENTRY_TIMEOUT_MS = 60 * 1000;
const RETRY_WHEN_NOT_SET_UP_SECONDS = 3600;
const RETRY_WHEN_NOT_COUNTED_SECONDS = 60;
const COUNT_ATTEMPTS = 2;
/** Stands in for the sender's address, which Cloudflare might otherwise add. */
const NO_ADDRESS = '0.0.0.0';
/** How Sentry tells a sender to slow down. */
const RATE_LIMIT_HEADERS = ['Retry-After', 'X-Sentry-Rate-Limits'];

/**
 * Answers one request. `env` has the SENTRY_DSN secret and the REPORT_CAPS
 * Durable Object; `sendToSentry` is `fetch`, or a stand-in in tests.
 */
export async function handleRequest(request, env, sendToSentry = fetch) {
  const { pathname } = new URL(request.url);
  const sentry = parseDsn(env.SENTRY_DSN);
  if (pathname === '/') return statusPage(request, sentry !== null);
  if (pathname !== REPORT_PATH) return refuse(404, 'not_found');
  if (request.method !== 'POST') return refuse(405, 'post_only', { Allow: 'POST' });
  if (!sentry) return refuse(503, 'not_set_up', retryAfter(RETRY_WHEN_NOT_SET_UP_SECONDS));

  const wrongHeader = checkHeaders(request.headers);
  if (wrongHeader) return wrongHeader;
  // Counted before it is read, so a sender over a cap costs no memory.
  const declared = Number(request.headers.get('Content-Length'));
  const overCap = await takeFromCaps(request, env, declared);
  if (overCap) return overCap;
  const body = await request.arrayBuffer();
  if (body.byteLength !== declared) return refuse(400, 'wrong_length');

  let eventId;
  try {
    eventId = checkEnvelope(new Uint8Array(body));
  } catch (error) {
    if (error instanceof BadEnvelope) return refuse(400, 'bad_report', {}, { reason: error.reason });
    throw error;
  }
  return forward(body, eventId, sentry, sendToSentry);
}

/** Lets a browser on a phone show whether the relay is up and has its key. */
function statusPage(request, ready) {
  if (request.method !== 'GET') return refuse(405, 'get_only', { Allow: 'GET' });
  return json(200, { service: 'dod-studio-relay', ready });
}

/** Refuses what can be refused before reading the body, or returns null. */
function checkHeaders(headers) {
  // Browsers add Origin to every POST and Studio's Rust side never does, so no
  // web page can send junk from its visitors' addresses.
  if (headers.has('Origin')) return refuse(403, 'not_from_browsers');
  // The checks read the envelope as it is.
  if (headers.has('Content-Encoding')) return refuse(415, 'no_content_encoding');
  const length = headers.get('Content-Length');
  if (!/^\d+$/.test(length ?? '')) return refuse(411, 'length_required');
  if (Number(length) > MAX_REPORT_BYTES) return refuse(413, 'too_large');
  return null;
}

/** Counts the report. Returns the refusal when it is over a cap, else null. */
async function takeFromCaps(request, env, bytes) {
  const sender = senderKey(request.headers.get('CF-Connecting-IP'));
  for (let attempt = 1; attempt <= COUNT_ATTEMPTS; attempt += 1) {
    try {
      // One object for every sender, so the day's total is one count.
      const waitSeconds = await env.REPORT_CAPS.getByName('all').take(sender, bytes);
      return waitSeconds > 0 ? refuse(429, 'too_many_reports', retryAfter(waitSeconds)) : null;
    } catch (error) {
      // Cloudflare restarts these objects now and then, and a second call finds
      // the new one, so one failure means nothing yet. An overloaded one is the
      // same object still, and a second call only adds to its queue.
      if (error?.overloaded) break;
    }
  }
  // Without a count nothing would protect the quota, so the report waits.
  return refuse(503, 'caps_unavailable', retryAfter(RETRY_WHEN_NOT_COUNTED_SECONDS));
}

/**
 * Sends the report to Sentry. Only the body goes on: none of the sender's
 * headers do, their address included. Redirects are not followed, since the key
 * would go with them.
 */
async function forward(body, eventId, sentry, sendToSentry) {
  let answer;
  try {
    answer = await sendToSentry(sentry.envelopeUrl, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/x-sentry-envelope',
        'CF-Connecting-IP': NO_ADDRESS,
        'X-Sentry-Auth': `Sentry sentry_version=7, sentry_client=${SENTRY_CLIENT}, sentry_key=${sentry.key}`,
      },
      body,
      redirect: 'manual',
      signal: AbortSignal.timeout(SENTRY_TIMEOUT_MS),
    });
  } catch {
    return refuse(502, 'sentry_unreachable');
  }
  await answer.body?.cancel();
  const limits = rateLimitHeaders(answer.headers);
  if (answer.ok) return json(200, { id: eventId }, limits);
  if (answer.status === 429) return refuse(429, 'sentry_rate_limit', limits);
  if (answer.status === 413) return refuse(413, 'too_large_for_sentry');
  // The status and no more: Sentry's own words could name the key.
  return refuse(502, 'sentry_refused', {}, { sentry_status: answer.status });
}

function rateLimitHeaders(headers) {
  const present = RATE_LIMIT_HEADERS.filter((name) => headers.has(name));
  return Object.fromEntries(present.map((name) => [name, headers.get(name)]));
}

function retryAfter(seconds) {
  return { 'Retry-After': String(seconds) };
}

/** An error answer: `error` is a fixed word Studio can act on. */
function refuse(status, error, headers = {}, details = {}) {
  return json(status, { error, ...details }, headers);
}

function json(status, value, headers = {}) {
  return Response.json(value, { status, headers: { 'Cache-Control': 'no-store', ...headers } });
}
