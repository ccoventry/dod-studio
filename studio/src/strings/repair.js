// strings/repair.js: the app's text for splitting and repairing demo files.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';
import { mapNames } from '../several_maps.js';
import { restSetAside } from './set_aside.js';

// A demo cut off before its end (#1983), in the owner's words, the same
// everywhere Studio says it. Why the console refuses one, and what else the
// stock game does with it: docs/goldsrc_hw_dll_survey.md §14.2.
const cutOffPlays = (clock) => `cut off at ${clock}. It plays up to there.`;
const CUT_OFF_REPAIR_IF = " Repair it if it won't open from the game's console.";
const cutOffDamage = (clock) => `${cutOffPlays(clock)}${CUT_OFF_REPAIR_IF}`;
export const cutOffDemo = (clock) => `Damaged demo: ${cutOffDamage(clock)}`;

// What Highlight Details' damage line adds once it knows what Repair offers.
// Offered is not promised (#1974): the rest of the recording after the break
// may not be readable, and only a repair finds that out. While the check is out
// ('checking') the line adds nothing.
const DETAIL_OFFER = {
  offered: ' Repair may recover some of them.',
  cannot: " Repair can't fix this damage.",
  split: ' Its repair is already split next to it.',
  running: ' Repairing...',
};

// A sentence's own full stop, added when the text (an error) has none.
const sentence = (text) => {
  const t = `${text ?? ''}`.trim();
  return /[.!?]$/.test(t) ? t : `${t}.`;
};
// What the last repair of a demo still listed came to (#1974,
// repair_status.js's `lastTry`), said in place of the offer: `tried` is
// `{ verdict, name, gaps, endsEarly }` for a saved repair, `{ verdict:
// 'refused', reasons }` or `{ verdict: 'failed', error }`. Only the
// recording is known to be recovered, never that it holds highlights.
const detailTried = (tried) => {
  switch (tried?.verdict) {
    case 'repaired':
      if (!tried.endsEarly) return ` Repair saved ${tried.name} next to it.`;
      return tried.gaps > 0
        ? ` Repair saved ${tried.name}: it recovers some of the recording after this, then the recording breaks again and the rest could not be read, so the repair ends there.`
        : ` Repair saved ${tried.name}, but the rest of the recording after this could not be read, so nothing after it was recovered.`;
    case 'refused': return ` Repair couldn't fix it: the repaired copy failed a check (${(tried.reasons || []).join('; ')}), so nothing was saved.`;
    case 'failed': return ` Repair failed: ${sentence(tried.error)}`;
    default: return '';
  }
};
// The offer, or what the last repair came to once one was tried. Only the
// offer is replaced: 'cannot', 'split' and 'running' say more than the try.
const detailOffer = (offer, tried) => (tried && offer === 'offered' ? detailTried(tried) : (DETAIL_OFFER[offer] || ''));
// What follows "Damaged at 5:00". `after` is what a repair tried in memory says of the
// highlights past the damage (#2299, after_damage_logic.js's afterDamageFacts), or null.
const afterIt = (offer, tried, after) => {
  if (after?.count === undefined) {
    return `: highlights after this aren't listed.${after ? ' Looking for what Repair brings back…' : detailOffer(offer, tried)}`;
  }
  const { count, shown, laterMaps } = after;
  const greyed = shown > 0 ? `, ${shown < count ? `${shown} of them ` : ''}greyed at the end of the list` : '';
  const allHidden = `the Player box hides ${plural(count, 'it', 'them')}`;
  const hidden = shown < count ? ` (${shown > 0 ? 'the Player box hides the rest' : allHidden})` : '';
  const back = count > 0
    ? `${counted(count, 'highlight', 'highlights')} after this${greyed}${hidden}`
    : `more of the recording, with no highlights ${laterMaps ? 'on its first map' : 'in it'}`;
  // Only a demo's first map is listed; a split makes a demo of each.
  const maps = laterMaps ? ' Repair & Split can list more from its later maps.' : '';
  return `. Repair brings back ${back}.${maps}${offer === 'running' ? DETAIL_OFFER.running : ''}`;
};
// A demo cut off before its end (#1983): nothing follows the cut, so its
// repair is for the console, whose playdemo refuses the file until then. A
// tried repair takes the place of the "Repair it if" offer; a saved one did
// what it was for.
const cutOffOrTried = (clock, tried) => {
  if (!tried) return cutOffDamage(clock);
  const after = tried.verdict === 'repaired'
    ? ` Repair saved ${tried.name} next to it; that copy opens from the console.`
    : detailTried(tried);
  return `${cutOffPlays(clock)}${after}`;
};

// A file that lacks the end of a recording that was finished (native's
// `missing_end`), so a fuller file existed: what a new copy can do that Repair
// can't. "If": the original may be gone. Not said of a game that crashed while
// recording, where nothing more was ever written. Of `missing` demos among the
// `count` a line is about, "" for none.
const missingEnd = (missing = 1, count = 1) => {
  if (missing === 0) return '';
  const one = missing === 1;
  const file = count === 1 ? 'The file' : missing === count ? 'These files' : `${missing} of these files`;
  return ` ${file} ${one ? 'is' : 'are'} missing the end of the recording, so ${one ? 'its' : 'their'} last highlights may be missing. If you can still copy or download the full demo${one ? '' : 's'}, add ${one ? 'it' : 'them'} to the queue again to bring them back. Repair can't bring back a missing end.`;
};
// The same where there is room for a short line only: the hover texts.
const missingEndShort = (missing) => (missing ? " The end of the recording is missing: Repair can't bring it back, but a full copy of the demo can." : '');

