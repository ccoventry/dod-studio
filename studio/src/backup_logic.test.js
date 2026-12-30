import { describe, it, expect } from 'vitest';
import { STRINGS } from './strings.js';
import {
  afterCompare, afterCopy, backupTotals, compareProgressView, compareResultLine, copyNote, copyProgressView,
  afterCompareJob, copyQuestion, copyResultLine, demoState, demosToCompare, countToReadAgain, demosToCopy, demosToReadAgain, goneSince, lastReadOn, listedDemos, notCheckedLine, roomLine, scanProgressView, stateTitle, targetFolder, wentBadNote,
} from './backup_logic.js';

const MB = 1024 * 1024;
const whys = (demo) => (demo.no_backup ?? []).map((c) => c.why);
const demo = (path, copies = [], more = {}) => ({
  path, size_bytes: 100 * MB, copies, in_cloud: false, unreadable: false, ...more,
});
const ends = { path: 'E:\\b\\x.dem', likeness: 'ends' };
const whole = { path: 'E:\\b\\w.dem', likeness: 'whole' };
const bySize = { path: 'G:\\b\\x.dem', likeness: 'size_only' };

describe('a demo\'s state (#1331)', () => {
  it('is the surest of its copies, and backed up only with one compared whole', () => {
    expect(demoState(demo('a', [bySize]))).toBe('size');
    expect(demoState(demo('a', [bySize, ends]))).toBe('ends');
    expect(demoState(demo('a', [bySize, ends, whole]))).toBe('whole');
    expect(STRINGS.BACKUPS.STATE).toMatchObject({ ends: 'Looks backed up', whole: 'Backed up' });
    expect(demoState(demo('a'))).toBe('missing');
    expect(demoState(demo('a', [], { unreadable: true }))).toBe('unreadable');
  });

  it('lists what needs doing first and keeps the found order within a state', () => {
    const demos = [demo('w', [whole]), demo('a', [ends]), demo('b'), demo('c', [bySize]), demo('d'), demo('e', [], { unreadable: true })];
    expect(listedDemos(demos).map((d) => d.path)).toEqual(['b', 'd', 'e', 'c', 'a', 'w']);
  });

  it('copies the missing ones only, never one it could not read or that looks backed up', () => {
    const demos = [demo('a', [bySize]), demo('b'), demo('e', [ends]), demo('c', [], { unreadable: true })];
    expect(demosToCopy(demos).map((d) => d.path)).toEqual(['b']);
    expect(demosToCopy(demos, true).map((d) => d.path)).toEqual(['a', 'b']);
  });

  it('never counts a size match, or one by its ends, as a sure backup', () => {
    const demos = [demo('a', [whole]), demo('e', [ends]), demo('b', [bySize]), demo('c'), demo('d', [], { unreadable: true })];
    expect(backupTotals(demos)).toEqual({ total: 5, backedUp: 1, looks: 1, sizeOnly: 1, inDoubt: 0, missing: 1, unreadable: 1, wentBad: 0 });
    const S = STRINGS.BACKUPS;
    expect(S.footer(backupTotals(demos))).toBe("Demos checked: 5 | Backed up: 1 | Looks backed up: 1 | Size match: 1 | Not backed up: 1 | Couldn't be read: 1");
    expect(S.checked(backupTotals(demos))).toBe("5 demos: 1 backed up, 1 not backed up, 1 looks backed up, 1 size match, 1 couldn't be read.");
    expect(S.copyNothing({ sizeOnly: 1, looks: 2 })).toMatch(/1 is matched by size only/);
    expect(S.copyNothing({ sizeOnly: 0, looks: 2 })).toMatch(/2 only look backed up\. Compare them in full/);
    expect(S.copyNothing({ sizeOnly: 0, looks: 0 })).toBe('Every demo that could be read has a backup.');
    expect(S.copyNothing({ sizeOnly: 0, looks: 0, wentBad: 1 })).toBe('Nothing else to copy. 1 demo went bad (see the list): once it is repaired, compare it in full.');
    expect(S.copyNothing({ sizeOnly: 2, looks: 0, wentBad: 1 })).toMatch(/^1 demo went bad \(see the list\): once it is repaired, compare it in full\. Every other demo that could be read has a match, but 2 are matched by size only.* Tick the box/);
    expect(S.copyNothing({ sizeOnly: 0, looks: 2, wentBad: 1 })).toMatch(/^1 demo went bad .* Every other demo .*2 only look backed up/);
  });

  it('says which copies were compared whole', () => {
    expect(stateTitle(demo('a', [bySize, whole]))).toMatch(/^Every byte of the copy was the same\. .* not damage in its middle/);
    const at = Date.UTC(2026, 11, 24, 12) / 1000;
    const day = new Date(at * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' });
    expect(stateTitle(demo('a', [{ ...whole, read_whole_at: at }]))).toContain(`Every byte of the copy was the same as of ${day}. `);
    expect(stateTitle(demo('a', [ends]))).toMatch(/middle was not compared/);
    expect(stateTitle(demo('a', [bySize]))).toMatch(/^Matched by size only/);
  });
});

describe('a match that may be the demo itself', () => {
  const itself = { ...whole, may_be_demo: true };

  it('is no backup, however alike it is, and is copied', () => {
    const doubt = demo('a', [itself]);
    expect(demoState(doubt)).toBe('doubt');
    expect(stateTitle(doubt)).toMatch(/may be this demo itself/);
    expect(demosToCopy([doubt])).toEqual([doubt]);
    expect(backupTotals([doubt])).toMatchObject({ backedUp: 0, inDoubt: 1 });
    expect(STRINGS.BACKUPS.footer(backupTotals([doubt]))).toBe('Demos checked: 1 | Backed up: 0 | Not sure: 1 | Not backed up: 0');
    // Another copy settles it.
    expect(demoState(demo('a', [itself, whole]))).toBe('whole');
    expect(demoState(demo('a', [itself, ends]))).toBe('ends');
    expect(demoState(demo('a', [itself, bySize]))).toBe('size');
  });
});

describe('what the check could not look at', () => {
  const scan = (more) => ({ missing_folders: [], missing_backups: [], left_out: [], unread_backups: [], ...more });

  it('is named, the first few of each kind', () => {
    expect(notCheckedLine(scan())).toBe('');
    expect(notCheckedLine(scan({ missing_folders: ['D:\\Old'], missing_backups: ['F:\\usb'], left_out: ['a', 'b', 'c', 'd', 'e'], unread_backups: ['E:\\b\\x.dem'] }))).toBe(
      "Not connected, so not checked: D:\\Old, F:\\usb. Not looked in (links, or folders Studio can't open): a, b, c and 2 more. Couldn't be read, so not counted as backups: E:\\b\\x.dem.",
    );
  });

  it('is told apart from a backup folder unplugged since', () => {
    const states = [{ path: 'E:\\b', exists: false }, { path: 'F:\\usb', exists: false }, { path: 'G:\\b', exists: true }];
    expect(goneSince(scan({ missing_backups: ['F:\\usb'] }), states)).toEqual(['E:\\b']);
  });
});

describe('what there is to copy', () => {
  const target = (free_bytes, kept_free_bytes = 0) => ({ path: 'E:\\b', exists: true, free_bytes, kept_free_bytes });

  it('says how much there is and how much room', () => {
    const demos = [demo('a'), demo('b')];
    expect(roomLine(demos, target(300 * MB))).toBe('200.0 MB to copy, 300.0 MB free.');
    expect(roomLine(demos, target(150 * MB))).toBe('200.0 MB to copy, and only 150.0 MB free: Studio copies what fits and leaves 0.0 MB free.');
    // What Studio keeps free counts too: each of these copies would be refused.
    expect(roomLine(demos, target(300 * MB, 1024 * MB))).toBe('200.0 MB to copy, and only 300.0 MB free: Studio copies what fits and leaves 1.00 GB free.');
    expect(roomLine(demos, target(null))).toBe('200.0 MB to copy.');
    expect(roomLine([], target(1))).toBe('');
    expect(roomLine(demos, null)).toBe('');
  });

  it('asks only before a download or with a backup folder the check did not look in', () => {
    expect(copyQuestion([demo('a')], [])).toBe('');
    expect(copyQuestion([demo('a', [], { in_cloud: true })], [])).toBe(
      '1 demo (100.0 MB) is only in the cloud, so backing it up downloads it first. Back up anyway?',
    );
    expect(copyQuestion([demo('a')], ['F:\\usb'])).toBe(
      "The check didn't look in F:\\usb, which wasn't connected, so demos that are only backed up there get another copy. Back up anyway?",
    );
  });

  it('goes to the picked folder while it is connected, else to the first that is', () => {
    const states = [
      { path: 'F:\\usb', exists: false }, { path: 'E:\\b', exists: true }, { path: 'G:\\b', exists: true },
    ];
    expect(targetFolder(states, 'G:\\b').path).toBe('G:\\b');
    expect(targetFolder(states, 'F:\\usb').path).toBe('E:\\b');
    expect(targetFolder(states.slice(0, 1), '')).toBe(null);
  });
});

describe('the progress lines', () => {
  it('slides while folders are listed, then counts the demos', () => {
    expect(scanProgressView(null).indeterminate).toBe(true);
    expect(scanProgressView({ folders: 1, total: 0, done: 0 })).toEqual({ indeterminate: true, text: 'Looking for demos: 1 folder read' });
    expect(scanProgressView({ folders: 9, total: 4, done: 1 })).toEqual({ pct: 25, text: 'Comparing demos: 1 / 4' });
  });

  it('says which demo is copied or checked, and how far the whole job is', () => {
    const p = { step: 'copying', file: 'a.dem', demo: 2, demos: 3, done_bytes: 50 * MB, total_bytes: 200 * MB };
    expect(copyProgressView(p)).toEqual({ pct: 25, text: 'Copying 2 of 3: 50.0 MB of 200.0 MB' });
    expect(copyProgressView({ ...p, step: 'checking' }).text).toBe('Checking the copy of 2 of 3: 50.0 MB of 200.0 MB');
    expect(copyProgressView({ ...p, step: 'comparing' }).text).toBe('Comparing 2 of 3 with a file that is already there');
    expect(copyProgressView({ ...p, total_bytes: 0 }).pct).toBe(0);
  });
});

describe('Compare in Full', () => {
  const other = { path: 'E:\\b\\y.dem', likeness: 'ends' };

  it('compares the demos that only look backed up, with the files they were matched with', () => {
    const itself = { ...ends, path: 'E:\\b\\self.dem', may_be_demo: true };
    const demos = [demo('a', [ends, other, bySize, itself]), demo('b', [whole, ends]), demo('c', [bySize]), demo('d')];
    expect(demosToCompare(demos)).toEqual([{ demo: 'a', copies: [ends.path, other.path] }]);
  });

  const result = (d, copy, found, more = {}) => ({ demo: d, copy: copy.path, found, read_whole_at: 5, why: found === 'same' ? null : `${copy.path} ${found}`, ...more });
  const report = (compared, more = {}) => ({ compared, failed: [], in_cloud: [], cancelled: false, stopped: null, ...more });

  it('turns a demo to backed up only for a copy that was the same, listed first', () => {
    const done = report([result('a', ends, 'different'), result('a', other, 'same')]);
    const [a, d] = afterCompare([demo('a', [bySize, ends, other]), demo('d', [ends])], done);
    // The day is the one the copy was read, not today.
    expect(a.copies).toEqual([{ ...other, likeness: 'whole', read_whole_at: 5 }, bySize]);
    expect([demoState(a), whys(a)]).toEqual(['whole', ['E:\\b\\x.dem different']]);
    expect(demoState(d)).toBe('ends');
  });

  it('offers a demo for a backup when its copy is damaged, unreadable or the demo itself', () => {
    for (const found of ['different', 'unreadable', 'the_demo']) {
      const [a] = afterCompare([demo('a', [ends])], report([result('a', ends, found)]));
      expect([demoState(a), whys(a)]).toEqual(['missing', [`E:\\b\\x.dem ${found}`]]);
      expect(demosToCopy([a])).toEqual([a]);
    }
    const [doubt] = afterCompare([demo('a', [ends])], report([result('a', ends, 'may_be_demo')]));
    expect([demoState(doubt), whys(doubt)]).toEqual(['doubt', []]);
  });

  it('asks before it downloads a demo whose copy turned out to be none', () => {
    const [a, b] = afterCompare([demo('a', [ends]), demo('b', [ends])], report([result('a', ends, 'unreadable'), result('b', ends, 'unreadable')], { in_cloud: ['a'] }));
    expect([a.in_cloud, b.in_cloud]).toEqual([true, false]);
    expect(copyQuestion([a, b], [])).toMatch(/^1 demo \(100\.0 MB\) is only in the cloud/);
  });

  it('never takes an answer it does not know for a sure copy', () => {
    const [a] = afterCompare([demo('a', [ends])], report([result('a', ends, undefined)]));
    expect(demoState(a)).toBe('ends');
  });

  it('keeps the reasons of two compares, and one that failed beside one that differed', () => {
    const failed = { failed: [{ path: 'a', why: 'y is in use' }] };
    const [once] = afterCompare([demo('a', [ends, other])], report([result('a', ends, 'different')], failed));
    expect([demoState(once), once.failed, once.no_backup.length]).toEqual(['ends', 'Not compared: y is in use', 1]);
    const [twice] = afterCompare([once], report([result('a', other, 'unreadable')]));
    expect([demoState(twice), twice.no_backup.length]).toEqual(['missing', 2]);
  });

  it('says beside each copy how sure it is, where the row does not', () => {
    const itself = { ...whole, may_be_demo: true };
    const all = demo('a', [whole, ends, bySize, itself]);
    expect(all.copies.map((c) => copyNote(all, c))).toEqual(['', 'Not compared in full', 'Matched by size only', 'May be this demo itself']);
    expect(copyNote(demo('a', [ends]), ends)).toBe('');
    // The doubtful one's day is no word on the demo.
    expect(stateTitle(demo('a', [{ ...itself, read_whole_at: 9 }, whole]))).toMatch(/^Every byte of the copy was the same\. /);
  });

  it('says what came of the job, however it ended', () => {
    const all = report([result('a', ends, 'same'), result('b', ends, 'different'), result('c', ends, 'unreadable'), result('d', ends, 'may_be_demo')], { failed: [{ path: 'e', why: 'x' }] });
    expect(compareResultLine(all, '2.1 s')).toBe('Compared in full in 2.1 s: 1 demo is backed up, 2 copies are no backup (see the list), 1 not sure, 1 demo not compared (see the list).');
    expect(compareResultLine({ ...all, cancelled: true }, '2.1 s')).toBe('Cancelled. The demos compared by then stay compared.');
    expect(compareResultLine({ ...all, stopped: 'E:\\b is gone.' }, '2.1 s')).toBe('E:\\b is gone. The demos compared by then stay compared.');
  });

  it('says how far it is', () => {
    expect(compareProgressView({ file: 'a.dem', demo: 2, demos: 3, done_bytes: 50 * MB, total_bytes: 200 * MB }))
      .toEqual({ pct: 25, text: 'Comparing 2 of 3 in full: 50.0 MB of 200.0 MB' });
    expect(compareProgressView(null).pct).toBe(0);
  });
});

describe('Read Backups Again', () => {
  const day = (at) => new Date(at * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' });
  const early = { ...whole, read_whole_at: 86400 * 400 };
  const late = { path: 'G:\\b\\w.dem', likeness: 'whole', read_whole_at: 86400 * 700 };

  it('takes each copy of each backed up demo, not only the sure ones', () => {
    const doubt = { ...late, may_be_demo: true };
    expect(demosToReadAgain([demo('a', [early, late, ends, bySize]), demo('b', [ends, bySize]), demo('c', [doubt]), demo('d', [early, doubt])]))
      .toEqual([{ demo: 'a', copies: [early.path, late.path, ends.path] }, { demo: 'd', copies: [early.path] }]);
    // Alike demos share theirs.
    expect(countToReadAgain([demo('a', [early, late]), demo('b', [early])])).toBe(2);
    expect(STRINGS.BACKUPS.againButton(1)).toBe('Read 1 Backup Again');
    expect(STRINGS.BACKUPS.againButton(3)).toBe('Read 3 Backups Again');
  });

  it('gives the latest day that a copy which counts was read', () => {
    expect(lastReadOn(demo('a', [early, late]))).toBe(day(late.read_whole_at));
    expect(lastReadOn(demo('a', [early, { ...late, may_be_demo: true }]))).toBe(day(early.read_whole_at));
    expect([lastReadOn(demo('a', [whole])), lastReadOn(demo('a', [{ ...ends, read_whole_at: 9 }])), lastReadOn(demo('a'))]).toEqual(['', '', '']);
  });

  it('says what came of it, however it ended, and how far it is', () => {
    const of = (found, copy = 'x', d = 'a') => ({ demo: d, copy, found });
    const report = { compared: [of('same'), of('same', 'y'), of('same', 'y', 'b'), of('different', 'z')], failed: [], in_cloud: [], cancelled: false, stopped: null };
    expect(compareResultLine(report, '8.7 s', true)).toBe("Read again in 8.7 s: 2 backups are still good, 1 copy can't be counted on (see the list).");
    expect(compareResultLine({ ...report, compared: [of('same')], failed: [{ path: 'b', why: 'x' }, { path: 'b', why: 'y' }] }, '1.0 s', true))
      .toBe('Read again in 1.0 s: 1 backup is still good, 2 files not read (see the list).');
    expect(compareResultLine({ ...report, compared: [of('same')], from_memory: 2, not_saved: true }, '1.0 s', true))
      .toBe("Read again in 1.0 s: 1 backup is still good. 2 files were read from Windows' memory: the drive takes no other read. Studio couldn't save what it found. Check the backups again before you close it.");
    expect(compareResultLine({ ...report, stopped: 'E:\\b is gone.' }, '1.0 s', true)).toBe("E:\\b is gone. What was read by then counts. 1 copy can't be counted on (see the list).");
    // A full compare says nothing of Windows' memory, and counts demos.
    const two = { ...report, compared: [], failed: [{ path: 'b', why: 'x' }, { path: 'b', why: 'y' }], from_memory: 2 };
    expect(compareResultLine(two, '1.0 s')).toBe('Compared in full in 1.0 s: 0 demos are backed up, 1 demo not compared (see the list).');
    expect(compareResultLine({ ...report, cancelled: true }, '1.0 s', true)).toBe("Cancelled. What was read by then counts. 1 copy can't be counted on (see the list).");
    expect(compareProgressView({ file: 'a.dem', demo: 2, demos: 3, done_bytes: 50 * MB, total_bytes: 200 * MB }, true).text)
      .toBe('Reading demo 2 of 3 and its backups again: 50.0 MB of 200.0 MB');
  });

  it('blames no backup of a demo that went bad, and never backs that demo up', () => {
    const [a] = afterCompare([demo('a', [early, late])], {
      compared: [early, late].map((c) => ({ demo: 'a', copy: c.path, found: 'demo_went_bad', read_whole_at: 5, why: 'Keep that copy.' })),
      failed: [], in_cloud: [], went_bad: ['a'], cancelled: false, stopped: null,
    });
    expect([demoState(a), whys(a), demosToCopy([a])]).toEqual(['missing', ['Keep that copy.', 'Keep that copy.'], []]);
    expect(backupTotals([a]).wentBad).toBe(1);
    expect([wentBadNote(a), stateTitle(a)]).toEqual(['', STRINGS.BACKUPS.WENT_BAD_TITLE]);
    const report = { compared: ['x', 'y'].map((copy) => ({ demo: 'a', copy, found: 'demo_went_bad' })), went_bad: ['a'], failed: [] };
    expect(compareResultLine(report, '1.0 s', true)).toBe('Read again in 1.0 s: 0 backups are still good, 1 demo went bad, so keep any backup of it (see the list).');
  });

  it('names a demo that went bad also when no backup was read after it', () => {
    const report = { compared: [], failed: [], in_cloud: [], went_bad: ['a'], cancelled: true, stopped: null };
    const [cut] = afterCompare([demo('a', [early])], report);
    expect([demoState(cut), cut.went_bad, wentBadNote(cut)]).toEqual(['missing', true, STRINGS.BACKUPS.DEMO_WENT_BAD]);
    // The day would be the good copy's, which this demo isn't.
    expect([lastReadOn(cut), copyNote(cut, cut.copies[0])]).toEqual(['', '']);
    // It is listed first, and says so until it was repaired.
    expect(listedDemos([demo('b'), cut]).map((d) => d.path)).toEqual(['a', 'b']);
    const [later] = afterCompare([cut], { compared: [], failed: [], in_cloud: [], went_bad: [] });
    expect([later.went_bad, wentBadNote(later)]).toEqual([true, STRINGS.BACKUPS.DEMO_WENT_BAD]);
    const same = { demo: 'a', copy: early.path, found: 'same', read_whole_at: 9, why: null };
    const [good] = afterCompare([cut], { compared: [same], failed: [], in_cloud: [], went_bad: [] });
    expect([good.went_bad, wentBadNote(good), backupTotals([good]).wentBad]).toEqual([false, '', 0]);
    // One copy went the same way as the demo: the other one is still the good one.
    const mixed = [same, { ...same, copy: late.path, found: 'demo_went_bad', why: 'Keep that copy.' }];
    const [both] = afterCompare([demo('a', [early, late])], { compared: mixed, failed: [], in_cloud: [], went_bad: ['a'] });
    expect([both.went_bad, whys(both)]).toEqual([true, ['Keep that copy.']]);
    expect(compareResultLine({ ...report, went_bad: [], from_memory: 2 }, '1.0 s', true)).toMatch(/^Cancelled\. .* 2 files were read from Windows' memory/);
    expect(compareResultLine(report, '1.0 s', true)).toBe('Cancelled. What was read by then counts. 1 demo went bad, so keep any backup of it (see the list).');
    const [unread] = afterCompare([demo('a', [early])], { ...report, compared: [{ demo: 'a', copy: early.path, found: 'unreadable', why: 'x' }] });
    expect([demoState(unread), demosToCopy([unread]).length]).toEqual(['missing', 1]);
    expect(copyQuestion([unread], [])).toContain('no good copy is in the backup folders');
  });

  it('goes on saying so after the next check, and compares it once it may be repaired', () => {
    const checked = demo('a', [ends], { went_bad: true });
    expect([demoState(checked), wentBadNote(checked), demosToCopy([checked])]).toEqual(['missing', STRINGS.BACKUPS.DEMO_WENT_BAD, []]);
    expect(demosToCompare([checked])).toEqual([{ demo: 'a', copies: [ends.path] }]);
    const same = { demo: 'a', copy: ends.path, found: 'same', read_whole_at: 9, why: null };
    const [repaired] = afterCompare([checked], { compared: [same], failed: [], in_cloud: [], went_bad: [] });
    expect([demoState(repaired), wentBadNote(repaired)]).toEqual(['whole', '']);
  });

  it('copies a demo that went bad also when its good copy is in no backup folder', () => {
    const outside = { path: 'x', why: 'Keep that copy.', is_good: true, is_elsewhere: true };
    const bad = demo('b', [], { went_bad: true, no_backup: [outside] });
    expect(demosToCopy([bad])).toEqual([bad]);
    expect(copyQuestion([bad], [])).toContain("check again first. The list names a good copy outside them for 1 demo: copy it over the demo first, if you haven't yet. Back up anyway?");
    const report = { compared: [{ demo: 'b', copy: 'x', found: 'demo_went_bad', why: '' }], failed: [], in_cloud: [], went_bad: ['b'] };
    expect(demosToCopy(afterCompare([demo('b')], report))).toHaveLength(1);
    expect(demosToCopy(afterCompare([demo('b', [{ path: 'x', likeness: 'ends' }])], report))).toEqual([]);
  });

  it('copies a demo that went bad only when no good copy was found, and asks first', () => {
    const left = demo('a', [], { went_bad: true });
    const known = demo('b', [], { went_bad: true, no_backup: [{ path: 'x', why: 'Keep that copy.', is_good: true }] });
    expect(demosToCopy([left, known, demo('c')]).map((d) => d.path)).toEqual(['a', 'c']);
    expect(copyQuestion([left, demo('c')], [])).toMatch(/^1 demo went bad: it isn't what it was .* no good copy is in the backup folders\. .* Back up anyway\?$/);
    expect(copyQuestion([demo('c')], [])).toBe('');
    // Its copy is of the damaged file: it stays said until the two were compared.
    const [copied] = afterCopy([left], { copied: [{ from: 'a', to: 'E:\\b\\a.dem' }], failed: [], went_bad: ['a'] });
    expect([demoState(copied), wentBadNote(copied), demosToCopy([copied])]).toEqual(['missing', STRINGS.BACKUPS.DEMO_WENT_BAD, []]);
  });

  it('takes a repaired demo for good once a job has read it', () => {
    const outside = { path: 'x', why: 'Copy it over the demo.', is_good: true, is_elsewhere: true };
    const bad = demo('a', [ends], { went_bad: true, no_backup: [outside] });
    const worse = { demo: 'a', copy: ends.path, found: 'different', why: 'The copy was damaged.' };
    const [read] = afterCompare([bad], { compared: [worse], failed: [], in_cloud: [], went_bad: [], repaired: ['a'] });
    expect([read.went_bad, whys(read), demosToCopy([read])]).toEqual([false, ['The copy was damaged.'], [read]]);
    const copied = (repaired) => afterCopy([{ ...bad, copies: [] }], { copied: [{ from: 'a', to: 'E:\\b\\a (2).dem' }], failed: [], went_bad: [], repaired })[0];
    expect([demoState(copied(['a'])), wentBadNote(copied(['a'])), whys(copied(['a']))]).toEqual(['whole', '', []]);
    // Not one that the job couldn't tell of.
    expect([demoState(copied([])), whys(copied([]))]).toEqual(['missing', ['Copy it over the demo.']]);
  });

  it('says when the check that ends a job did not get to its end', () => {
    const report = { compared: [], failed: [], in_cloud: [], went_bad: [] };
    const says = (more) => compareResultLine({ ...report, ...more }, '1 s').includes(STRINGS.BACKUPS.NOT_CHECKED_AGAIN);
    expect([says({ checked: null }), says({ checked: { demos: [] } }), says({ checked: null, cancelled: true }), says({ checked: null, not_saved: true })]).toEqual([true, false, false, false]);
  });

  it('counts the demos that went bad in the status line and the footer', () => {
    const totals = backupTotals([demo('a', [], { went_bad: true }), demo('b')]);
    expect(STRINGS.BACKUPS.checked(totals)).toBe('2 demos: 0 backed up, 2 not backed up (1 went bad).');
    expect(STRINGS.BACKUPS.footer(totals)).toContain('Not backed up: 2 (1 went bad)');
    expect(STRINGS.BACKUPS.checked(backupTotals([demo('b')]))).toBe('1 demo: 0 backed up, 1 not backed up.');
  });

  it('reads a damaged copy again beside a good one, which counts once it is repaired', () => {
    const bad = { path: late.path, why: 'The copy was damaged.' };
    const row = demo('a', [early], { no_backup: [bad] });
    expect(demosToReadAgain([row])).toEqual([{ demo: 'a', copies: [early.path, bad.path] }]);
    const results = (found, why) => ({
      compared: [{ demo: 'a', copy: early.path, found: 'same', read_whole_at: 9, why: null }, { demo: 'a', copy: bad.path, found, read_whole_at: 9, why }],
      failed: [], in_cloud: [], went_bad: [],
    });
    // Still bad, it is told once.
    const [still] = afterCompare([row], results('different', 'Keep both.'));
    expect([still.copies.length, whys(still)]).toEqual([1, ['Keep both.']]);
    const [good] = afterCompare([row], results('same', null));
    expect([good.copies.map((c) => [c.path, c.likeness]), whys(good)]).toEqual([[[early.path, 'whole'], [bad.path, 'whole']], []]);
    // The demo itself never becomes a copy of it.
    const [itself] = afterCompare([row], results('the_demo', 'It is the demo.'));
    expect(demosToReadAgain([itself])[0].copies).toEqual([early.path]);
  });

  it('reads the good copy of a demo that went bad again, not one that is elsewhere', () => {
    const good = { path: ends.path, why: 'Keep that copy.', is_good: true };
    const elsewhere = { path: 'x', why: 'Keep it.', is_good: true, is_elsewhere: true };
    expect(demosToReadAgain([demo('a', [ends], { went_bad: true, no_backup: [good, elsewhere] })])).toEqual([{ demo: 'a', copies: [ends.path] }]);
    expect(demosToReadAgain([demo('a', [ends], { went_bad: true, no_backup: [elsewhere] })])).toEqual([]);
  });

  it('goes by the check that ended the job, with what only the job says', () => {
    const report = {
      compared: [
        { demo: 'a', copy: whole.path, found: 'same', read_whole_at: 9, why: null },
        { demo: 'c', copy: ends.path, found: 'unreadable', why: 'It could not be read.' },
        { demo: 'd', copy: whole.path, found: 'may_be_demo', why: '' },
      ],
      failed: [{ path: 'b', why: 'In use.' }], in_cloud: [], went_bad: [],
    };
    const before = [demo('a', [whole], { went_bad: true }), demo('b', [ends]), demo('c', [ends]), demo('d', [whole]), demo('gone')];
    const checked = [demo('a', [{ ...whole, read_whole_at: 9 }]), demo('b', [ends]), demo('c', [ends]), demo('d', [whole]), demo('new')];
    checked.forEach((d) => { d.no_backup = []; });
    const rows = afterCompareJob(before, { ...report, checked: { demos: checked } });
    expect(rows.map((d) => [d.path, demoState(d)])).toEqual([['a', 'whole'], ['b', 'ends'], ['c', 'missing'], ['d', 'doubt'], ['new', 'missing']]);
    expect([rows[1].failed, whys(rows[2])]).toEqual(['Not compared: In use.', ['It could not be read.']]);
    // Its alike demo's turn read the copy after all.
    const [read] = afterCompareJob([before[2]], { ...report, checked: { demos: [{ ...checked[2], copies: [{ ...ends, likeness: 'whole' }] }] } });
    expect([demoState(read), whys(read)]).toEqual(['whole', []]);
    // Both went bad, each its own way; and backing it up would download it.
    const both = { compared: [{ demo: 'a', copy: ends.path, found: 'different', why: 'Keep both.' }], failed: [], in_cloud: ['a'], went_bad: ['a'] };
    const [bad] = afterCompareJob([demo('a', [ends])], { ...both, checked: { demos: [demo('a', [ends], { went_bad: true, no_backup: [{ path: ends.path, why: 'So did this.' }] })] } });
    expect([whys(bad), bad.copies, bad.in_cloud]).toEqual([['So did this.'], [ends], true]);
    expect(afterCompareJob(before, report)).toEqual(afterCompare(before, report));
  });

  it('goes on naming the good copy after a job that read nothing', () => {
    const good = { path: ends.path, why: 'Keep that copy.', is_good: true };
    const told = demo('a', [ends], { went_bad: true, no_backup: [good] });
    const after = (found) => afterCompare([told], { compared: found.map(([copy, f]) => ({ demo: 'a', copy, found: f, why: f })), failed: [], in_cloud: [], went_bad: [] })[0];
    expect([whys(after([])), wentBadNote(after([])), copyNote(after([]), ends)]).toEqual([['Keep that copy.'], '', '']);
    expect(whys(after([['x', 'unreadable']]))).toEqual(['Keep that copy.', 'unreadable']);
    // Unless that one is no good any more either, or the demo is repaired.
    expect([whys(after([[ends.path, 'unreadable']])), wentBadNote(after([[ends.path, 'unreadable']]))]).toEqual([['unreadable'], STRINGS.BACKUPS.DEMO_WENT_BAD]);
    expect([whys(after([['x', 'same']])), wentBadNote(after([['x', 'same']]))]).toEqual([[], '']);
  });

  it('does not read the copy of a damaged demo again as a good one', () => {
    expect(demosToReadAgain([demo('a', [early], { went_bad: true })])).toEqual([]);
  });

  it('names a demo that a backup found to be another than it was', () => {
    const report = { copied: [{ from: 'a', to: 'E:\\b\\a.dem', made: true }], failed: [], went_bad: ['a'] };
    const [a, b] = afterCopy([demo('a'), demo('b')], report);
    expect([demoState(a), wentBadNote(a), wentBadNote(b)]).toEqual(['missing', STRINGS.BACKUPS.DEMO_WENT_BAD, '']);
    expect(copyResultLine(report, '1.0 s')).toBe('1 demo copied and checked in 1.0 s, 1 demo went bad before that (see the list).');
  });

  it('counts demos, not their copies, in the line of a compare', () => {
    const result = (copy, found) => ({ demo: 'a', copy, found });
    const line = (compared, went_bad) => compareResultLine({ compared, failed: [], went_bad }, '1.0 s');
    expect(line([result('x', 'same'), result('y', 'same')], [])).toBe('Compared in full in 1.0 s: 1 demo is backed up.');
    expect(line([result('x', 'same'), result('y', 'demo_went_bad')], ['a']))
      .toBe('Compared in full in 1.0 s: 0 demos are backed up, 1 demo went bad, so keep any backup of it (see the list).');
  });

  it('takes a copy that changed for no sure one of another demo', () => {
    const sure = { path: 'G:\\b\\a.dem', likeness: 'whole', read_whole_at: 5 };
    const other = { path: 'H:\\b\\a.dem', likeness: 'whole', read_whole_at: 6 };
    const demos = [demo('a', [sure]), demo('b', [sure]), demo('c', [sure, other])];
    const compared = [{ demo: 'a', copy: sure.path, found: 'same', read_whole_at: 9 }];
    const report = { compared, failed: [], in_cloud: [], went_bad: [], changed: [sure.path] };
    const [a, b, c] = afterCompare(demos, report);
    expect([a, b, c].map(demoState)).toEqual(['whole', 'ends', 'whole']);
    expect(c.copies.map((copy) => copy.path)).toEqual([other.path, sure.path]);
    const good = { path: sure.path, why: 'Keep it.', is_good: true };
    const [bad] = afterCompare([demo('d', [], { went_bad: true, no_backup: [good, { ...good, path: 'H' }] })], report);
    expect(bad.no_backup.map((file) => file.path)).toEqual(['H']);
    // Nor is a demo that the same job found bad.
    const [alike] = afterCompare([demo('d', [], { went_bad: true, no_backup: [{ ...good, path: 'e' }] })], { ...report, went_bad: ['e'] });
    expect(alike.no_backup).toEqual([]);
  });

  it('names each file that was not read', () => {
    const [a] = afterCompare([demo('a', [early, late])], {
      compared: [], failed: [{ path: 'a', why: 'x is only in the cloud.' }, { path: 'a', why: 'y is in use.' }], in_cloud: [], cancelled: false, stopped: null,
    });
    expect([demoState(a), a.failed]).toEqual(['whole', 'Not compared: x is only in the cloud. y is in use.']);
  });
});

describe('after a copy', () => {
  const report = {
    copied: [{ from: 'a', to: 'E:\\b\\a.dem', made: true }, { from: 'b', to: 'E:\\b\\a.dem', made: false }],
    failed: [{ path: 'c', why: 'c could not be read: gone' }],
    cancelled: false,
    stopped: null,
  };

  it('gives each copied demo its copy and each failed one its reason', () => {
    const [a, b, c, d] = afterCopy([demo('a', [], { failed: 'before', in_cloud: true }), demo('b'), demo('c'), demo('d')], report, 7999);
    expect(a.copies).toEqual([{ path: 'E:\\b\\a.dem', likeness: 'whole', read_whole_at: 7, may_be_demo: false }]);
    expect([a.failed, a.in_cloud]).toEqual(['', false]);
    expect(demoState(b)).toBe('whole');
    expect([c.failed, demoState(c)]).toEqual(['Not copied: c could not be read: gone', 'missing']);
    expect(d).toEqual(demo('d'));
  });

  it('says what came of the job, however it ended', () => {
    expect(copyResultLine(report, '2.1 s')).toBe('1 demo copied and checked in 2.1 s, 1 already there, 1 not copied (see the list).');
    expect(copyResultLine({ ...report, cancelled: true }, '2.1 s')).toBe('Cancelled. The demo that was finished stays in the backup folder.');
    expect(copyResultLine({ ...report, copied: [], cancelled: true }, '2.1 s')).toBe('Cancelled. Nothing was copied.');
    expect(copyResultLine({ ...report, stopped: "E:\\b can't be reached any more, so the job stopped." }, '2.1 s'))
      .toBe("E:\\b can't be reached any more, so the job stopped. 1 demo was copied before that.");
    const bad = { ...report, went_bad: ['a'] };
    expect(copyResultLine({ ...bad, cancelled: true }, '2.1 s'))
      .toBe('Cancelled. The demo that was finished stays in the backup folder. 1 demo went bad, so keep any backup of it (see the list).');
    expect(copyResultLine({ ...bad, stopped: 'It is gone.' }, '2.1 s'))
      .toBe('It is gone. 1 demo was copied before that. 1 demo went bad, so keep any backup of it (see the list).');
  });
});
