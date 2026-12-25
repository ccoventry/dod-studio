// Tests for src/envelope.mjs. Run with: node --test "relay/tests/*.test.mjs"
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  BadEnvelope,
  MAX_ATTACHMENTS,
  MAX_CLIENT_REPORT_BYTES,
  MAX_EVENT_BYTES,
  checkEnvelope,
} from '../src/envelope.mjs';
import { EVENT_ID, attachmentItem, envelope, eventItem } from './report.mjs';

const text = (value) => new TextEncoder().encode(value);
const refuses = (bytes, reason) =>
  assert.throws(() => checkEnvelope(bytes), (error) => error instanceof BadEnvelope && reason.test(error.reason));

test('an event with logs and a crash dump gives its event ID', () => {
  const dump = attachmentItem('MDMP\u0000\n\n{"type":"session"}\n', { attachment_type: 'event.minidump' });
  assert.equal(checkEnvelope(envelope([eventItem(), attachmentItem(), dump])), EVENT_ID);
});

test('an event ID without hyphens and a last item without its newline are accepted', () => {
  const id = EVENT_ID.replaceAll('-', '');
  const bytes = envelope([eventItem()], { event_id: id, sent_at: '2026-12-24T22:00:00Z', sdk: { name: 'sentry.rust' } });
  assert.equal(checkEnvelope(bytes.subarray(0, -1)), id);
});

test('an empty attachment is accepted', () => {
  assert.equal(checkEnvelope(envelope([eventItem(), attachmentItem('')])), EVENT_ID);
});

test('a header that could name another Sentry key is refused', () => {
  refuses(envelope([eventItem()], { event_id: EVENT_ID, dsn: 'https://a@b.sentry.io/1' }), /"dsn"/);
  refuses(envelope([eventItem()], { event_id: EVENT_ID, trace: { public_key: 'a' } }), /"trace"/);
});

test('a missing or malformed event ID is refused', () => {
  refuses(envelope([eventItem()], {}), /no event_id/);
  refuses(envelope([eventItem()], { event_id: 7 }), /no event_id/);
  refuses(envelope([eventItem()], { event_id: `${EVENT_ID}0` }), /no event_id/);
});

test('exactly one event is needed', () => {
  refuses(envelope([]), /no event/);
  refuses(envelope([attachmentItem()]), /no event/);
  refuses(envelope([eventItem(), eventItem()]), /more than 1 event/);
});

test('attachments stop at the limit', () => {
  const attachments = (count) => Array.from({ length: count }, () => attachmentItem());
  assert.equal(checkEnvelope(envelope([eventItem(), ...attachments(MAX_ATTACHMENTS)])), EVENT_ID);
  refuses(envelope([eventItem(), ...attachments(MAX_ATTACHMENTS + 1)]), /more than 10 attachment/);
});

test('an event stops at the size Sentry takes', () => {
  assert.equal(checkEnvelope(envelope([eventItem('x'.repeat(MAX_EVENT_BYTES))])), EVENT_ID);
  refuses(envelope([eventItem('x'.repeat(MAX_EVENT_BYTES + 1))]), /event too large/);
});

test("the crate's note of lost reports is accepted beside an event, once and small", () => {
  const note = (size = 2) => eventItem('x'.repeat(size), { type: 'client_report' });
  assert.equal(checkEnvelope(envelope([eventItem(), attachmentItem(), note()])), EVENT_ID);
  refuses(envelope([eventItem(), note(), note()]), /more than 1 client_report/);
  refuses(envelope([eventItem(), note(MAX_CLIENT_REPORT_BYTES + 1)]), /client_report too large/);
  refuses(envelope([note()]), /no event/);
});

test('items Studio never sends are refused', () => {
  for (const type of ['transaction', 'session', 'constructor', undefined]) {
    refuses(envelope([eventItem(), eventItem('{}', { type })]), /item type/);
  }
  refuses(envelope([eventItem(), attachmentItem('x', { attachment_type: 'event.view_hierarchy' })]), /attachment type/);
});

test('a length that does not match its payload is refused', () => {
  for (const length of [undefined, -1, 1.5, '3']) refuses(envelope([eventItem('{}', { length })]), /without a length/);
  refuses(envelope([eventItem('{}', { length: 900 })]), /cut short/);
  refuses(envelope([eventItem('{"a":1}', { length: 2 })]), /longer than its length/);
});

test('bytes that are not an envelope are refused', () => {
  refuses(text(''), /header line missing/);
  refuses(text('{"event_id":'), /header line missing/);
  refuses(text(`${' '.repeat(9000)}\n`), /header line missing or too long/);
  refuses(text('hello\n'), /not JSON/);
  refuses(text('[]\n'), /not an object/);
  refuses(text('null\n'), /not an object/);
});
