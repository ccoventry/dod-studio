import { describe, it, expect } from 'vitest';
import { STRINGS } from './strings.js';
import {
  afterCopy, backupTotals, copyProgressView, copyQuestion, copyResultLine, demoState, demosToCopy,
  listedDemos, roomLine, scanProgressView, stateTitle, targetFolder,
} from './backup_logic.js';

const MB = 1024 * 1024;
const demo = (path, copies = [], more = {}) => ({
  path, size_bytes: 100 * MB, copies, in_cloud: false, unreadable: false, ...more,
});
const sure = { path: 'E:\\b\\x.dem', likeness: 'ends' };
const whole = { ...sure, likeness: 'whole' };
const bySize = { path: 'G:\\b\\x.dem', likeness: 'size_only' };

describe('a demo\'s state (#1331)', () => {
  it('is a size match only when every copy is one', () => {
    expect(demoState(demo('a', [bySize]))).toBe('size');
    expect(demoState(demo('a', [bySize, sure]))).toBe('contents');
    expect(demoState(demo('a'))).toBe('missing');
    expect(demoState(demo('a', [], { unreadable: true }))).toBe('unreadable');
  });

  it('lists what needs doing first and keeps the found order within a state', () => {
    const demos = [demo('a', [sure]), demo('b'), demo('c', [bySize]), demo('d'), demo('e', [], { unreadable: true })];
    expect(listedDemos(demos).map((d) => d.path)).toEqual(['b', 'd', 'e', 'c', 'a']);
  });

  it('copies the missing ones only, never one it could not read', () => {
    const demos = [demo('a', [bySize]), demo('b'), demo('c', [], { unreadable: true })];
    expect(demosToCopy(demos).map((d) => d.path)).toEqual(['b']);
    expect(demosToCopy(demos, true).map((d) => d.path)).toEqual(['a', 'b']);
  });

  it('never counts a size match as a sure backup', () => {
    const demos = [demo('a', [sure]), demo('b', [bySize]), demo('c'), demo('d', [], { unreadable: true })];
    expect(backupTotals(demos)).toEqual({ total: 4, backedUp: 1, sizeOnly: 1, missing: 1, unreadable: 1 });
    const S = STRINGS.BACKUPS;
    expect(S.footer(backupTotals(demos))).toBe('Demos checked: 4 | Backed up: 1 | Size match: 1 | Not backed up: 1');
    expect(S.copyNothing(1)).toMatch(/1 is matched by size only/);
    expect(S.copyNothing(0)).toBe('Every demo that could be read has a backup.');
  });

  it('says which copies were compared whole', () => {
    expect(stateTitle(demo('a', [bySize, whole]))).toMatch(/^Compared whole/);
    expect(stateTitle(demo('a', [sure]))).toMatch(/middle was not compared/);
    expect(stateTitle(demo('a', [bySize]))).toMatch(/^Matched by size only/);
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

describe('after a copy', () => {
  const report = {
    copied: [{ from: 'a', to: 'E:\\b\\a.dem', made: true }, { from: 'b', to: 'E:\\b\\a.dem', made: false }],
    failed: [{ path: 'c', why: 'c could not be read: gone' }],
    cancelled: false,
    stopped: null,
  };

  it('gives each copied demo its copy and each failed one its reason', () => {
    const [a, b, c, d] = afterCopy([demo('a', [], { failed: 'before', in_cloud: true }), demo('b'), demo('c'), demo('d')], report);
    expect(a.copies).toEqual([{ path: 'E:\\b\\a.dem', likeness: 'whole' }]);
    expect([a.failed, a.in_cloud]).toEqual(['', false]);
    expect(demoState(b)).toBe('contents');
    expect([c.failed, demoState(c)]).toEqual(['c could not be read: gone', 'missing']);
    expect(d).toEqual(demo('d'));
  });

  it('says what came of the job, however it ended', () => {
    expect(copyResultLine(report, '2.1 s')).toBe('1 demo copied and checked in 2.1 s, 1 already there, 1 not copied (see the list).');
    expect(copyResultLine({ ...report, cancelled: true }, '2.1 s')).toBe('Cancelled. The demo that was finished stays in the backup folder.');
    expect(copyResultLine({ ...report, copied: [], cancelled: true }, '2.1 s')).toBe('Cancelled. Nothing was copied.');
    expect(copyResultLine({ ...report, stopped: "E:\\b can't be reached any more, so the backup stopped." }, '2.1 s'))
      .toBe("E:\\b can't be reached any more, so the backup stopped. 1 demo was copied before that.");
  });
});
