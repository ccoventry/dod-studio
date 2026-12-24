// The shape of a report: a Sentry envelope, which is one JSON header line, then
// items that are each a JSON header line and a payload.
// https://develop.sentry.dev/sdk/data-model/envelopes/

/** Sentry refuses an event above 1 MB. */
export const MAX_EVENT_BYTES = 1024 * 1024;
/** Two days of two logs, a crash dump and room for a few more. */
export const MAX_ATTACHMENTS = 10;
const MAX_HEADER_BYTES = 8 * 1024;
const NEWLINE = 10;

const EVENT_ID = /^[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}$/i;
// `dsn` and `trace` can each name a Sentry key of the sender's own, so a header
// with anything but these is refused.
const ENVELOPE_FIELDS = new Set(['event_id', 'sent_at', 'sdk']);
const ATTACHMENT_TYPES = new Set([undefined, 'event.attachment', 'event.minidump']);

/** The envelope isn't a report Studio would send. `reason` says why. */
export class BadEnvelope extends Error {
  constructor(reason) {
    super(reason);
    this.reason = reason;
  }
}

/**
 * Checks that `bytes` is one event and its attachments and nothing else, and
 * returns the event's ID. Reads the header lines only, never a payload, so a
 * large report stays inside the free plan's 10 ms of CPU. Throws BadEnvelope.
 */
export function checkEnvelope(bytes) {
  const envelope = readHeader(bytes, 0);
  for (const field of Object.keys(envelope.header)) {
    if (!ENVELOPE_FIELDS.has(field)) throw new BadEnvelope(`envelope header has "${field}"`);
  }
  const eventId = envelope.header.event_id;
  if (typeof eventId !== 'string' || !EVENT_ID.test(eventId)) throw new BadEnvelope('no event_id');

  const counts = { event: 0, attachment: 0 };
  let at = envelope.end;
  while (at < bytes.length) {
    const item = readHeader(bytes, at);
    checkItem(item.header);
    counts[item.header.type] += 1;
    // Checked here and not after the loop, so a body of tiny items ends early.
    if (counts.event > 1) throw new BadEnvelope('more than one event');
    if (counts.attachment > MAX_ATTACHMENTS) throw new BadEnvelope('too many attachments');
    at = skipPayload(bytes, item.end, item.header.length);
  }
  if (counts.event === 0) throw new BadEnvelope('no event');
  return eventId;
}

function checkItem({ type, length, attachment_type: attachmentType }) {
  if (type !== 'event' && type !== 'attachment') throw new BadEnvelope('item type not accepted');
  if (!Number.isSafeInteger(length) || length < 0) throw new BadEnvelope('item without a length');
  if (type === 'event' && length > MAX_EVENT_BYTES) throw new BadEnvelope('event too large');
  if (type === 'attachment' && !ATTACHMENT_TYPES.has(attachmentType)) {
    throw new BadEnvelope('attachment type not accepted');
  }
}

/** The JSON object on the line at `start`, and where the next line starts. */
function readHeader(bytes, start) {
  const line = bytes.subarray(start, start + MAX_HEADER_BYTES);
  const newline = line.indexOf(NEWLINE);
  if (newline < 0) throw new BadEnvelope('header line missing or too long');
  let header;
  try {
    header = JSON.parse(new TextDecoder().decode(line.subarray(0, newline)));
  } catch {
    throw new BadEnvelope('header line is not JSON');
  }
  if (header === null || typeof header !== 'object' || Array.isArray(header)) {
    throw new BadEnvelope('header line is not an object');
  }
  return { header, end: start + newline + 1 };
}

/** Where the item after a payload of `length` bytes at `start` begins. */
function skipPayload(bytes, start, length) {
  const end = start + length;
  if (end > bytes.length) throw new BadEnvelope('payload cut short');
  if (end < bytes.length && bytes[end] !== NEWLINE) throw new BadEnvelope('payload longer than its length');
  return end + 1;
}
