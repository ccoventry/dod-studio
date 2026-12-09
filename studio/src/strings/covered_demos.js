// strings/covered_demos.js: the app's text for demos that are copies of others in the project.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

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

/** What each part of a highlight's work (covered_demo_work.js's WORK) is called. */
const WORK_PART_NAMES = { mark: 'Review mark', range: 'Kill Range', clipName: 'clip name', status: 'status', tick: 'Skip mark over the tick' };

const movedNote = (worked) => (worked > 0 ? `; moved the work on ${worked} of them` : '');

export const COVERED_DEMOS_STRINGS = {
  // Demos that are copies of others in the project (#1963, queue_covered_demos.js).
  // Each `entries` item is `{ name, keepers }`: the copy's name, and the names
  // of the demos its highlights are in.
  COVERED_DEMOS: {
    LOOKING: 'Looking for copies of the same recording…',
    leftOutToast: (entries) => (entries.length === 1
      ? `${entries[0].name} wasn't added: all its highlights are in ${nameList(entries[0].keepers)}.`
      : `${entries.length} demos weren't added, because all their highlights are in another copy: ${firstFew(entries, ({ name, keepers }) => `${name} (in ${nameList(keepers)})`)}.`),
    replacedToast: (entries, hadWork) => (entries.length === 1
      ? `${nameList(entries[0].keepers)} replaced ${entries[0].name} in the project: it's the same recording, with all the same highlights.`
      : `${entries.length} demos in the project were replaced by the copies you added: ${firstFew(entries, ({ name, keepers }) => `${name} (now ${nameList(keepers)})`)}.`)
      + (hadWork ? ' Your work on them moved over.' : ''),
    OFFER_TITLE: 'Copies of the same recording',
    offerMessage: (n) => (n === 1
      ? '1 demo is a copy of another: all its highlights are in a demo that stays. Remove it from the project?'
      : `${n} demos are copies of others: all their highlights are in demos that stay. Remove them from the project?`),
    offerHeldIn: (highlights, keepers) => `${highlights === 1 ? 'Its 1 highlight is' : `All ${highlights} highlights are`} in ${nameList(keepers)}`,
    OFFER_FILE_MISSING: 'its file is missing',
    // A multi-map demo whose later maps have no Split Maps piece in the project.
    offerLaterMaps: (maps) => `it also recorded ${nameList(maps)}, which no demo that stays has`,
    OFFER_FOOTER: "Your marks, notes, Kill Ranges, ticks, clip names and statuses move to the demo that stays. The files stay on disk. If you keep them, you won't be asked about these again.",
    OFFER_REMOVE: 'Remove from project',
    OFFER_KEEP: 'Keep them',
    KEPT_TOAST: "Kept. You won't be asked about these copies again in this project.",
    removedToast: (n) => `Removed ${n} ${n === 1 ? 'copy' : 'copies'} from the project. Your work moved to the demos that stayed, and the files are still on disk.`,
    OFFER_NOTHING_TOAST: 'Nothing was removed: the demos or their files changed while the question was open.',
    // The activity log.
    settledLog: (leftOut, replaced, ms) => `[copies] of the demos just added, ${leftOut} left out as copies; ${replaced} already in the project replaced (${ms} ms)`,
    leftOutLog: (path, highlights, keepers, worked) => `[copies] not added: ${path}, its ${highlights} highlight(s) are all in ${nameList(keepers)}${movedNote(worked)}`,
    replacedLog: (path, highlights, keepers, worked) => `[copies] replaced: ${path}, its ${highlights} highlight(s) are all in ${nameList(keepers)}${movedNote(worked)}`,
    removedLog: (path, highlights, keepers, worked) => `[copies] removed from the project: ${path}, its ${highlights} highlight(s) are all in ${nameList(keepers)}${movedNote(worked)}`,
    behindLog: (time, player, keeper, parts, work) => `[copies]   ${time} ${player}: ${keeper} kept its own ${nameList(parts.map((p) => WORK_PART_NAMES[p]))}. The copy that left had: ${work}`,
    identicalLeftOutLog: (n, copy, original) => `[copies] ${n} identical cop${n === 1 ? 'y' : 'ies'} of a demo that was itself left out or replaced, not added (${copy}, the same file as ${original}${n === 1 ? '' : ', first'})`,
    offerLog: (n, ms) => `[copies] asking whether to remove ${n} demo(s) that are copies of others (${ms} ms)`,
    offerChangedLog: (n) => `[copies] ${n} of them no longer covered by the time the question was answered: left in`,
    keptLog: (n) => `[copies] kept ${n} demo(s) that are copies of others; not asked about again in this project`,
    HELD_LOG: '[copies] not asking about copies in this project now: a batch or a review may still use their highlights',
    DISK_UNREAD_LOG: "[copies] could not check the copies' files on disk: no demo was left out or removed",
    failedLog: (err) => `[copies] could not look for copies among the demos just added: ${err}`,
  },
};
