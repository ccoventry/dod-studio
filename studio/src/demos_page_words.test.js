// The new look's words for today's texts on its Demos page (strings/demos_page.js,
// INSTEAD): each stands in for one that is there, and today's come back.
import { afterEach, beforeEach, describe, it, expect } from 'vitest';
import { sayInstead } from './instead_words.js';
import { STRINGS } from './strings.js';

const { INSTEAD } = STRINGS.DEMOS_PAGE;
const swapped = Object.entries(INSTEAD).flatMap(([area, texts]) => Object.keys(texts).map((key) => [area, key]));
const texts = () => swapped.map(([area, key]) => STRINGS[area][key]);
const TICKS = [
  ['WORKSPACE', 'rowCheckLabel'], ['WORKSPACE', 'headingCheckLabel'], ['MAIN', 'CLEAR_SELECTED_TITLE'], ['MAIN', 'CLEAR_SELECTED_ANYWAY'],
  ['MAIN', 'NO_DEMOS_SELECTED'], ['MAIN', 'allSelectedHiddenToast'], ['MAIN', 'hiddenCheckedNote'], ['MAIN', 'removeSelectedConfirm'],
];
const said = (area, key) => {
  const text = STRINGS[area][key];
  return typeof text === 'function' ? text(2, '') : text;
};

describe('the Demos page\'s words in the new look', () => {
  it('say tick where today\'s say select, and today\'s are back after', () => {
    const today = texts();
    TICKS.forEach(([area, key]) => expect(said(area, key)).toMatch(/select/i));
    const back = sayInstead(INSTEAD);
    TICKS.forEach(([area, key]) => {
      expect(said(area, key)).toMatch(/tick/i);
      expect(said(area, key)).not.toMatch(/select/i);
    });
    back();
    expect(texts()).toEqual(today);
  });
});

