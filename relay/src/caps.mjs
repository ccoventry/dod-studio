// How many reports the relay lets through: a cap on each sender, and one on
// everyone together, which is what protects Sentry's monthly quota (Sentry's
// own per-key limits need a paid plan).

export const REPORTS_PER_SENDER = 5;
export const SENDER_WINDOW_MS = 60 * 1000;
/** Sentry's free plan takes 5,000 errors and 1 GB of attachments a month. */
export const REPORTS_PER_DAY = 100;
export const BYTES_PER_DAY = 100 * 1024 * 1024;

const DAY_MS = 24 * 60 * 60 * 1000;
const IPV6_NETWORK_GROUPS = 4;

/**
 * What counts as one sender: an IPv4 address, or an IPv6 address's /64, since
 * one home has a whole /64 to pick addresses from. Requests with no address
 * share one count.
 */
export function senderKey(address) {
  if (!address) return 'unknown';
  if (!address.includes(':')) return address;
  const [head, tail] = address.split('::');
  const headGroups = head ? head.split(':') : [];
  const tailGroups = tail ? tail.split(':') : [];
  const missing = tail === undefined ? 0 : 8 - headGroups.length - tailGroups.length;
  const groups = [...headGroups, ...Array(Math.max(missing, 0)).fill('0'), ...tailGroups];
  return groups
    .slice(0, IPV6_NETWORK_GROUPS)
    .map((group) => Number.parseInt(group, 16).toString(16))
    .join(':');
}

/** Counts each sender's reports in the current minute, in memory only. */
export class SenderWindow {
  #counts = new Map();
  #startedAt = 0;

  /** Counts one report. Returns 0 when it may go, else the seconds to wait. */
  take(sender, now) {
    if (now - this.#startedAt >= SENDER_WINDOW_MS) {
      this.#counts.clear();
      this.#startedAt = now;
    }
    const count = this.#counts.get(sender) ?? 0;
    if (count >= REPORTS_PER_SENDER) return secondsUntil(this.#startedAt + SENDER_WINDOW_MS, now);
    this.#counts.set(sender, count + 1);
    return 0;
  }
}

/**
 * Adds a report of `bytes` to `total`, the day's `{ day, reports, bytes }`
 * (undefined when nothing was counted yet). Days are UTC. Returns the new total
 * and 0, or the old one and the seconds until the next day when it doesn't fit.
 */
export function addToDay(total, bytes, now) {
  const day = Math.floor(now / DAY_MS);
  const today = total?.day === day ? total : { day, reports: 0, bytes: 0 };
  if (today.reports >= REPORTS_PER_DAY || today.bytes + bytes > BYTES_PER_DAY) {
    return { total: today, waitSeconds: secondsUntil((day + 1) * DAY_MS, now) };
  }
  return { total: { day, reports: today.reports + 1, bytes: today.bytes + bytes }, waitSeconds: 0 };
}

function secondsUntil(then, now) {
  return Math.max(1, Math.ceil((then - now) / 1000));
}
