// auditor_in_build.js
// Whether this build has the Demo Auditor. Installed builds, stable and
// experimental, have it switched off while it is being tested; only a build
// made on this PC has it (auditor_build.rs, which also refuses its commands).

import { demoAuditorAllowed } from './ipc_bridge.js';

let asked = null;

/** Resolves true in a build that has it. The backend is asked once. */
export function hasDemoAuditor() {
  asked ??= demoAuditorAllowed();
  return asked;
}
