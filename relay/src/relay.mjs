// What the relay does with a request: check a report, count it, and pass it to
// Sentry with the key that only the relay has.

import { BadEnvelope, checkEnvelope } from './envelope.mjs';
import { parseDsn } from './dsn.mjs';
import { senderKey } from './caps.mjs';

/**
 * Where Studio's `sentry` crate posts when its DSN is
 * `https://<any key>@<relay address>/1`. The 1 stands in for Sentry's project
 * number, which only the relay knows.
 */
export const REPORT_PATH = '/api/1/envelope/';

/**
 * Studio's logs are cut to 8 MB each and compress about tenfold; Sentry takes
 * 40 MB. Kept lower than that because the relay holds the report in memory
 * (128 MB, shared by the requests running at once).
 */
export const MAX_REPORT_BYTES = 20 * 1024 * 1024;

const SENTRY_CLIENT = 'dod-studio-relay/1';
const SENTRY_TIMEOUT_MS = 60 * 1000;
const RETRY_WHEN_NOT_READY_SECONDS = 3600;
/** How Sentry tells the `sentry` crate to slow down. */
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
  if (!sentry) return refuse(503, 'not_set_up', retryAfter(RETRY_WHEN_NOT_READY_SECONDS));

  const wrongHeader = checkHeaders(request.headers);
  if (wrongHeader) return wrongHeader;
  const body = await request.arrayBuffer();
  if (body.byteLength > MAX_REPORT_BYTES) return refuse(413, 'too_large');

  let eventId;
  try {
    eventId = checkEnvelope(new Uint8Array(body));
  } catch (error) {
    if (error instanceof BadEnvelope) return refuse(400, 'bad_report', {}, { reason: error.reason });
    throw error;
  }

  const overCap = await takeFromCaps(request, env, body.byteLength);
  if (overCap) return overCap;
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
  const declared = headers.get('Content-Length');
  if (declared === null) return refuse(411, 'length_required');
  if (Number(declared) > MAX_REPORT_BYTES) return refuse(413, 'too_large');
  return null;
}

/** Counts the report. Returns the refusal when it is over a cap, else null. */
async function takeFromCaps(request, env, bytes) {
  const sender = senderKey(request.headers.get('CF-Connecting-IP'));
  let waitSeconds;
  try {
    // One object for every sender, so the day's total is one count.
    waitSeconds = await env.REPORT_CAPS.getByName('all').take(sender, bytes);
  } catch {
    // Without a count nothing would protect the quota, so the report waits.
    return refuse(503, 'caps_unavailable', retryAfter(RETRY_WHEN_NOT_READY_SECONDS));
  }
  return waitSeconds > 0 ? refuse(429, 'too_many_reports', retryAfter(waitSeconds)) : null;
}

/**
 * Sends the report to Sentry. Only the body goes on: none of the sender's
 * headers do, their address included.
 */
async function forward(body, eventId, sentry, sendToSentry) {
  let answer;
  try {
    answer = await sendToSentry(sentry.envelopeUrl, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/x-sentry-envelope',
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