// The offer before a batch or a preview (#1983), in the owner's words: Studio
// plays a demo cut off before its end up to the cut, repaired or not.
const cutOffOffer = (one, does) => `${one ? 'It plays' : 'They play'} up to the cut, so highlights before that ${does} as usual. Repairing is optional, and makes the ${one ? 'demo' : 'demos'} playable outside DoD Studio too.`;
// The same offer for a demo with a connection stall (#2297), which Studio
// plays through and the game alone stops at; and for both kinds at once.
const stallOffer = (one, does) => `The connection stalled during ${one ? 'the recording' : 'these recordings'}, and the game by itself stops there. DoD Studio plays through it, so ${one ? 'its' : 'their'} highlights ${does} as usual. Repairing is optional, and makes the ${one ? 'demo' : 'demos'} playable outside DoD Studio too.`;
const mixedOffer = (does) => `DoD Studio plays all of them, so their highlights ${does} as usual (a cut-off demo's up to the cut). Repairing is optional, and makes the demos playable outside DoD Studio too.`;
// What Repair first worked on, for its log lines: cut-off demos alone, or any
// with a connection stall among them.
const repairedKind = (total, anyStalled) => `${anyStalled ? '' : 'cut-off '}${plural(total, 'demo', 'demos')}`;
// What a cut-off check ran before, for its log lines.
const CUT_OFF_BEFORE = { batch: 'a capture batch', preview: 'a preview' };
// How the offer was answered, for its log line.
const CUT_OFF_ANSWER = { repair: 'repairing first', anyway: 'went ahead anyway' };

