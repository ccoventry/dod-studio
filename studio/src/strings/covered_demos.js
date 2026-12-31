// strings/covered_demos.js: the app's text for demos that are copies of others in the project.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';
import { leftOutNote } from './set_aside.js';

/** How many demos a message names before it counts the rest. */
const NAMED_MAX = 3;

/** "a", "a and b", "a, b and c". */
function nameList(names) {
  if (names.length < 2) return names.join('');
  return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

/** The first few entries as `text` words them, then how many more. */
function firstFew(entries, text) {
  const more = entries.length - NAMED_MAX;
  return entries.slice(0, NAMED_MAX).map(text).join(', ') + (more > 0 ? ` and ${more} more` : '');
}

/** How a demo and one that starts the same tell that one of them is damaged. */
const howTheyDiffer = (endAlike) => (endAlike ? 'start and end the same but differ in between' : 'start the same but end differently');

/** What each part of a highlight's work (covered_demo_work.js's WORK) is called. */
const WORK_PART_NAMES = {
  mark: 'Review mark', skip: 'tick over the Skip mark', note: 'note', range: 'Kill Range', clipName: 'clip name', status: 'status', tick: 'Skip mark over the tick',
};
const partNames = (parts) => nameList(parts.map((p) => WORK_PART_NAMES[p]));
/** The same parts as the saved Review marks had them: there the Skip mark
 *  itself gave way to a tick. */
const savedPartNames = (parts) => nameList(parts.map((p) => (p === 'skip' ? 'Skip mark' : WORK_PART_NAMES[p])));

/** The same parts as the highlight that kept its own has them: what kept a
 *  Skip mark out is its tick, and a tick its Skip mark. */
const ownPartNames = (parts) => nameList(parts.map((p) => ({ skip: 'tick', tick: 'Skip mark' }[p] ?? WORK_PART_NAMES[p])));

/** The same parts as the highlight that lost its own had them. */
const lostPartNames = (parts) => nameList(parts.map((p) => ({ skip: 'Skip mark', tick: 'tick' }[p] ?? WORK_PART_NAMES[p])));

/** What each answer to the question whose marks to use does, for the log. */
const MARKS_ANSWERS = {
  queued: (stays) => `chose ${nameList(stays)}'s`, original: (_, leaves) => `chose ${leaves}'s`, cancel: () => 'cancelled, both rows stay',
};

/** "kill 2" or "kills 2-3", from 0-based kill numbers. */
const killsText = ({ start, end }) => (start === end ? `kill ${start + 1}` : `kills ${start + 1}-${end + 1}`);

/** "1 highlight is in" or "3 highlights are all in", for the log lines. */
const highlightsAllIn = (n) => plural(n, '1 highlight is in', `${n} highlights are all in`);

const movedNote = (moved) => (moved > 0 ? `; moved the work on ${moved} of them` : '');

/** What became of the work on demos that left: `moved` and `keptOut` count
 *  the highlights some of it moved from, and stayed behind on, `overruled`
 *  those whose status replaced the staying copy's, `differ` those the
 *  leaving copies had marked differently. */
function workNote({ overruled = 0, differ = 0, ...work } = {}) {
  return movedOrKeptOut(work)
    + (differ > 0 ? ` On ${counted(differ, 'highlight', 'highlights')} the copies were marked differently, so ${plural(differ, 'it has', 'they have')} no mark now and Review asks about ${plural(differ, 'it', 'them')}.` : '')
    + (overruled > 0 ? ` On ${counted(overruled, 'highlight', 'highlights')} the status is now the one from the copy that left, which was captured or rendered.` : '');
}

function movedOrKeptOut({ moved = 0, keptOut = 0 }) {
  const on = counted(keptOut, 'highlight', 'highlights');
  if (keptOut > 0 && moved > 0) return ` Your work moved over, but on ${on} part of it didn't, because the copy that stays has its own: the activity log says what.`;
  if (keptOut > 0) return ` Your work on ${on} didn't move over, because the copy that stays has its own: the activity log says what it was.`;
  return moved > 0 ? ' Your work moved over.' : '';
}

/** What came along with a switch: "Your 2 marks and 1 note came along." */
function cameAlong({ marks, notes, moved }) {
  const said = [marks > 0 && counted(marks, 'mark', 'marks'), notes > 0 && counted(notes, 'note', 'notes')].filter(Boolean).join(' and ');
  if (said) return ` Your ${said} came along.`;
  return moved > 0 ? ' Your work came along.' : '';
}

export const COVERED_DEMOS_STRINGS = {
  // Demos that are copies of others in the project (#1963, queue_covered_demos.js).
  // Each `entries` item is `{ name, keepers }`: the copy's name, and the names
  // of the demos its highlights are in.
  COVERED_DEMOS: {
    LOOKING: 'Looking for copies of the same recording…',
    leftOutToast: (entries, work) => (entries.length === 1
      ? `${entries[0].name} wasn't added: all its highlights are in ${nameList(entries[0].keepers)}.`
      : `${entries.length} demos weren't added, because all their highlights are in another copy: ${firstFew(entries, ({ name, keepers }) => `${name} (in ${nameList(keepers)})`)}.`)
      + workNote(work),
    // Copies cut off before their end, beside the whole demo (#2059): `keepers` is that one, or the copy it left for.
    cutOffToast: (entries, work) => (entries.length === 1
      ? `${entries[0].name} wasn't added: it is a copy of ${entries[0].keepers[0]} that was cut off before its end.`
      : `${entries.length} demos weren't added, because they are copies that were cut off before their end: ${firstFew(entries, ({ name, keepers }) => `${name} (of ${keepers[0]})`)}.`)
      + workNote(work),
    replacedToast: (entries, work) => (entries.length === 1
      ? `${nameList(entries[0].keepers)} replaced ${entries[0].name} in the project: it's the same recording and has all its highlights.`
      : `${entries.length} demos in the project were replaced by the copies you added: ${firstFew(entries, ({ name, keepers }) => `${name} (now ${nameList(keepers)})`)}.`)
      + workNote(work),
    // Demos just added that start the same as another and end differently (#1972), or
    // end the same too and differ in between (`endAlike`, #1584).
    eitherDamagedToast: (pairs) => (pairs.length === 1
      ? `${pairs[0].name} and ${pairs[0].keepers[0]} ${howTheyDiffer(pairs[0].endAlike)}, so one of them is a damaged copy. DoD Studio can't tell which, so both are in the queue: keep the one you trust.`
      : `${pairs.length} demos start the same as another in the queue but differ later on, so one of each two is a damaged copy: ${firstFew(pairs, ({ name, keepers }) => `${name} (and ${keepers[0]})`)}. DoD Studio can't tell which, so all are in the queue.`),
    eitherDamagedLog: (name, other, endAlike) => `[copies] ${name} and ${other} ${howTheyDiffer(endAlike)}: one is a damaged copy, and both stay as the scan can't tell which`,
    // Work a damaged demo's scan couldn't match, now on the copy that stays.
    setAsideMovedToast: (n, from, to, leftOut = 0) => `The marks and notes on ${counted(n, 'highlight', 'highlights')} that the last scan of ${from} couldn't match are now on ${to}.${leftOutNote(leftOut)}`,
    setAsideMovedLog: (n, from, to, left) => `[copies] ${from} held work its last scan couldn't match: ${counted(n, 'highlight', 'highlights')} found in ${to}, ${left} still set aside with ${from}`,
    setAsideInUseLog: (from, to) => `[copies] ${from} holds work its last scan couldn't match, and keeps it beside ${to}: it is in use by a batch, a review, a split or a repair`,
    // Work set aside earlier that met other work on its highlight (also a rescan's, a split's and a repair's).
    setAsideBehindLog: (time, player, parts, work) => `[marks]   ${time} ${player}: kept its own ${ownPartNames(parts)} over the work set aside earlier, which was: ${work}`,
    setAsideClipRangeLog: (time, player, clip) => `[marks]   ${time} ${player}: the clip of the work set aside earlier has ${killsText(clip)}, not the Kill Range kept here`,
    setAsideStatusLog: (time, player, { status, byHand, now }) => `[marks]   ${time} ${player}: its status was ${status}${byHand ? ', set by hand' : ''}, and is now ${now}, as a capture or render had set it on the work set aside earlier`,
    // A split's piece already in the queue, whose own work kept the split demo's out (#2368), or, `repaired`,
    // a repaired demo that Add its repair found there (#1735).
    queuedPieceBehindLog: (time, player, piece, parts, work, repaired = false) => `[${repaired ? 'repair' : 'split'}]   ${time} ${player}: ${piece} was already in the queue and kept its own ${ownPartNames(parts)}. The ${repaired ? 'damaged' : 'split'} demo had: ${work}`,
    queuedPieceClipRangeLog: (time, player, piece, clip, repaired = false) => `[${repaired ? 'repair' : 'split'}]   ${time} ${player}: the clip captured on the ${repaired ? 'damaged' : 'split'} demo has ${killsText(clip)}, not the Kill Range ${piece} kept`,
    queuedPieceOwnClipRangeLog: (time, player, piece, clip, repaired = false) => `[${repaired ? 'repair' : 'split'}]   ${time} ${player}: the clip captured in ${piece} has ${killsText(clip)}, not the Kill Range of the ${repaired ? 'damaged' : 'split'} demo it has now`,
    queuedPieceStatusLog: (time, player, piece, { status, byHand, now }, repaired = false) => `[${repaired ? 'repair' : 'split'}]   ${time} ${player}: its status in ${piece} was ${status}${byHand ? ', set by hand' : ''}, and is now ${now}, as a capture or render had set it on the ${repaired ? 'damaged' : 'split'} demo`,
    queuedPieceNote: (n, repaired = false) => (n > 0
      ? ` On ${counted(n, 'highlight', 'highlights')} ${repaired ? 'the repaired demo' : 'a piece'} already in the queue kept its own work over the ${repaired ? 'damaged' : 'split'} demo's; View Logs says what was left behind.`
      : ''),
    // The user chose the split or damaged demo's work over that piece's or repaired demo's own.
    queuedPieceReplacedLog: (time, player, piece, parts, work, repaired = false) => `[${repaired ? 'repair' : 'split'}]   ${time} ${player}: the ${repaired ? 'damaged' : 'split'} demo's work replaced the ${lostPartNames(parts)} of ${piece}, as chosen. It had: ${work}`,
    queuedPieceClipLog: (time, player, piece, { status, byHand, now }, repaired = false) => `[${repaired ? 'repair' : 'split'}]   ${time} ${player}: its status on the ${repaired ? 'damaged' : 'split'} demo was ${status}${byHand ? ', set by hand' : ''}, and stays ${now}, as a capture or render had set it in ${piece}`,
    queuedPieceReplacedNote: (n, repaired = false) => (n > 0
      ? ` On ${counted(n, 'highlight', 'highlights')} it replaced what ${repaired ? 'the repaired demo' : 'a piece'} already in the queue had, as you chose; View Logs says what that was.`
      : ''),
    // The question whose work to use there (queue_marks_question.js, #1735):
    // `stays` are the names of the pieces or repaired demo, or queued copies of
    // them (#2444), `leaves` the demo they replace. All were queued, so all go
    // by name.
    MARKS_QUESTION_TITLE: 'Whose marks to use?',
    marksQuestion: (n, stays, leaves, again = false) => `${again ? 'Something changed while you were choosing, so please look again. ' : ''}${nameList(stays)} ${plural(stays.length, 'was already in the queue and takes', 'were already in the queue and take')} the place of ${leaves}. ${counted(n, 'highlight has', 'highlights have')} a different mark, Kill Range, clip name, status or tick on each. Which do you want to use?`,
    marksUse: (names) => `Use ${nameList(names)}'s`,
    marksOf: (name, work) => `${name}: ${work}`,
    MARKS_QUESTION_FOOTER: 'Either way, notes are joined and what only one of them has is kept. Cancel leaves both rows as they are.',
    marksCancelled: (name) => `${name} stays in the queue with its marks: nothing was put in its place.`,
    marksAnswerLog: (stays, leaves, n, answer) => `[queue] ${nameList(stays)}, in the queue already, and ${leaves} differ on ${counted(n, 'highlight', 'highlights')}; ${MARKS_ANSWERS[answer]?.(stays, leaves) ?? 'not answered: one of them left the queue, or its file went missing'}`,
    marksAskedAgainLog: (stays, leaves) => `[queue] ${nameList(stays)} and ${leaves}: what differs changed while the question whose marks to use was open, asking again`,
    OFFER_TITLE: 'Copies of the same recording',
    offerMessage: (n) => (n === 1
      ? '1 demo is a copy of another: all its highlights are in a demo that stays. Remove it from the project?'
      : `${n} demos are copies of others: all their highlights are in demos that stay. Remove them from the project?`),
    // Each entry's two lines: the copy that goes, and the demo(s) that stay
    // with its highlights. `kept` is `[{ folder, name }]`, `name` null when the
    // kept copy has the same file name.
    offerRemoveLine: (folder, missing) => `Remove: ${folder}${missing ? ' (its file is missing)' : ''}`,
    offerKeepLine: (kept, highlights) => `Keep: ${nameList(kept.map(({ folder, name }) => (name ? `${name} in ${folder}` : `${folder} (same name)`)))}`
      + ` · ${highlights === 1 ? 'its 1 highlight is there' : `all ${highlights} highlights are there`}`,
    offerPathsTitle: (path, keptPaths) => `Remove: ${path}\n${keptPaths.map((p) => `Keep: ${p}`).join('\n')}`,
    OFFER_FOOTER: "Your marks, notes, Kill Ranges, ticks, clip names and statuses move to the demo that stays. No file is deleted. If you keep them, you won't be asked about these again.",
    OFFER_REMOVE: 'Remove from project',
    OFFER_KEEP: 'Keep them',
    KEPT_TOAST: "Kept. You won't be asked about these copies again in this project.",
    removedToast: (n, work) => `Removed ${n} ${n === 1 ? 'copy' : 'copies'} from the project; no file was deleted.${workNote(work)}`,
    // Switch, on the Demos page, for a demo with a better copy in the project (#1584).
    KEPT_ONE_TOAST: "Kept. You won't be told about its other copy again in this project.",
    switchedToast: (name, { marks, notes, more, ...work }) => `Switched to ${name}.${more > 0 ? ` It has ${counted(more, 'more highlight', 'more highlights')}.` : ''}`
      + cameAlong({ marks, notes, moved: work.moved }) + workNote({ ...work, moved: 0 }),
    SWITCH_NOTHING: "Nothing was switched: the project doesn't have a better copy of this demo any more.",
    SWITCH_HELD: 'Not now: a batch or a review is using these demos. You can switch once it has ended.',
    SWITCH_IN_JOB: 'Not now: this demo is being split or repaired. You can switch once that has ended.',
    SWITCH_UNREAD: "Nothing was switched: DoD Studio couldn't look at the other copy's file.",
    switchGone: (name) => `Nothing was switched: the file of ${name} is gone, or changed since it was scanned.`,
    // For a better copy that was outside the project, once it was scanned.
    switchNotBetter: (name, damaged) => `Nothing was switched: ${name} turned out ${damaged ? 'to be damaged too' : 'not to be better than this demo'}, so it wasn't added.`,
    switchNotScanned: (name) => `Nothing was switched: the scan didn't add ${name}.`,
    switchHasItAlready: (name, row, missing) => `Nothing was switched: ${name} is the same demo as ${row} in the project${missing ? ', whose file is missing' : ''}.`,
    switchDemoGone: (name) => `Nothing was switched: the demo left the project while ${name} was scanned, so ${name} wasn't added.`,
    SWITCH_CANCELLED: 'Nothing was switched: the scan was cancelled.',
    switchLacksWork: (name, better) => `Nothing was switched: ${name} holds marks or notes from an earlier scan on highlights that ${better} doesn't have.`,
    SWITCH_UNDO_HELD: 'Not now: a batch, a review, a split or a repair is using these demos. Press Undo once it has ended.',
    SWITCH_UNDO_GONE: "It can't be undone any more: the demos in the project changed.",
    switchedLog: (path, better) => `[copies] switched on the Demos page: ${path} left the project for ${better}`,
    switchUndoneLog: (path, better) => `[copies] switch undone: ${path} is back beside ${better}, with the work as it was`,
    switchRefusedLog: (path, why) => `[copies] ${path} not switched: ${why}`,
    HELD_TOAST: "Nothing was removed: a batch or a review is using these demos. You'll be asked again when the project is next opened.",
    OFFER_NOTHING_TOAST: 'Nothing was removed: the demos or their files changed while the question was open.',
    // The activity log.
    settledLog: (leftOut, replaced, ms) => `[copies] of the demos just added, ${leftOut} left out as copies; ${replaced} already in the project replaced (${ms} ms)`,
    leftOutLog: (path, highlights, keepers, worked) => `[copies] not added: ${path}, its ${highlightsAllIn(highlights)} ${nameList(keepers)}${movedNote(worked)}`,
    leftOutRestLog: (entries) => `[copies] also not added: ${entries.map(({ name, keepers }) => `${name} (in ${nameList(keepers)})`).join(', ')}`,
    cutOffLog: (entries) => `[copies] not added, as copies cut off before their end: ${entries.map(({ name, keepers }) => `${name} (of ${keepers[0]})`).join(', ')}`,
    replacedLog: (path, highlights, keepers, worked) => `[copies] replaced: ${path}, its ${highlightsAllIn(highlights)} ${nameList(keepers)}${movedNote(worked)}`,
    removedLog: (path, highlights, keepers, worked) => `[copies] removed from the project: ${path}, its ${highlightsAllIn(highlights)} ${nameList(keepers)}${movedNote(worked)}`,
    behindLog: (time, player, keeper, parts, work) => `[copies]   ${time} ${player}: ${keeper} kept its own ${partNames(parts)}. The copy that left had: ${work}`,
    // Two copies that left had different marks, and the staying highlight none (#1590).
    marksDifferLog: (time, player, keeper, given) => `[copies]   ${time} ${player}: no mark put on ${keeper}, nor the tick of a marked copy, as the copies were marked differently: ${given.map(({ name, mark }) => `${mark} in ${name}`).join(', ')}`,
    overruledLog: (time, player, keeper, { status, byHand, now, clip }) => `[copies]   ${time} ${player}: the status in ${keeper} was ${status}${byHand ? ', set by hand' : ''}, and is now ${now}, as in the copy that left${clip ? `, with the Kill Range of its clip: ${killsText(clip)} instead of every kill` : ''}`,
    clipRangeBehindLog: (time, player, keeper, clip) => `[copies]   ${time} ${player}: the clip from the copy that left has ${killsText(clip)}, not the Kill Range ${keeper} kept`,
    savedGaveWayLog: (time, player, keeper, parts, work) => `[copies]   ${time} ${player}: the project's work replaced the ${savedPartNames(parts)} saved earlier for ${keeper}. Saved was: ${work}`,
    identicalLeftOutLog: (n, copy, original) => `[copies] ${n} identical cop${n === 1 ? 'y' : 'ies'} of a demo that was itself left out or replaced, not added (${copy}, the same file as ${original}${n === 1 ? '' : ', first'})`,
    offerLog: (n, ms) => `[copies] asking whether to remove ${counted(n, 'demo', 'demos')} that ${plural(n, 'is a copy', 'are copies')} of others (${ms} ms)`,
    offerChangedLog: (n) => `[copies] ${n} of them no longer covered by the time the question was answered: left in`,
    keptLog: (n) => `[copies] kept ${counted(n, 'demo', 'demos')} that ${plural(n, 'is a copy', 'are copies')} of others; not asked about again in this project`,
    OFFER_STALE_LOG: '[copies] the question about copies was answered after another project took their place: nothing kept or removed',
    HELD_LOG: '[copies] not asking about copies in this project now: a batch or a review may still use their highlights',
    busyStayLog: (paths) => `[copies] staying while a Split or Repair of them runs, whatever copy holds their highlights: ${paths.join(', ')}`,
    HELD_AFTER_YES_LOG: '[copies] no copy removed: a batch or a review that started while the question was open may still use their highlights',
    DISK_UNREAD_LOG: "[copies] could not check the copies' files on disk: no demo was left out or removed",
    failedLog: (err) => `[copies] could not look for copies among the demos just added: ${err}`,
  },
};
