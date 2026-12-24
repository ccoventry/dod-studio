// Tests for src/caps.mjs. Run with: node --test "relay/tests/*.test.mjs"
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  BYTES_PER_DAY,
  REPORTS_PER_DAY,
  REPORTS_PER_SENDER,
  SENDER_WINDOW_MS,
  SenderWindow,
  addToDay,
  senderKey,
} from '../src/caps.mjs';

const NOON = Date.UTC(2026, 11, 24, 12);
const HALF_DAY_SECONDS = 12 * 60 * 60;

test('an IPv4 address is its own sender', () => {
  assert.equal(senderKey('203.0.113.7'), '203.0.113.7');
});

test('IPv6 addresses in one /64 are one sender, however they are written', () => {
  const home = senderKey('2001:db8:0:12:aaaa:bbbb:cccc:dddd');
  assert.equal(home, '2001:db8:0:12');
  assert.equal(senderKey('2001:0db8:0:12::1'), home);
  assert.notEqual(senderKey('2001:db8:0:13::1'), home);
  assert.equal(senderKey('2001:db8::1'), '2001:db8:0:0');
  assert.equal(senderKey('::1'), '0:0:0:0');
});

test('requests with no address share one count', () => {
  assert.equal(senderKey(null), 'unknown');
});

test('a sender over the cap waits for the next minute, and others do not', () => {
  const window = new SenderWindow();
  for (let i = 0; i < REPORTS_PER_SENDER; i += 1) assert.equal(window.take('a', NOON), 0);
  assert.equal(window.take('a', NOON + 20_000), 40);
  assert.equal(window.take('b', NOON + 20_000), 0);
  assert.equal(window.take('a', NOON + SENDER_WINDOW_MS), 0);
});

test('the first report of a day starts its total', () => {
  const day = Math.floor(NOON / 86_400_000);
  assert.deepEqual(addToDay(undefined, 10, NOON), { total: { day, reports: 1, bytes: 10 }, waitSeconds: 0 });
  const yesterday = { day: day - 1, reports: REPORTS_PER_DAY, bytes: BYTES_PER_DAY };
  assert.deepEqual(addToDay(yesterday, 10, NOON), { total: { day, reports: 1, bytes: 10 }, waitSeconds: 0 });
});

test('a full day waits until midnight UTC and keeps its total', () => {
  const day = Math.floor(NOON / 86_400_000);
  const manyReports = { day, reports: REPORTS_PER_DAY, bytes: 0 };
  assert.deepEqual(addToDay(manyReports, 1, NOON), { total: manyReports, waitSeconds: HALF_DAY_SECONDS });
  const manyBytes = { day, reports: 1, bytes: BYTES_PER_DAY - 10 };
  assert.equal(addToDay(manyBytes, 10, NOON).waitSeconds, 0);
  assert.deepEqual(addToDay(manyBytes, 11, NOON), { total: manyBytes, waitSeconds: HALF_DAY_SECONDS });
});
