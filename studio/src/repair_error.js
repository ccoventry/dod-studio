// repair_error.js
// Reads the error `repair_demo_cmd` rejects with (`RepairCmdError`,
// demo_repair_manager.rs): its text, and whether a repair of the same demo
// was already running, so this one never started (#1974). Told from the
// error's own flag, never from its text (docs/coding_standards.md §5).

/** A rejected repair: shows as its text wherever it is put in a string, as
 *  the bare text the command rejected with before did. */
export class RepairError extends Error {
  constructor(message, alreadyRunning) {
    super(message);
    this.name = 'RepairError';
    this.alreadyRunning = alreadyRunning;
  }

  toString() {
    return this.message;
  }
}

/** The error to throw for what `repair_demo_cmd` rejected with: a
 *  [RepairError] for its `{ message, already_running }`, else the rejection
 *  as it came (plain text from an IPC failure). */
export function repairError(err) {
  if (err && typeof err === 'object' && !(err instanceof Error) && typeof err.message === 'string') {
    return new RepairError(err.message, err.already_running === true);
  }
  return err;
}

/** True when the repair was refused because one of the same demo was
 *  already running: nothing was tried. */
export function isAlreadyRepairing(err) {
  return Boolean(err && typeof err === 'object' && err.alreadyRunning === true);
}
