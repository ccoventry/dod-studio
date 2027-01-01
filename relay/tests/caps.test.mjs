// Tests for src/caps.mjs. Run with: node --test "relay/tests/*.test.mjs"
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DAY_CAP, ReportCounter, SENDER_CAP, SENDER_WINDOW_MS, addToDay, senderKey } from '../src/caps.mjs';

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

/** A counter on a stand-in for a Durable Object's storage, with its timers held. */
function counter(storage = new Map()) {
  const timers = [];
  const stub = { get: async (key) => storage.get(key), put: async (key, value) => storage.set(key, value) };
  return { counter: new ReportCounter(stub, (run, ms) => timers.push({ run, ms })), timers, storage };
}

test('a sender over the report cap waits for the window to end, and others do not', async () => {
  const { counter: caps } = counter();
  for (let i = 0; i < SENDER_CAP.reports; i += 1) assert.equal(await caps.take('a', 1, NOON), 0);
  assert.equal(await caps.take('a', 1, NOON + 20_000), SENDER_WINDOW_MS / 1000 - 20);
  assert.equal(await caps.take('b', 1, NOON + 20_000), 0);
  assert.equal(await caps.take('a', 1, NOON + SENDER_WINDOW_MS), 0);
});

test('a sender over the byte cap waits, so nobody fills the day at once', async () => {
  const { counter: caps } = counter();
  assert.equal(await caps.take('a', SENDER_CAP.bytes, NOON), 0);
  assert.equal(await caps.take('a', 1, NOON), SENDER_WINDOW_MS / 1000);
  assert.ok(SENDER_CAP.bytes < DAY_CAP.bytes);
});

test('each window has one timer, which keeps the counts in memory and then forgets the senders', async () => {
  const { counter: caps, timers } = counter();
  for (let i = 0; i < SENDER_CAP.reports; i += 1) await caps.take('a', 1, NOON);
  assert.deepEqual(timers.map(({ ms }) => ms), [SENDER_WINDOW_MS]);
  timers[0].run();
  assert.equal(await caps.take('a', 1, NOON + 1), 0);
});

test("the day's total outlives the object, and holds no address", async () => {
  const { counter: first, storage } = counter();
  await first.take('203.0.113.7', DAY_CAP.bytes / 3, NOON);
  await first.take('203.0.113.8', DAY_CAP.bytes / 3, NOON);
  assert.equal(JSON.stringify([...storage]).includes('203.0.113'), false);
  const { counter: restarted } = counter(storage);
  assert.equal(await restarted.take('c', DAY_CAP.bytes / 3, NOON), 0);
  assert.equal(await restarted.take('d', 1, NOON), HALF_DAY_SECONDS);
});

test("31 days of the daily cap fit Sentry's free month", () => {
  assert.ok(DAY_CAP.reports * 31 <= 5000);
  assert.ok(DAY_CAP.bytes * 31 <= 1_000_000_000);
});

test('the first report of a day starts its total', () => {
  const day = Math.floor(NOON / 86_400_000);
  assert.deepEqual(addToDay(undefined, 10, NOON), { total: { day, reports: 1, bytes: 10 }, waitSeconds: 0 });
  const yesterday = { day: day - 1, reports: DAY_CAP.reports, bytes: DAY_CAP.bytes };
  assert.deepEqual(addToDay(yesterday, 10, NOON), { total: { day, reports: 1, bytes: 10 }, waitSeconds: 0 });
});

test('a full day waits until midnight UTC and keeps its total', () => {
  const day = Math.floor(NOON / 86_400_000);
  const manyReports = { day, reports: DAY_CAP.reports, bytes: 0 };
  assert.deepEqual(addToDay(manyReports, 1, NOON), { total: manyReports, waitSeconds: HALF_DAY_SECONDS });
  const manyBytes = { day, reports: 1, bytes: DAY_CAP.bytes - 10 };
  assert.equal(addToDay(manyBytes, 10, NOON).waitSeconds, 0);
  assert.deepEqual(addToDay(manyBytes, 11, NOON), { total: manyBytes, waitSeconds: HALF_DAY_SECONDS });
});
