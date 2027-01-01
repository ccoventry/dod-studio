import { describe, it, expect } from 'vitest';
import { knownDemo, queuedDemo, eitherIsDamaged, endsDiffer, fillFileTails } from './demo_identity.js';

const row = (more = {}) => ({ path: 'D:/demos/a.dem', name: 'a.dem', file_key: '10-aa', file_tail: 'e1', ...more });

describe('knownDemo', () => {
  it('hands on the key and end, for the row or for another file', () => {
    expect(knownDemo(row())).toEqual({ path: 'D:/demos/a.dem', file_key: '10-aa', file_tail: 'e1', cut_off: false });
    expect(knownDemo(row(), 'E:/b.dem').path).toBe('E:/b.dem');
  });

  it('sends no end for a row from an older project', () => {
    expect(JSON.parse(JSON.stringify(knownDemo({ path: 'D:/a.dem' })))).toEqual({ path: 'D:/a.dem', file_key: '', cut_off: false });
  });

  it('says of a row whose file had lost its directory that it was cut off (#2059)', () => {
    const cut = [{ lost_directory: true }, { damage: { reason: 'the file was cut off before its end' } }];
    expect(cut.map((more) => knownDemo(row({ file_tail: undefined, ...more })).cut_off)).toEqual([true, true]);
    expect(knownDemo(row({ lost_directory: false, damage: { reason: 'x' } })).cut_off).toBe(false);
  });
});

describe('endsDiffer', () => {
  it('only when both are known', () => {
    expect(endsDiffer(row(), row({ file_tail: 'e2' }))).toBe(true);
    expect(endsDiffer(row(), row())).toBe(false);
    expect(endsDiffer(row(), row({ file_tail: undefined }))).toBe(false);
  });
});

describe('eitherIsDamaged', () => {
  it('is true for the same start and another end, when the scan faults neither or both', () => {
    const damage = { bytes_unread: 400 };
    expect(eitherIsDamaged(row(), row({ file_tail: 'e2' }))).toBe(true);
    expect(eitherIsDamaged(row({ damage }), row({ file_tail: 'e2', damage }))).toBe(true);
    expect(eitherIsDamaged(row(), row({ file_tail: 'e2', damage }))).toBe(false);
  });

  it('is false for one file, another recording, and ends or keys that are not known', () => {
    expect(eitherIsDamaged(row(), row())).toBe(false);
    expect(eitherIsDamaged(row(), row({ file_key: '11-bb', file_tail: 'e2' }))).toBe(false);
    expect(eitherIsDamaged(row(), row({ file_tail: undefined }))).toBe(false);
    expect(eitherIsDamaged(row({ file_key: '' }), row({ file_key: '', file_tail: 'e2' }))).toBe(false);
  });
});

describe('queuedDemo', () => {
  it("adds when the row's file was from, for a scan to fill in its end by, and whether to read it again", () => {
    expect(queuedDemo(row({ modified_unix_secs: 5 }), false)).toEqual({ ...knownDemo(row()), modified_unix_secs: 5, outdated: false });
    expect(queuedDemo(row({ modified_unix_secs: null }), true)).toEqual({ ...knownDemo(row()), modified_unix_secs: undefined, outdated: true });
  });
});

describe('fillFileTails', () => {
  const end = (more = {}) => ({ path: 'D:/demos/a.dem', file_key: '10-aa', file_tail: 'e9', ...more });

  const asked = (demo) => [queuedDemo(demo, false)];

  it('fills a row that has none', () => {
    const demo = row({ file_tail: null });
    expect(fillFileTails([demo], [end()], asked(demo))).toBe(1);
    expect(demo.file_tail).toBe('e9');
  });

  it('replaces the end the scan was asked about, one that only says zeros', () => {
    const demo = row({ file_tail: 'zeros' });
    expect(fillFileTails([demo], [end()], asked(demo))).toBe(1);
    expect(demo.file_tail).toBe('e9');
  });

  it('leaves a row that got one, points elsewhere or was scanned again meanwhile', () => {
    const demos = [row(), row({ file_tail: null, path: 'E:/a.dem' }), row({ file_tail: null, file_key: '11-bb' })];
    expect(fillFileTails(demos, [end()], asked(row({ file_tail: null })))).toBe(0);
    expect(demos.map((d) => d.file_tail)).toEqual(['e1', null, null]);
  });

  it('takes a scan with none to give', () => {
    expect(fillFileTails([row({ file_tail: null })], undefined, [])).toBe(0);
  });
});
