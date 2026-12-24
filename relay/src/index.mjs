// The Cloudflare Worker: wires the relay to the runtime. `cloudflare:workers`
// exists only there, so everything with rules in it lives in the other modules,
// where Node's test runner reaches it.

import { DurableObject } from 'cloudflare:workers';
import { SenderWindow, addToDay } from './caps.mjs';
import { handleRequest } from './relay.mjs';

const DAY_TOTAL_KEY = 'day-total';

/** The counts behind the caps. Only the day's total is stored, no address. */
export class ReportCaps extends DurableObject {
  #senders = new SenderWindow();

  /** Counts one report. Returns 0 when it may go, else the seconds to wait. */
  async take(sender, bytes) {
    const now = Date.now();
    const senderWait = this.#senders.take(sender, now);
    if (senderWait > 0) return senderWait;
    const { total, waitSeconds } = addToDay(await this.ctx.storage.get(DAY_TOTAL_KEY), bytes, now);
    if (waitSeconds === 0) await this.ctx.storage.put(DAY_TOTAL_KEY, total);
    return waitSeconds;
  }
}

export default {
  fetch(request, env) {
    return handleRequest(request, env);
  },
};
