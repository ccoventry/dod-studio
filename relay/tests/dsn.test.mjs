// Tests for src/dsn.mjs. Run with: node --test "relay/tests/*.test.mjs"
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseDsn } from '../src/dsn.mjs';

const KEY = '0123456789abcdef0123456789abcdef';

test('a DSN gives its key and the report address on its own host', () => {
  assert.deepEqual(parseDsn(`https://${KEY}@o12.ingest.us.sentry.io/345`), {
    key: KEY,
    envelopeUrl: 'https://o12.ingest.us.sentry.io/api/345/envelope/',
  });
});

test('spaces and a line break around a pasted DSN are ignored', () => {
  assert.equal(parseDsn(` https://${KEY}@o12.ingest.sentry.io/345\n`)?.key, KEY);
});

test('anything but a sentry.io DSN is refused', () => {
  const refused = [
    undefined,
    '',
    'not a DSN',
    KEY,
    `http://${KEY}@o12.ingest.sentry.io/345`,
    `https://${KEY}@o12.ingest.sentry.io/`,
    `https://${KEY}@o12.ingest.sentry.io/project`,
    'https://o12.ingest.sentry.io/345',
    'https://short@o12.ingest.sentry.io/345',
    `https://${KEY}@sentry.io.example.com/345`,
    `https://${KEY}@notsentry.io/345`,
  ];
  for (const text of refused) assert.equal(parseDsn(text), null, String(text));
});
