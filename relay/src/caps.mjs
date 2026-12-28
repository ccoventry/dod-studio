// How many reports the relay lets through: a cap on each sender, and one on
// everyone together, which is what protects Sentry's monthly quota (Sentry's
// own per-key limits need a paid plan).

const MIB = 1024 * 1024;

export const SENDER_CAP = { reports: 5, bytes: 10 * MIB };
export const SENDER_WINDOW_MS = 10 * 60 * 1000;
/**
 * Sentry's free plan takes 5,000 errors and 1 GB of attachments a month; 31
 * days of this cap stay under both.
 */
export const DAY_CAP = { reports: 100, bytes: 30 * MIB };

const DAY_MS = 24 * 60 * 60 * 1000;
const DAY_TOTAL_KEY = 'day-total';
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

/**
 * Counts reports against both caps. The day's total is kept in `storage` (a
 * Durable Object's); senders are counted in memory only, so their addresses are
 * never stored.
 */
export class ReportCounter {
  #storage;
  #schedule;
  #senders = new Map();
  #windowEndsAt = 0;

  constructor(storage, schedule = (run, delayMs) => setTimeout(run, delayMs)) {
    this.#storage = storage;
    this.#schedule = schedule;
  }

  /** Counts one report. Returns 0 when it may go, else the seconds to wait. */
  async take(sender, bytes, now) {
    const senderWait = this.#takeSender(sender, bytes, now);
    if (senderWait > 0) return senderWait;
    const { total, waitSeconds } = addToDay(await this.#storage.get(DAY_TOTAL_KEY), bytes, now);
    if (waitSeconds === 0) await this.#storage.put(DAY_TOTAL_KEY, total);
    return waitSeconds;
  }

  #takeSender(sender, bytes, now) {
    if (now >= this.#windowEndsAt) this.#startWindow(now);
    const sent = this.#senders.get(sender) ?? { reports: 0, bytes: 0 };
    if (!fits(sent, bytes, SENDER_CAP)) return secondsUntil(this.#windowEndsAt, now);
    this.#senders.set(sender, plus(sent, bytes));
    return 0;
  }

  /**
   * Forgets every sender, now and again when the window ends. The pending timer
   * also keeps the Durable Object in memory until then: with nothing pending
   * Cloudflare drops it, and these counts, after 10 idle seconds.
   */
  #startWindow(now) {
    this.#senders.clear();
    this.#windowEndsAt = now + SENDER_WINDOW_MS;
    this.#schedule(() => this.#senders.clear(), SENDER_WINDOW_MS);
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
  if (!fits(today, bytes, DAY_CAP)) {
    return { total: today, waitSeconds: secondsUntil((day + 1) * DAY_MS, now) };
  }
  return { total: { day, ...plus(today, bytes) }, waitSeconds: 0 };
}

function fits(sent, bytes, cap) {
  return sent.reports < cap.reports && sent.bytes + bytes <= cap.bytes;
}

function plus(sent, bytes) {
  return { reports: sent.reports + 1, bytes: sent.bytes + bytes };
}

function secondsUntil(then, now) {
  return Math.max(1, Math.ceil((then - now) / 1000));
}
