// Builds reports for the tests, the way Studio writes them
// (native/src/problem_report/envelope.rs) and the `sentry` crate does
// (sentry-types 0.49.6, `Envelope::to_writer`).

export const EVENT_ID = '9ec79c33-ec99-42ab-8353-589fcb2e04dc';

const encoder = new TextEncoder();

/** An event item. `header` replaces or adds header fields. */
export function eventItem(payload = '{"message":"The game closed"}', header = {}) {
  return { header: { type: 'event', length: encoder.encode(payload).length, ...header }, payload };
}

/** An attachment item, as the crate writes one. */
export function attachmentItem(payload = 'log line\n', header = {}) {
  return {
    header: {
      type: 'attachment',
      length: encoder.encode(payload).length,
      filename: 'activity_20261224.md',
      attachment_type: 'event.attachment',
      content_type: 'application/octet-stream',
      ...header,
    },
    payload,
  };
}

/** The envelope's bytes: its header line, then each item and a newline. */
export function envelope(items = [eventItem()], header = { event_id: EVENT_ID }) {
  const parts = items.map((item) => `${JSON.stringify(item.header)}\n${item.payload}\n`);
  return encoder.encode(`${JSON.stringify(header)}\n${parts.join('')}`);
}
