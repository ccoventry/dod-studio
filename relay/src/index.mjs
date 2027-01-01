// The Cloudflare Worker: wires the relay to the runtime. `cloudflare:workers`
// exists only there, so everything with rules in it lives in the other modules,
// where Node's test runner reaches it.

import { DurableObject } from 'cloudflare:workers';
import { ReportCounter } from './caps.mjs';
import { handleRequest } from './relay.mjs';

/** Holds the counts behind the caps, in one object for every request. */
export class ReportCaps extends DurableObject {
  #counter = new ReportCounter(this.ctx.storage);

  /** Counts one report. Returns 0 when it may go, else the seconds to wait. */
  take(sender, bytes) {
    return this.#counter.take(sender, bytes, Date.now());
  }
}

export default {
  fetch(request, env) {
    return handleRequest(request, env);
  },
};
