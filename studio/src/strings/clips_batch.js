// strings/clips_batch.js: the app's text for a running or ended batch on the new look's
// Clips page: the strip over the list (clips_batch_words.js, clips_batch_strip.js) and
// each clip's place in the batch (clip_view.js).
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';

/** 1st, 2nd, 3rd, 4th, 11th, 22nd. */
function ordinal(n) {
  const teen = n % 100 >= 11 && n % 100 <= 13;
  return `${n}${(!teen && { 1: 'st', 2: 'nd', 3: 'rd' }[n % 10]) || 'th'}`;
}

export const CLIPS_BATCH_STRINGS = {
  CLIPS_BATCH: {
    LABEL: 'Capture and render progress',

    // While the game captures
    GETTING_READY: 'Getting ready to capture',
    STARTING_GAME: 'Starting the game',
    LOADING_DEMO: 'Loading the demo',
    capturing: (n, total) => `Capturing ${n} of ${total}`,
    // It holds between two clips until renders free the next one's room, or until that
    // one's capture drive is plugged back in (#2014).
    waitingToCapture: (n, total) => `Waiting to capture ${n} of ${total}`,
    STOPPING_HERE: 'Ending the batch',
    CHECKING_TAKES: 'Checking the takes',
    TEST: 'Test capture',
    // A batch that outlived the Studio that started it (batch_catch_up.js).
    UNWATCHED: 'The game may still be capturing',
    UNWATCHED_DETAIL: 'A batch from before Studio closed. Its clips are checked once the game closes.',
    UNWATCHED_BESIDE: 'and the game may still be capturing',
    alsoRendering: (n, total) => `also rendering ${n} of ${total}`,

    // While takes render
    LOOKING_FOR_TAKES: 'Getting ready to render',
    rendering: (n, total) => `Rendering ${n} of ${total}`,

    // A name of a take that covers more highlights, or of more renders at once.
    andMore: (name, more) => `${name} and ${more} more`,
    minutesLeft: (minutes) => `about ${minutes} min left`,
    UNDER_A_MINUTE_LEFT: 'under a minute left',

    stopAfter: (n) => plural(n, 'Stop after this clip', `Stop after these ${n}`),
    STOP_AFTER_CAPTURE_TITLE: 'Finishes the clip the game is recording, then ends the batch. The rest stay ticked.',
    STOP_HERE: 'Stop here',
    STOP_HERE_TITLE: 'Ends the batch without another clip. The takes so far are kept, and the rest stay ticked.',
    STOP_AFTER_RENDER_TITLE: 'Finishes what is rendering now and leaves the rest. Their takes are kept.',
    STOPPING: 'Stopping after this clip…',
    STOPPING_NOW: 'Stopping…',
    STOP_NOW: 'Stop now',
    STOP_CAPTURE_TITLE: 'Ends the batch at once. The clip being recorded is cut short.',
    // Between two clips, nothing records.
    STOP_HELD_TITLE: 'Ends the batch at once.',
    STOP_RENDER_TITLE: 'Cancels every render at once. The takes are kept.',

    stopFailed: (err) => `Studio couldn't stop it: ${err}`,

    // Once it ended
    captured: (n, total) => `${n} of ${total} captured`,
    NOTHING_CAPTURED: 'Nothing captured',
    rendered: (n, total) => (n === total ? `${n} rendered` : `${n} of ${total} rendered`),
    needAnotherGo: (n) => `${n} ${plural(n, 'needs', 'need')} another go.`,
    notReached: (n) => `${n} not reached.`,
    rendersFailed: (n) => `${counted(n, 'render', 'renders')} failed.`,
    alsoRendered: (n) => `${n} rendered.`,
    minutes: (n) => `${n} min`,
    took: (duration) => `Took ${duration}.`,
    // No count when the takes counted beside it cover more clips than that.
    showThese: (n) => (n ? plural(n, 'Show just this one', `Show just these ${n}`) : 'Show just these'),
    SHOW_ALL: 'Show all clips',
    SHOW_TAKES: 'Takes',
    SHOW_TAKES_TITLE: 'Each take of the batch with its size and folder',
    // `left`: none of them was tried yet.
    captureAgain: (n, left) => (left
      ? plural(n, 'Capture the one left', `Capture the ${n} left`)
      : plural(n, 'Capture it again', `Capture the ${n} again`)),
    captureOther: (n) => `Capture the other ${n}`,
    CAPTURE_AGAIN_TITLE: 'Captures these and nothing else, with every check a batch makes. The other ticks stay as they are.',
    renderCaptured: (n) => plural(n, 'Render the one captured', `Render the ${n} captured`),
    renderAgain: (n) => plural(n, 'Render it again', `Render the ${n} again`),
    CLOSE: 'Close',
    CLOSE_TITLE: 'Closes this, and the reasons on the rows. The next batch closes it too.',

    // A clip's place in the running batch, in its row
    NOW: 'Recording now',
    NEXT: 'Next',
    waiting: (place, total) => `Waiting, ${ordinal(place)} of ${total}`,
    RECORDED: 'Recorded',
    RECORDED_LINE: 'Checked when the batch ends',
    SKIPPED: 'Skipped by the game',

    // Last Batch's reason, under a status that says already that it isn't captured.
    underPending: (reason) => reason.replace(/ \((partial take, )?not captured\)$/, ''),

    // The activity log
    stopAfterLog: (what) => `Clips page: stop after this clip pressed (${what}).`,
    stopNowLog: (what) => `Clips page: Stop now pressed (${what}).`,
    stopFailedLog: (err) => `Clips page: stopping failed: ${err}`,
    againLog: (n) => `Clips page: capturing ${counted(n, 'clip', 'clips')} the last batch left out.`,
  },
};