export const REPAIR_STRINGS = {
  // ── Demo Auditor pane + auditor_pane.js ──────────────────────────────────
  // Demo Auditor's Split Maps tab (#624).
  SPLIT: {
    COL_NUM: '#',
    COL_MAP: 'Map',
    COL_WHEN: 'Length',
    COL_DONE: 'Already split',
    ALREADY_SPLIT_CHIP: 'Already split',
    ALREADY_SPLIT_TITLE: 'A split already wrote this map next to the demo, so it starts unticked. Tick it to write it again (as a new file beside the old one).',
    ALREADY_SPLIT_DEMO_TITLE: 'Each map a split keeps has a file next to the demo, with its name, map and length. What is in the file is not checked here.',
    footer: (demos, split) => `Multi-map demos: ${demos} | Already split: ${split}`,
    // split_progress.js: a split's progress line (#217).
    progressReading: (pct) => `Reading the demo… ${pct}%`,
    progressWriting: (map, pct) => `Writing ${map}… ${pct}%`,
    progressChecking: (map, pct) => `Checking ${map}… ${pct}%`,
    // Several maps are written and checked side by side (#876).
    progressMaps: (done, parts, pct) => `Writing and checking ${parts} maps: ${done} done… ${pct}%`,
    // split_job_rows.js: each map's row while it's split (#876).
    COL_STATUS: 'Status',
    COL_PROGRESS: 'Progress',
    COL_SIZE: 'Size',
    STATUS_WAITING: 'Waiting',
    statusReading: (pct) => `Reading the demo… ${pct}%`,
    STATUS_WRITING: 'Writing…',
    statusChecking: (pct) => `Checking… ${pct}%`,
    STATUS_FINISHED: 'Finished',
    statusFailed: (e) => `Failed: ${e}`,
    STATUS_CANCELLED: 'Cancelled',
    NOT_WRITTEN: 'not written',
    sizeMb: (mb) => `${mb} MB`,
    splitSummary: (wrote, failed, cancelled) => {
      const parts = [`Wrote ${wrote} demo${wrote === 1 ? '' : 's'}`];
      if (failed) parts.push(`${failed} failed`);
      if (cancelled) parts.push(`${cancelled} cancelled`);
      return `${parts.join(', ')}.`;
    },
    TITLE: 'Demos With More Than One Map',
    HINT: "A demo that kept recording through a map change holds every map, but viewdemo only shows the first. Tick the maps to keep: each becomes its own demo next to the original, which is never changed.",
    RECURSIVE: 'Include subfolders',
    FIND_BUTTON: 'Find Multi-Map Demos',
    CANCEL_BUTTON: 'Cancel',
    CHOOSE_FOLDER_FIRST: 'Choose a folder first.',
    scanning: (done, total, demo) => `Finding demos: ${done} of ${total} checked${demo ? ` (${demo})` : ''}`,
    readingLengths: (n, total, demo) => `Reading map lengths: ${n} of ${counted(total, 'demo', 'demos')} (${demo})`,
    // Cancelled while looking for them: said before what was found.
    cancelledFinding: (done, total) => `Cancelled: ${done} of ${counted(total, 'demo', 'demos')} checked.`,
    cancelledListed: (listed, total) => `Cancelled: ${listed} of ${counted(total, 'demo', 'demos')} with more than one map listed.`,
    CANCELLING: 'Cancelling...',
    // `partly`: of the demos checked before a Cancel, not of the folder.
    found: (n, partly) => {
      if (n === 0) return partly ? 'None of them has more than one map.' : 'No demo here has more than one map.';
      return `${counted(n, 'demo', 'demos')} with more than one map.`;
    },
    // None found, and some files couldn't be read (unchecked_files.js).
    NONE_AMONG_READ: 'No demo among the files that could be read has more than one map.',
    scanFailed: (e) => `Couldn't check the folder: ${e}`,
    mapsCount: (n) => `${n} maps`,
    detailsFailed: (e) => `Couldn't read this demo's maps: ${e}`,
    SHORT_MAP_TITLE: 'Under a minute: probably the next map loading as the recording stopped. Unticked.',
    SPLIT_BUTTON: 'Split Checked Maps',
    CANCEL_SPLIT_BUTTON: 'Cancel',
    CANCELLING_SPLIT: 'Cancelling after this step…',
    SHOW_IN_FOLDER: 'Show in folder',
    NOTHING_TICKED: 'Tick at least one map to split.',
    splitFailed: (e) => `Split failed: ${e}`,
    // A Split now's maps left out as under a minute (split_left_out.js,
    // #2368): the end of its done message.
    leftOut: (maps, keptIn) => `. Left out ${counted(maps.length, 'map', 'maps')} under a minute, still in ${keptIn}: ${maps.join(', ')}.`,
    leftOutMap: (map, length) => `${map} (${length})`,
    // The pieces a Split now found already there and didn't write again
    // (split_left_out.js, #2368): after its list of demos.
    alreadySplit: (names) => `; ${names.join(', ')} ${plural(names.length, 'was', 'were')} already there from an earlier split`,
    // The files a Split now found cut short under a piece's name and wrote
    // again (split_left_out.js, #2368).
    cutShortReplaced: (names) => `; the cut-short ${names.join(', ')} from an earlier split went to the Recycle Bin`,
    SOURCE_TITLE: { cache: 'Remembered from an earlier check', analyzer: 'From the analyzer cache', scan: 'Read from the demo' },
  },
  // unchecked_files.js: the files Split Maps' and Damaged Demos' searches
  // could say nothing about.
  UNCHECKED_FILES: {
    more: (n) => ` and ${n} more`,
    unread: (n, names) => `${counted(n, 'file', 'files')} couldn't be read, so ${plural(n, "it wasn't", "they weren't")} checked: ${names}.`,
    empty: (n, names) => `${counted(n, 'file has', 'files have')} no demo in ${plural(n, 'it', 'them')} (empty, only zeros, or cut off at the very start), so there is nothing to repair: ${names}.`,
    badStart: (n, names) => `${counted(n, "file doesn't", "files don't")} start like a demo, which Repair can't mend: ${names}. ${plural(n, 'Its', 'Their')} recording may still be there, so keep ${plural(n, 'it', 'them')}.`,
  },
  // #15: repairing a demo damaged partway (repair_view.js, repair_pane.js,
  // queue_repair.js, analyzer_damage.js).
  REPAIR: {
    TAB: 'Damaged Demos',
    TITLE: 'Damaged Demos',
    HINT: 'A demo damaged on disk stops playing (or crashes the game) at its first gap. Repair cuts the gaps out and joins what reads after them; where the rest of the recording after a gap can\'t be read, the repair ends there, and a repair that fails a check is not saved. One that passes is saved next to the original as <name>_repaired.dem; the original is never changed. Damage too small to make a gap is not looked for.',
    RECURSIVE: 'Include subfolders',
    FIND_BUTTON: 'Find Damaged Demos',
    CANCEL_BUTTON: 'Cancel',
    REPAIR_CHECKED_BUTTON: 'Repair Checked',
    REPAIR_BUTTON: 'Repair',
    CHOOSE_FOLDER_FIRST: 'Choose a folder first.',
    CANCELLING: 'Cancelling…',
    COL_DEMO: 'Demo',
    COL_BREAKS: 'Breaks at',
    COL_SIZE: 'Size',
    COL_RESULT: 'Repair',
    breaksTitle: (missing = false) => 'Where the first gap starts, in time since the recording started. Everything after it is unreadable until repaired.' + missingEndShort(missing),
    breaksAt: (clock, rest) => `${clock} (${rest} unread)`,
    // A file cut off before its end (#1983): told apart from a gap.
    NO_GAP: 'No gap, the list of its parts',
    NO_GAP_TITLE: "The recording is all there. The list of its parts at the end of the file, or the header's note of where that is, is damaged, so the game won't play it until it's repaired.",
    cutOffAt: (clock, rest) => `${clock}, cut off (${rest} unread)`,
    cutOffTitle: (clock, missing = false) => `${cutOffDemo(clock)}${missingEndShort(missing)}`,
    scanning: (done, total, demo) => `Checking demos: ${done} of ${total}${demo ? ` (${demo})` : ''}`,
    found: (n) => (n === 0 ? 'No demo here with a gap or a missing end.' : `${counted(n, 'damaged demo', 'damaged demos')}.`),
    // None found, and some files couldn't be read (unchecked_files.js).
    NONE_AMONG_READ: 'No gap or missing end in the files that could be read.',
    cancelledFound: (n) => `Cancelled: ${n} damaged demo${n === 1 ? '' : 's'} found before it stopped.`,
    scanFailed: (e) => `Couldn't check the folder: ${e}`,
    footer: (damaged, repaired) => `Damaged demos: ${damaged} | Repaired: ${repaired}`,
    ALREADY_REPAIRED_CHIP: 'Repaired before',
    alreadyRepairedTitle: (name) => `A repair is already saved next to it: ${name}. It starts unticked: repairing again saves a new copy beside it.`,
    NOTHING_TICKED: 'Tick at least one demo to repair.',
    repairingN: (i, n, name) => `Repairing ${i} of ${n}: ${name}`,
    repairedN: (done, n) => `Repaired ${done} of ${n} demo${n === 1 ? '' : 's'}.`,
    repairedNCancelled: (done, n) => `Cancelled: repaired ${done} of ${counted(n, 'demo', 'demos')}.`,
    // repair_pane.js's activity-log lines for a run over the ticked demos.
    auditorRepairStartLog: (n) => `[repair] Auditor: repairing ${n} checked ${plural(n, 'demo', 'demos')}`,
    auditorRepairDoneLog: (done, n, elapsed, cancelled = false) => `[repair] Auditor: ${done} of ${n} checked ${plural(n, 'demo', 'demos')} repaired in ${elapsed}${cancelled ? ', then cancelled' : ''}`,
    // A repair's progress line, one per step (analysis::repair::RepairStep).
    STEP: {
      finding_holes: 'Finding the gaps',
      reading: 'Reading the recording',
      rebuilding_joins: 'Joining the recording across the gaps',
      writing: 'Writing the repaired demo',
      checking: 'Checking the repaired demo',
    },
    progressLine: (step, pct) => `${step}… ${pct}%`,
    // What a repair came to.
    gap: (from, to, lost) => `${from}–${to} (${lost} s)`,
    repaired: (gaps, lost, kept, name) => `Repaired: ${gaps} gap${gaps === 1 ? '' : 's'} cut out (${gaps === 1 ? '' : 'in all '}${lost} s of recording lost, ${kept}% kept). Saved as ${name}.`,
    // Only the directory, or its address in the header, was damaged.
    repairedDirectory: (name) => `Repaired: the list of its parts was damaged and is written anew; nothing of the recording was lost. Saved as ${name}.`,
    // A connection stall put right (#2297): nothing is cut out.
    stallRepaired: (name) => `Repaired: the connection stall in it no longer stops the game. Saved as ${name}.`,
    gapsTitle: (list) => `Gaps, in time since the recording started: ${list}`,
    ENDS_AT_LAST_GAP: 'After that the recording breaks once more and the rest could not be read, so the repair ends at that break.',
    repairedEndCutOff: (kept, name) => `Repaired: the recording breaks and the rest could not be read, so the repair ends at the break (${kept}% kept). Saved as ${name}.`,
    NOT_DAMAGED: 'Not damaged: nothing to repair, nothing saved.',
    refused: (reasons) => `Not saved: the repaired demo failed a check (${reasons.join('; ')}).`,
    CANCELLED: 'Cancelled. Nothing was saved.',
    failed: (e) => `Repair failed: ${e}`,
    // A repair turned away because one of the same demo was running
    // (repair_error.js isAlreadyRepairing): nothing was tried, so it is not
    // called a failure. The second is a toast's and the queue line's.
    ALREADY_RUNNING: 'Not started: a repair of this demo is already running.',
    alreadyRunningFor: (name) => `${name} is already being repaired, so this repair was not started.`,
    SHOW_IN_FOLDER: 'Show in folder',
    // The Master Queue's row button (queue_repair.js).
    QUEUE_BUTTON: 'Damaged · Repair',
    queueButtonTitle: (clock, missing = false) => `This demo is damaged at ${clock} on the playback clock: it plays, and its highlights cover it, up to there. Repair may recover some of what comes after. If Repair can fix it, the repaired copy (saved next to it as <name>_repaired.dem) takes its place in the queue, keeping the highlights' marks, notes and status.${missingEndShort(missing)}`,
    queueButtonTitleCutOff: (clock, missing = false) => `${cutOffDemo(clock)} If Repair can fix it, the repaired copy (saved next to it as <name>_repaired.dem) takes its place in the queue, keeping the highlights' marks, notes and status.${missingEndShort(missing)}`,
    // Before a batch or a preview (cut_off_demos.js, #1983): an offer to
    // repair first, never a refusal.
    cutOffBatchTitle: (count) => `${count} demo${count === 1 ? ' was' : 's were'} cut off before ${count === 1 ? 'its' : 'their'} end`,
    cutOffBatchMessage: (count, missing = 0) => cutOffOffer(count === 1, 'capture') + missingEnd(missing, count),
    CUT_OFF_PREVIEW_TITLE: 'This demo was cut off before its end',
    cutOffPreviewMessage: (missing = 0) => cutOffOffer(true, 'preview') + missingEnd(missing),
    CUT_OFF_DETAIL: 'Plays up to the cut',
    // Under a demo in a list where some, or all, lack their end.
    CUT_OFF_DETAIL_MISSING: 'Plays up to the cut, the rest is missing',
    // After the damage line of Highlight Details and the Demo Analyzer.
    MISSING_END: missingEnd(),
    stallDetail: (clock) => `Outside DoD Studio, it stops at ${clock}`,
    // The offer's `{ title, message }` for `cut` cut-off demos and `stalled`
    // ones with a connection stall (#2297). `missing` of the cut-off ones lack
    // the end of a finished recording.
    repairFirstOffer: (cut, stalled, preview, missing = 0) => {
      const R = REPAIR_STRINGS.REPAIR;
      const does = preview ? 'preview' : 'capture';
      if (stalled === 0) {
        return preview
          ? { title: R.CUT_OFF_PREVIEW_TITLE, message: R.cutOffPreviewMessage(missing) }
          : { title: R.cutOffBatchTitle(cut), message: R.cutOffBatchMessage(cut, missing) };
      }
      if (cut > 0) return { title: `${cut + stalled} demos can be repaired first`, message: mixedOffer(does) + missingEnd(missing, cut + stalled) };
      const title = preview ? 'This demo stops partway outside DoD Studio' : `${counted(stalled, 'demo stops', 'demos stop')} partway outside DoD Studio`;
      return { title, message: stallOffer(stalled === 1, does) };
    },
    // `stalls`: `[{ name, clock }]`; `answer` as cutOffAskedLog's.
    stallAskedLog: (preview, stalls, answer) => `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: outside DoD Studio, a connection stall stops ${stalls.map(({ name, clock }) => `${name} at ${clock}`).join(', ')} (plays through it here); ${CUT_OFF_ANSWER[answer] || 'not started'}`,
    stallNotRepairedLog: (preview, names) => `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: not repaired, ${preview ? 'previewed' : 'captured'} as ${names.length === 1 ? 'it is' : 'they are'}: ${names.join(', ')}`,
    CUT_OFF_REPAIR_FIRST: 'Repair first',
    CUT_OFF_START_ANYWAY: 'Start anyway',
    CUT_OFF_LAUNCH_ANYWAY: 'Launch anyway',
    // `answer`: 'repair', 'anyway', or false for Cancel.
    cutOffAskedLog: (preview, names, answer) => {
      const one = names.length === 1;
      return `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: ${names.join(', ')} ${one ? 'was' : 'were'} cut off before ${one ? 'its' : 'their'} end (plays up to the cut); ${CUT_OFF_ANSWER[answer] || 'not started'}`;
    },
    cutOffRepairsEndedLog: (preview, repaired, total, elapsed, anyStalled = false) => `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: repaired ${repaired} of ${total} ${repairedKind(total, anyStalled)} in ${elapsed}; going on with the checks`,
    // The Capture footer's Cancel during Repair first (cancelCutOffRepairs).
    // `inQueue`: how many of the `repaired` copies the queue holds (a copy
    // whose scan was cancelled is not in it).
    cutOffRepairsCancelledLog: (preview, repaired, inQueue, total, elapsed, anyStalled = false) => `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: Repair first cancelled after ${elapsed}, ${repaired} of ${total} ${repairedKind(total, anyStalled)} repaired${inQueue === repaired ? '' : ` (${inQueue} in the queue)`}; not ${preview ? 'launched' : 'started'}`,
    // Cancel while Repair first waited on a repair the user started from the
    // demo's row: only the wait stops; that repair goes on.
    cutOffWaitStoppedLog: (preview, name) => `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: stopped waiting on ${name}'s repair, started from its row, which goes on`,
    // Repair first waited on a Repair & Split started from the row: the
    // queue holds the pieces now, so the user checks the picks (#1983).
    cutOffSplitWhileWaiting: (names, preview) => `Not ${preview ? 'launched' : 'started'}: ${names.join(', ')} ${names.length === 1 ? 'was' : 'were'} repaired and split while this waited. Check the queue and ${preview ? 'launch' : 'start'} again.`,
    // Repair first met a repair of the demo it can't wait on, started in the
    // Demo Analyzer, Damaged Demos or the game. The first two add nothing to
    // the queue: the row then offers the files they saved. The picks of the
    // other demos it repaired are the user's to check, as after a split.
    cutOffRepairedElsewhere: (names, preview) => `Not ${preview ? 'launched' : 'started'}: ${names.join(', ')} ${names.length === 1 ? 'is' : 'are'} already being repaired. Once that repair ends, press Add its repair or Add its maps if ${names.length === 1 ? 'its row offers' : 'their rows offer'} one. Check the queue and ${preview ? 'launch' : 'start'} again.`,
    // `repaired`: the copies the queue holds (copiesInQueue).
    cutOffRepairsCancelled: (repaired) => `Not started: Repair first was cancelled.${repaired > 0 ? ` The ${repaired === 1 ? 'demo' : `${repaired} demos`} it repaired before that ${repaired === 1 ? 'is' : 'are'} in the queue in place of the original${repaired === 1 ? '' : 's'}.` : ''}`,
    // Repair first left picked highlights out (cut_off_demos.js
    // picksLostByRepair, #1983): `lost` is `[{ name, missing, count }]`,
    // `missing` when the repaired copy is not in the queue, else `count`
    // picked highlights whose work did not carry.
    cutOffPicksLost: (lost) => `Not started: ${lost.map(({ name, missing, count }) => (missing
      ? `${name}'s repaired copy is not in the queue`
      : `${count} picked highlight${count === 1 ? '' : 's'} of ${name} did not carry to its repaired copy`)).join('; ')}. Check the queue and start again.`,
    CUT_OFF_PREVIEW_LOST: "Not launched: the repaired copy is not in the queue (its scan did not finish). Check the queue and launch again.",
    cutOffPicksLostLog: (preview, line) => `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: ${line}`,
    cutOffNotRepairedLog: (preview, names) => `[repair] before ${CUT_OFF_BEFORE[preview ? 'preview' : 'batch']}: not repaired, ${preview ? 'previewed' : 'captured'} as ${names.length === 1 ? 'it is' : 'they are'}, up to the cut: ${names.join(', ')}`,
    // The check itself failed (native's demos_without_directory): it never
    // blocks a launch, but the activity log says it did not run.
    // `kind`: 'batch' or 'preview'.
    cutOffCheckFailedLog: (kind, err) => `[repair] could not check whether the demos for ${CUT_OFF_BEFORE[kind]} were cut off, went on without it: ${err}`,
    queueHead: (name) => `Repairing ${name}`,
    QUEUE_ADDING: 'adding the repaired demo to the queue',
    queueDoneLine: (elapsed) => `Done in ${elapsed}: repaired 1 demo`,
    queueFailed: (name, err) => `Could not repair ${name}: ${err}`,
    queueNotSaved: (name, why) => `${name} was not repaired: ${why}`,
    carryToast: (name, kept, total, holder = null) => kept === total
      ? `${name}: kept the marks, notes, status and kill ranges of ${plural(total, 'the 1 highlight with work on it', `all ${total} highlights with work on them`)}.`
      : `${name}: kept the work on ${kept} of ${counted(total, 'highlight', 'highlights')}. ${restSetAside(total - kept, 'the repaired demo', holder)}`,
    carryLog: (name, kept, total, repaired) => `[repair] ${name} -> ${repaired}: kept the work on ${kept} of ${counted(total, 'highlight', 'highlights')}`,
    narrowedLog: (time, player, piece) => `[repair]   ${time} ${player}: its Kill Range spans two highlights in ${piece}; kept on the one holding most of its kills`,
    uncarriedLog: (time, player, timeline, reason, work, aside) => `[repair]   ${aside ? 'SET ASIDE' : 'NOT KEPT'} ${time} ${player} (${timeline}): ${reason}. ${work}`,
    UNCARRIED_REASON: {
      'no-piece': 'the repaired demo did not scan',
      'not-found': 'no highlight in the repaired demo has the same player and kills',
      'other-moment': 'the same player and kills are there only at another moment, or in another recording',
      ambiguous: 'the same player and kills fit more than one highlight',
      taken: "another highlight's work went to the same highlight",
    },
    // Highlight Details' warning above the list (#1668, detail_damage_warning.js).
    DETAIL_REPAIR_BUTTON: 'Repair',
    // `offer` is what the Repair buttons offer: 'checking' (the check has not
    // answered), 'offered', 'cut_off', 'cannot' (no gap to cut out), 'split'
    // (its repair is already split next to it), 'running' (a repair of it is
    // under way) or 'none'. `tried`: what its last repair came to, or null
    // (detailTried above). `after`: what comes after the damage (afterIt above).
    // `part` is a group's `{ number, count, name }`.
    // `clock`: where it breaks, as detailPlace words it for a demo of several
    // maps, each of which has a clock of its own.
    // Nothing follows a cut, so a cut-off demo's line has no highlights to miss.
    detailPlace: (clock, map, number) => `${clock} on ${map} (map ${number})`,
    detailDamaged: (clock, offer, tried = null, after = null) => offer === 'cut_off'
      ? `Damaged demo: ${cutOffOrTried(clock, tried)}`
      : `Damaged at ${clock}${afterIt(offer, tried, after)}`,
    detailPartDamaged: ({ number, count, name }, clock, offer, tried = null, after = null) => offer === 'cut_off'
      ? `Part ${number}/${count} (${name}) is damaged: ${cutOffOrTried(clock, tried)}`
      : `Part ${number}/${count} (${name}) is damaged at ${clock}${afterIt(offer, tried, after)}`,
    detailLooking: (percent) => ` ${percent}%`,
    detailAfterRoll: (count, seconds, repairFirst) => `${count} highlight${count === 1 ? ' ends' : 's end'} within ${seconds} s of the damage: a capture runs that long past its last kill (Stop Trail + Post-roll) and can stop short.${repairFirst ? ' Repair first.' : ''}`,
    // The game's damaged-demo notice (#1373, damaged_demo_toast.js).
    gameDamaged: (name, clock) => (clock
      ? `${name} is damaged at ${clock}: the game stops playing it there.`
      : `${name} is damaged: the game stops playing it partway.`),
    gameDamagedDuringBatch: (name, clock) => `${name} is damaged${clock ? ` at ${clock}` : ''}: the game stops playing it there. Repair it once the capture batch has ended (its row's Repair in the Master Demo Queue).`,
    GAME_DAMAGED_ACTION: 'Repair',
    gameDamagedWorkingCopyLog: (name) => `[repair] no toast for ${name}: it is one of DoD Studio's own working copies`,
    gameDamagedLog: (path, clock, reason) => `[repair] the game says ${path} is damaged${clock ? ` at ${clock}` : ''} (${reason})`,
    gameRepairStartLog: (name) => `[repair] from the game's notice: repairing ${name}`,
    gameRepairEndLog: (name, verdict, elapsed) => `[repair] from the game's notice: ${name}: ${verdict} in ${elapsed}`,
    queueStartLog: (name) => `[repair] queue: repairing ${name}`,
    queueEndLog: (name, elapsed) => `[repair] queue: ${name} swapped for its repair in ${elapsed}`,
    // The scan of the repaired demo (or its maps) was cancelled or failed:
    // the original's row stays (queue_swap.js, #1735).
    queueKept: (name) => `${name} stays in the queue: its repair was saved next to it, but the scan of it did not finish. Press Add its repair on its row to add it.`,
    queueRepairSplitKept: (name) => `${name} stays in the queue: its repair and its maps were saved next to it, but their scan did not finish. Press Add its maps on its row to add them.`,
    // Add its repair: a row whose repair is already saved next to it puts
    // that file in its place, without repairing again (queue_repair.js).
    QUEUE_ADD_REPAIR_BUTTON: 'Add its repair',
    queueAddRepairTitle: (file) => `Put the repair already saved next to this demo (${file}) in its place in the queue, keeping the highlights' marks, notes and status. Nothing is repaired again.`,
    queueAddRepairHead: (name) => `Adding the repair of ${name}`,
    queueAddRepairDoneLine: (elapsed) => `Done in ${elapsed}: added the repair of 1 demo`,
    queueAddRepairStartLog: (name) => `[repair] queue: adding the repair already saved next to ${name}`,
    // A repair refused while a Split or Add its maps of the same demo runs
    // (queue_repair_hint.js, queue_repair.js).
    queueRepairBusySplitLog: (name) => `[repair] queue: ${name} not repaired: it is being split or its maps are being added to the queue. Try again once that ends.`,
    // Its toast, for the game's damaged-demo notice, which has no bar to show the running job.
    queueRepairBusySplitToast: (name) => `${name} isn't repaired: it is being split or its maps are being added. Try again once that ends.`,
    queueKeptLog: (name, elapsed) => `[repair] queue: ${name} kept in the queue after ${elapsed}, its repair not put in its place`,
    // The Demo Analyzer's damaged-demo notice (analyzer_damage.js).
    ANALYZER_BUTTON: 'Repair now',
    ANALYZER_BUTTON_TITLE: 'Try to cut the damage out and save the repaired demo next to this one (<name>_repaired.dem), then open it. It may not get back everything after the damage. This demo is not changed.',
    // In place of its buttons while the queue repairs or splits the same demo,
    // the scan of what that saved included; the Damaged Demos tab's row says the
    // second one when pressed meanwhile.
    ANALYZER_QUEUE_BUSY: 'The demo queue is repairing or splitting this demo now. Repair is back here once that ends.',
    QUEUE_BUSY: 'Not started: the demo queue is repairing or splitting this demo now. Try again once that ends.',
    analyzerDone: (name) => `Repaired, saved as ${name}`,
    // A demo both damaged and multi-map: repair first, then split (#15).
    SPLIT_NEEDS_REPAIR: 'Repair it first: the damage stops a split. Repair & Split does both.',
    // A damaged demo with no break for the repair to cut out (repair_status.js):
    // the damage is inside a frame, so Repair is not offered.
    CANNOT_REPAIR: "Repair can't fix this one: the damage is inside the recording rather than a break in it, so there is no gap to cut out.",
    // Its Split stays greyed out too: the split parses the whole demo and
    // stops at the same damage.
    SPLIT_DAMAGE_CANNOT_REPAIR: "The damage stops a split, and Repair can't cut it out.",
    // The Demo Analyzer's damage notice once the repair's maps were split
    // next to the demo (analyzer_damage.js): nothing is left to repair.
    analyzerAlreadySplit: (maps) => `Already repaired and split into its ${maps.length} maps (${mapNames(maps)}) next to it.`,
    cannotRepairLog: (path) => `Repair: ${path} is damaged inside a frame, with no gap to cut out; Repair is not offered for it, and Split stays greyed out (the damage stops a split too)`,
    // The analyzer's map list stops at the damage; the repair check's byte
    // scan found the maps after it (repair_status.js).
    mapsPastDamageLog: (path, maps) => `Repair: ${path} recorded ${maps.length} maps (${mapNames(maps)}), some after its damage; Repair & Split is offered for it`,
    REPAIR_SPLIT_BUTTON: 'Repair & Split',
    REPAIR_SPLIT_TITLE: 'Repair the damage, then split the repaired demo into one demo per map. Both are saved next to this one, which is not changed.',
    repairSplitRepairing: (text) => `Repairing: ${text}`,
    repairSplitSplitting: (text) => `Splitting the repaired demo: ${text}`,
    // What the repair in a Repair & Split did, in brackets after "Repaired":
    // one that cut nothing out has no gaps to count (#2297, #2138).
    REPAIR_SPLIT_ENDS_AT_BREAK: 'it ends where the recording breaks',
    REPAIR_SPLIT_STALL: 'the connection stall in it no longer stops the game',
    repairSplitGaps: (gaps) => `${counted(gaps, 'gap', 'gaps')} cut out`,
    repairSplitGapsEndsAtBreak: (gaps) => `${counted(gaps, 'gap', 'gaps')} cut out, and it ends where the recording breaks again`,
    // `did`: one of the four above, or '' when there is nothing to add.
    repairSplitDone: (did, names) => `Repaired${did ? ` (${did})` : ''} and split into ${counted(names.length, 'demo', 'demos')}: ${names.join(', ')}`,
    queueRepairSplitHead: (name) => `Repairing and splitting ${name}`,
    QUEUE_REPAIR_SPLIT_ADDING: 'adding its maps to the queue',
    queueRepairSplitDoneLine: (elapsed, pieces, leftOut = 0, already = 0) => `Done in ${elapsed}: repaired 1 demo and split it into ${pieces}${already ? `; ${counted(already, 'map', 'maps')} already split` : ''}${leftOut ? `; ${counted(leftOut, 'map', 'maps')} under a minute left out` : ''}`,
    repairSplitFailed: (e) => `Repair & Split failed: ${e}`,
    mapsCount: (n) => `${n} maps`,
  },
  // #1553: converting old protocol-47 demos in place, in the Damaged Demos
  // tab (p47_convert_pane.js, p47_convert_logic.js).
  P47: {
    TITLE: 'Old Protocol-47 Demos',
    HINT: "Demos recorded in 2004 or so are protocol 47: the game's viewdemo (previews, Load Demo) won't play them, and other tools may not either. Convert changes only the protocol number, so the recording is the same. The original is kept beside it as <name>_p47.dem and the converted demo takes its name, so projects find it where they always did. Undo puts the original back. Find Damaged Demos above finds these too.",
    CONVERT_BUTTON: 'Convert Checked',
    UNDO_LAST_BUTTON: 'Undo Last Convert',
    NOTHING_TO_UNDO: 'No convert to undo.',
    undoLastTitle: (count, when) => `Put back the ${count} demo${count === 1 ? '' : 's'} converted ${when}`,
    COL_DEMO: 'Demo',
    COL_SIZE: 'Size',
    COL_NOTE: 'Already converted',
    COL_RESULT: 'Convert',
    CONVERTED_TITLE: 'Converted here',
    COL_KEPT: 'Original kept as',
    UNDO_BUTTON: 'Undo',
    none: 'No protocol-47 demo here.',
    found: (n, converted) => `${n} protocol-47 demo${n === 1 ? '' : 's'}${converted ? `, ${converted} converted one${converted === 1 ? '' : 's'} Undo can put back` : ''}.`,
    cancelledFound: (n) => `Cancelled: ${n} protocol-47 demo${n === 1 ? '' : 's'} found before it stopped.`,
    scanning: (done, total, demo) => `Checking for protocol-47 demos: ${done} of ${total}${demo ? ` (${demo})` : ''}`,
    scanFailed: (e) => `Couldn't check the folder for protocol-47 demos: ${e}`,
    // A converted copy found by its contents (find.rs).
    twinBeside: (name) => `Yes, as ${name}: Convert gives it this demo's name, writing nothing new`,
    twinBesideTitle: (path) => `${path} holds exactly this demo converted. Convert renames this one to <name>_p47.dem and gives that one this demo's name.`,
    twinElsewhere: (path) => `Already converted: ${path}`,
    TWIN_ELSEWHERE_TITLE: 'That copy is in another folder, so it is left where it is. Tick this demo to convert it here anyway.',
    unrelatedP48: (name) => `${name} is not this demo converted: left alone`,
    NOTHING_TICKED: 'Tick at least one demo to convert.',
    CONFIRM_TITLE: (n) => `Convert ${n} demo${n === 1 ? '' : 's'}?`,
    CONFIRM_MESSAGE: 'Each original is kept beside it as <name>_p47.dem, and the converted demo takes its name. Undo Last Convert puts them back. This renames files in the folder, the game\'s own dod folder included.',
    CONFIRM_OK: 'Convert',
    converting: (done, total, demo) => `Converting ${done} of ${total}${demo ? ` (${demo})` : ''}`,
    puttingBack: (done, total, demo) => `Putting back ${done} of ${total}${demo ? ` (${demo})` : ''}`,
    STARTING: 'Starting…',
    convertedLine: (done, skipped, secs) => `Converted ${done} demo${done === 1 ? '' : 's'} in ${secs}${skipped ? `; ${skipped} skipped (see their rows)` : ''}.`,
    undoneLine: (done, skipped, secs) => `Put back ${done} demo${done === 1 ? '' : 's'} in ${secs}${skipped ? `; ${skipped} left as they are (see the activity log)` : ''}.`,
    CONVERTED: 'Converted',
    adopted: (name) => `Converted: took ${name}`,
    skipped: (why) => `Not converted: ${why}`,
    PUT_BACK: 'Put back',
    notPutBack: (why) => `Not put back: ${why}`,
    failed: (e) => `Convert failed: ${e}`,
    undoFailed: (e) => `Undo failed: ${e}`,
    convertedToast: (n) => `Converted ${n} demo${n === 1 ? '' : 's'} to protocol 48.`,
    undoneToast: (n) => `Put back ${n} demo${n === 1 ? '' : 's'}.`,
    // Steps the bar names (native protocol47_files::Step).
    twinsStep: (done, total, demo) => `Looking for converted copies: ${done} of ${total}${demo ? ` (${demo})` : ''}`,
    KEYS_STEP: 'Saving what changed for the Duplicates audit…',
    // Cancel, between two demos (protocol47_convert_manager.rs).
    CANCEL_BUTTON: 'Cancel',
    CANCEL_TITLE: 'Stop after the demo it is on. The demos done stay done, and Undo can put them back.',
    CANCELLING: 'Stopping after this demo…',
    cancelledConvertLine: (done, secs) => `Cancelled after converting ${done} demo${done === 1 ? '' : 's'} in ${secs}; the rest are as they were.`,
    cancelledUndoLine: (done, secs) => `Cancelled after putting back ${done} demo${done === 1 ? '' : 's'} in ${secs}.`,
    NOT_REACHED: 'Not converted: the convert stopped before this demo',
    // The Undo record couldn't be saved mid-batch: the batch stops.
    stoppedLine: (done, why) => `Stopped after ${done} demo${done === 1 ? '' : 's'}: ${why}`,
    stoppedToast: (done) => `Convert stopped after ${done} demo${done === 1 ? '' : 's'}: its Undo record could not be saved. See the status line.`,
    // Undo Last Convert's confirm: which folder and how many.
    UNDO_LAST_CONFIRM_TITLE: (n) => `Put back ${n} demo${n === 1 ? '' : 's'}?`,
    undoLastConfirmMessage: (n, folders, when) => {
      const where = folders.length === 1 ? `in ${folders[0]}` : `in ${folders.length} folders (${folders.join(', ')})`;
      return `The ${n} demo${n === 1 ? '' : 's'} converted ${when} ${where} go back to protocol 47: each original takes its name again, and the converted demo is removed.`;
    },
    UNDO_LAST_CONFIRM_OK: 'Put back',
    // Forget: stop offering Undo for one converted demo.
    FORGET_BUTTON: 'Forget',
    FORGET_TITLE: 'Stop offering Undo for this demo. Its files stay as they are: the converted demo under its name, the original beside it.',
    forgotten: (name) => `Undo no longer offered for ${name}.`,
    // Forget found no record entry for the row any more (undone, forgotten
    // or converted again since the list was made).
    forgetNothing: (name) => `Nothing on record for ${name} any more, so nothing was forgotten. Press Find to list again.`,
    forgetFailed: (e) => `Couldn't stop offering Undo: ${e}`,
    // Closing Studio while a Convert or Undo runs (close_guard.js).
    CLOSE_TITLE: (kind) => (kind === 'undo' ? 'Undo running' : 'Convert running'),
    closeMessage: (kind) => `${kind === 'undo' ? 'An Undo' : 'A convert'} of protocol-47 demos is running. Closing stops it after the demo it is on; every demo done stays done, and Undo can put it back.`,
    CLOSE_BUTTON: 'Stop and close',
    KEEP_OPEN_BUTTON: 'Keep Studio open',
    closeLogLine: (kind, closed) => `Close asked while a protocol-47 ${kind} ran: ${closed ? 'stopping it, then closing' : 'kept Studio open'}`,
    STOPPING_MESSAGE: 'Stopping after this demo… Studio closes as soon as it is done.',
    STILL_STOPPING_MESSAGE: 'Still stopping after this demo (a slow or busy drive?). Close anyway? The demo it is on is finished or put back as it was the next time Studio starts.',
    CLOSE_ANYWAY_BUTTON: 'Close anyway',
    closeStopLogLine: (kind, anyway) => `Protocol-47 ${kind} took over 10 s to stop: ${anyway ? 'closed anyway (the next start-up puts the demo it was on right)' : 'it ended, then Studio closed'}`,
    // Studio's check of converts cut short (start-up, Find, Convert):
    // protocol47_convert_manager.rs.
    recoveredToast: ({ converted = 0, put_back: putBack = 0, changed = 0 }) => {
      const parts = [];
      if (converted) parts.push(`${converted} finished (converted)`);
      if (putBack) parts.push(`${putBack} put back as ${putBack === 1 ? 'it was' : 'they were'}`);
      if (changed) parts.push(`${changed} left as ${changed === 1 ? 'it is' : 'they are'}: ${changed === 1 ? 'its' : 'their'} files changed since`);
      const n = converted + putBack + changed;
      return `Put right ${n} protocol-47 convert${n === 1 ? '' : 's'} or Undo${n === 1 ? '' : 's'} cut short last time: ${parts.join('; ')}.`;
    },
    waitingTitle: (n) => `${n} protocol-47 convert${n === 1 ? '' : 's'} or Undo${n === 1 ? '' : 's'} cut short ${n === 1 ? 'waits' : 'wait'} to be finished:`,
    WAITING_FORGET_TITLE: "Stop waiting for this one: Studio no longer tries to finish it. Its files stay as they are; if the drive is back, look for <name>_p47.dem beside it, which is the original.",
    waitingForgotten: (name) => `No longer waiting to finish ${name}.`,
    // A converted demo renamed or moved outside Studio (find.rs).
    MISSING_NOTE: 'not at its recorded name',
    // A converted demo whose files Undo can't tell now (find.rs `away`).
    awayNote: (why) => `Undo waits: ${why}`,
    undoAwayTitle: (why) => `Undo is off: ${why}. Plug in the drive with these files and press Find again to turn it back on.`,
    AWAY_TITLE: 'Studio tells its files by their contents, never by name. Undo does nothing until the drive with these files is back; Forget stops offering it if they are gone for good.',
    MISSING_TITLE: "The converted demo is not at this name any more (renamed or moved outside Studio, which the record can't follow). Its original is still kept beside it. Undo brings the original back under this name and leaves the converted demo wherever it went.",
  },
};
