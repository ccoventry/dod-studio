// clip_batch.js
// The running capture batch as the new look's Clips page tells it: which step it is at,
// which clip of how many, and where each clip of the list is in it. No DOM and no
// listening here (clips_batch.js feeds it), and nothing that Studio wasn't told: a clip
// is next while the game goes to it, and recording once the game says so.

/** Where a clip is in the running batch. */
export const SPOT = { NOW: 'now', NEXT: 'next', WAITING: 'waiting', RECORDED: 'recorded', SKIPPED: 'skipped' };

/** The steps that `index` of `total` counts clips in, and not demos or takes. */
const CLIP_STEPS = ['starting', 'loading', 'capturing'];

export function createClipBatch({ now = () => Date.now() } = {}) {
  let run = null;

  const begin = (test) => ({
    began: now(), test, stage: '', index: 0, total: 0,
    left: null, // the time left, `{ seconds, at }`
    clips: [], // the plan: each clip's demo, counted from 1, and its highlights' uids
    placeOf: new Map(), // uid -> its clip's place in it
    canStopAfter: false,
    at: -1, // the clip the game went to, or records
    recording: -1, // the one whose recording started last
    done: new Set(), // the clips the game said it recorded
    skipped: new Map(), // the demos the game skipped, and why
    room: null, // Render While Capturing's hold (#861): 'holding' or 'held'
    stopping: false,
  });

  /** A `capture_status`; `test`: of a test's batch. Returns the run it ended, with how
   *  long it took, or null. */
  function status(payload, { test = false } = {}) {
    if (!payload?.running) {
      const ended = run && { ...run, ms: now() - run.began };
      run = null;
      return ended;
    }
    run ??= begin(test);
    run.stage = payload.stage || '';
    if (CLIP_STEPS.includes(run.stage) && payload.total != null) {
      run.index = Number(payload.index) || 0;
      run.total = Number(payload.total) || 0;
    }
    if (payload.seconds_left != null) run.left = { seconds: payload.seconds_left, at: now() };
    if (run.stage === 'checking') Object.assign(run, { left: null, room: null });
    return null;
  }

  /** `capture_batch_planned`: the clips in the order the game records them. */
  function planned(payload) {
    if (!run) return;
    run.clips = payload?.clips || [];
    run.canStopAfter = payload?.can_stop_after_clip === true;
    run.placeOf = new Map(run.clips.flatMap(({ uids }, i) => uids.map((uid) => [uid, i])));
  }

  /** `capture_fast_forward_to_clip`: the game goes to a clip of a demo. */
  function goTo(payload) {
    // The game says where it would go next as it stops after the clip it was asked to.
    if (run?.stopping && run.recording >= 0 && run.recording === run.at) return;
    const first = run?.clips.findIndex(({ demo }) => demo === payload?.demo_index) ?? -1;
    if (first >= 0) run.at = first + Math.max(1, Number(payload.clip_index) || 1) - 1;
  }

  /** The place a payload names, or the one the game is at when it names none. */
  const placeIn = (payload) => (Number.isInteger(payload?.clip) ? payload.clip : Math.max(0, run.at));

  /** `capture_clip_started`. Of two clips close together only the first is gone to, so
   *  this moves the batch on as well. */
  function started(payload) {
    if (!run?.clips.length) return;
    run.recording = placeIn(payload);
    run.at = run.recording;
  }

  /** `capture_clip_recorded`. */
  function recorded(payload) {
    if (run?.clips.length) run.done.add(placeIn(payload));
  }

  /** `capture_demo_skipped`. */
  function skipped(payload) {
    if (run && Number.isInteger(payload?.number)) run.skipped.set(payload.number, String(payload.why || ''));
  }

  const isSkippedAt = (i) => !run.done.has(i) && run.skipped.has(run.clips[i].demo);

  /** The first place from `from` on that is still to be recorded, or -1. */
  const firstLeft = (from) => run.clips.findIndex((_, i) => i >= from && !run.done.has(i) && !isSkippedAt(i));
  /** The place that records next: the one the game goes to now, or the one after it. */
  const nextPlace = () => firstLeft(run.at === run.recording ? run.at + 1 : run.at);

  /** Where the clip of the highlight `uid` is, `{ kind, place, total, why }`, or null for
   *  one that isn't in the batch or that nothing more happens to. */
  function spotOf(uid) {
    if (!run || run.test) return null;
    const i = run.placeOf.get(uid);
    if (i === undefined) return null;
    if (run.done.has(i)) return { kind: SPOT.RECORDED };
    if (isSkippedAt(i)) return { kind: SPOT.SKIPPED, why: run.skipped.get(run.clips[i].demo) };
    // Its STOP_RECORD was missed: the game went on, so it is recorded too.
    if (i < run.at) return { kind: SPOT.RECORDED };
    if (run.stage === 'checking') return null;
    if (i === run.recording) return { kind: SPOT.NOW };
    // A stop still finishes the clip the game goes to.
    if (run.stopping && i !== run.at) return null;
    if (i === nextPlace()) return { kind: SPOT.NEXT };
    return { kind: SPOT.WAITING, place: i + 1, total: run.clips.length };
  }

  /** Which clip of how many the game is at, and its highlights' uids. */
  function position() {
    const total = run.clips.length || run.total;
    if (run.at >= 0) return { n: run.at + 1, total, uids: run.clips[run.at].uids };
    return { n: Math.min(run.index + 1, total), total, uids: [] };
  }

  return {
    status, planned, goTo, started, recorded, skipped, spotOf, position,
    room(state) { if (run) run.room = state || null; },
    /** Whether Stop after this clip was pressed; false again when it could not be asked. */
    stopping(on) { if (run) run.stopping = on; },
    /** Whether the batch can be ended after the clip it is at, with clips left out by it. */
    canStopAfter: () => !!run?.canStopAfter && !run.test && ['loading', 'capturing'].includes(run.stage) && firstLeft(run.at + 1) >= 0,
    run: () => run,
  };
}