// From the catalog, where the app says them: a text that asks it for today's gets itself.
describe('the Demos page\'s words, said from the catalog', () => {
  let back;
  beforeEach(() => { back = sayInstead(INSTEAD); });
  afterEach(() => back());

  it('write a big number with commas, and a count of one as one', () => {
    const { groupHeader } = STRINGS.WORKSPACE;
    const { startedToast } = STRINGS.REVIEW;
    expect(groupHeader('dod_anzio', 1, 9327)).toBe('dod_anzio · 1 demo, 9,327 highlights');
    expect(startedToast(43053, false, 0)).toBe('Reviewing 43,053 highlights in Day of Defeat.');
    expect(startedToast(1, true, 1)).toBe('Reviewing 1 highlight in Day of Defeat (starting the game). 1 older highlight needs a rescan first.');
    expect(STRINGS.MAIN.removeSelectedConfirm(1, '')).toBe('Remove 1 ticked demo from the list?');
    expect(STRINGS.MAIN.hiddenCheckedNote(1)).toBe(' (1 other ticked demo hidden by the search or the filters stays in the list)');
  });

  it('write every other count of the page with commas too', () => {
    const { MAIN, REVIEW, MISSING_DEMOS, QUEUE_ATTENTION, CAPTURE, CAPTURE_CONFIG, WINDOWS_DRIVE, ENTITY_LIMIT } = STRINGS;
    const n = 1204;
    const all = {
      done: MAIN.scanDoneLine('4 s', { added: n, rescanned: n, unchanged: n, leftOut: n, replaced: n }),
      cancelled: MAIN.scanCancelledLine('4 s', n),
      skipped: MAIN.skippedStatusSuffix(n),
      testDemos: MAIN.testDemosStatusSuffix(n),
      opened: MAIN.projectOpenedLine(n),
      looking: MAIN.lookingForMissingDemos(n),
      complete: MAIN.scanCompleteToast(n, n),
      cancelledToast: MAIN.scanCancelledToast(n),
      removed: MAIN.removedSelectedToast(false, n, ''),
      removeAll: MAIN.removeAllConfirm(n, ''),
      cleared: MAIN.clearedAllToast(false, n, ''),
      tracked: MAIN.clearSummaryTracked('removes', n, n),
      untracked: MAIN.clearSummaryUntracked('removes', n),
      scope: MAIN.filterScopeNote(n, n),
      removedUntracked: MAIN.removedUntrackedToast(n, '', ''),
      kept: MAIN.keptWithTrackedWork(n),
      older: REVIEW.startedToast(5, false, n),
      noLikely: REVIEW.noLikelyLeft(n),
      keptTitle: STRINGS.LIKELY_KEEPS.keptTitle(n, n),
      loaded: MAIN.loadedDemosToast(n),
      attention: QUEUE_ATTENTION.barText(n, { damaged: n }),
      removeFromAttention: QUEUE_ATTENTION.removeAllConfirm(n, n),
      result: MISSING_DEMOS.result({ back: n, moved: n, missing: n }),
      othersSkipped: MISSING_DEMOS.othersSkipped(n, 'a project is opening'),
      samePlace: MISSING_DEMOS.samePlace(n, n),
      useLabel: MISSING_DEMOS.useLabel(n, n),
      entities: ENTITY_LIMIT.badgeTitle(n, n),
      poolFree: MAIN.exportPoolFree('1204.5'),
      required: CAPTURE_CONFIG.footerRequiredSpace('1204.90'),
      noneUsable: WINDOWS_DRIVE.noneUsableWarning('1204.90', '1204.90', n),
      someUsable: WINDOWS_DRIVE.someUsableWarning('1204.90', '1204.90', '1204.90', n),
      keptFree: WINDOWS_DRIVE.keptFreeNote(n),
    };
    ['insufficientSpaceWarning', 'insufficientSpaceMakesRoom', 'insufficientSpaceRendersMakeRoom', 'insufficientDiskSpaceToast']
      .forEach((key) => { all[key] = CAPTURE[key]('1204.90', '1204.90'); });
    ['line', 'checking', 'searching', 'searchingNear', 'checkingFound', 'onlineOnlyNote', 'damagedFoundNote',
      'foundNote', 'othersOnlineOnly', 'othersStillOnlineOnly', 'movedMessage'].forEach((key) => { all[key] = MISSING_DEMOS[key](n); });
    Object.entries(all).forEach(([what, text]) => {
      expect(text, what).toContain('1,204');
      expect(text, what).not.toMatch(/\d{4}/);
    });
    expect(ENTITY_LIMIT.ANNIVERSARY_HINT).toContain('allows 1,024 and');
    // A demo's name keeps its date.
    const oneRow = { name: '2026-09-07_match.dem' };
    expect(MISSING_DEMOS.result({ ...oneRow, missing: 1 })).toBe('2026-09-07_match.dem is still missing.');
    expect(MISSING_DEMOS.result({ ...oneRow, back: 1 })).toBe('2026-09-07_match.dem is back.');
    expect(MISSING_DEMOS.result({ ...oneRow, moved: 1 })).toBe('2026-09-07_match.dem was found in its new place.');
  });

  it('say damage alone in plain words, and anything more as today without its sign', () => {
    const { barText } = STRINGS.QUEUE_ATTENTION;
    expect(barText(1, { repair: 1 })).toBe('1 demo is damaged');
    expect(barText(1204, { repair: 1204 })).toBe('1,204 demos are damaged');
    expect(barText(2, { repair: 1, group: 1 })).toBe('2 demos need attention: 1 damaged · 1 to group');
    expect(barText(1204, { maps: 1204 })).toBe('1,204 demos need attention: 1,204 maps needed');
  });

  it('call the queue the list in menus, questions and toasts, and leave the log alone', () => {
    const { CONTEXT_MENU, DEMO_GROUPS, WORKSPACE, MAIN, REVIEW, REPAIR, QUEUE_ATTENTION } = STRINGS;
    expect(CONTEXT_MENU.REMOVE).toBe('Remove from List');
    expect(DEMO_GROUPS.MENU_REMOVE_GROUP).toBe('Remove all parts from List');
    expect(DEMO_GROUPS.removeGroupConfirm(3)).toMatch(/^Remove all 3 parts from the list\?/);
    expect(MAIN.QUEUE_ALREADY_EMPTY).toBe('The list is already empty.');
    expect(MAIN.clearedAllToast(false, 2, '')).toBe('Cleared 2 demos from the list.');
    expect(REVIEW.NOTHING_TO_REVIEW).toMatch(/^The Demos list shows no demos/);
    expect(REPAIR.queueButtonTitle('1:00')).toContain('takes its place in the list');
    expect(WORKSPACE.removeWhileSplitRefused('a.dem')).toContain('stays in the list');
    // A window with a list of its own names the page's.
    expect(QUEUE_ATTENTION.REMOVE_ALL_TITLE).toContain('out of the Demos list and the project');
    Object.values(INSTEAD).forEach((area) => {
      Object.entries(area).forEach(([key, text]) => {
        expect(key).not.toMatch(/log$/i);
        if (typeof text === 'string') expect(text).not.toMatch(/\bqueue\b/i);
      });
    });
  });

  it('reach the texts of a question with a title and a message', () => {
    expect(STRINGS.REPAIR.repairFirstOffer(1, 1, false, 1).message).toContain('add it to the list again');
    expect(STRINGS.SAME_HIGHLIGHT.undoGone('a', 'b')).toContain('the list changed since');
    expect(STRINGS.HIGHLIGHTS_SIDE.INSTEAD.SAME_HIGHLIGHT.CHECKBOX_TITLE).toContain('in the list has this highlight');
    expect(STRINGS.BATCH_CATCH_UP.NOTHING_TO_MARK).toContain('are in the open project, or');
  });

  it('never change a demo\'s name, a path or a heading', () => {
    const { WORKSPACE } = STRINGS;
    expect(WORKSPACE.removeDemoConfirm('from the queue.dem')).toMatch(/^Remove "from the queue\.dem" from the list\?/);
    expect(WORKSPACE.missingBadgeTitle('D:/the queue/a.dem')).toContain('D:/the queue/a.dem');
    expect(WORKSPACE.groupHeader('The queue', 1, 2)).toBe('The queue · 1 demo, 2 highlights');
    // Nor cut one that just fits.
    const fits = `the Queue ${'x'.repeat(70)}`;
    expect(WORKSPACE.groupHeader(fits, 1, 2)).toBe(`${fits} · 1 demo, 2 highlights`);
  });

  it('cut a player\'s many names in a heading, never its counts', () => {
    const heading = STRINGS.WORKSPACE.groupHeader('an old name / '.repeat(20), 3, 12);
    expect(heading.length).toBeLessThan(115);
    expect(heading).toMatch(/… · 3 demos, 12 highlights$/);
    // Never through the middle of a character.
    expect(STRINGS.WORKSPACE.groupHeader(`${'x'.repeat(79)}😀 name`, 1, 1)).toContain('x😀…');
  });
});
