import { describe, it, expect } from 'vitest';
import {
  rowNote, tickedByDefault, pickOf, convertResultText, undoResultText, progressView, summaryLine,
  scanProgressView, undoLastConfirm, recoveryToast, convertedNote, entryRefOf, undoOffTitle, forgetResultText,
  waitingForgetResultText,
} from './p47_convert_logic.js';
import { samePath } from './path_display.js';

const plain = { path: 'D:\\dod\\old.dem', size_bytes: 9, twin: null, unrelated_p48: null };
const beside = { ...plain, twin: { path: 'D:\\dod\\old_p48.dem', beside: true } };
const elsewhere = { ...plain, twin: { path: 'E:\\backup\\old.dem', beside: false } };
const unrelated = { ...plain, unrelated_p48: 'D:\\dod\\old_p48.dem' };

describe('convertedNote', () => {
  const row = { path: 'D:\\dod\\a.dem', kept: 'D:\\dod\\a_p47.dem', twin: null, record: 'r.json' };
  it('says nothing for a row Undo can work on', () => {
    expect(convertedNote(row)).toBeNull();
    expect(convertedNote({ ...row, missing: false, away: null })).toBeNull();
  });
  it('shows why Undo waits when its files are away, before anything else', () => {
    const note = convertedNote({ ...row, missing: true, away: 'another drive is at its letter now' });
    expect(note.text).toBe('Undo waits: another drive is at its letter now');
    expect(note.cls).toBe('p47-away-note');
  });
  it('says a converted demo is not at its recorded name', () => {
    expect(convertedNote({ ...row, missing: true }).cls).toBe('p47-missing-note');
  });
});

describe('entryRefOf', () => {
  it('sends the record entry a row was listed from, not just its path', () => {
    const row = { path: 'E:\\dod\\a.dem', kept: 'E:\\dod\\a_p47.dem', record: 'r.json', index: 3, away: null };
    expect(entryRefOf(row)).toEqual({ path: 'E:\\dod\\a.dem', record: 'r.json', index: 3 });
  });
  it('never fills in a missing record or index: the backend refuses such a row rather than match it by path', () => {
    const ref = entryRefOf({ path: 'E:\\dod\\a.dem' });
    expect(JSON.parse(JSON.stringify(ref))).toEqual({ path: 'E:\\dod\\a.dem' });
  });
});

describe('forgetResultText', () => {
  it('says what was forgotten when the backend found the entry', () => {
    expect(forgetResultText('a.dem', 1)).toBe('Undo no longer offered for a.dem.');
    expect(waitingForgetResultText('a.dem', 1)).toBe('No longer waiting to finish a.dem.');
  });
  it('says nothing was on record when the backend forgot nothing', () => {
    for (const text of [forgetResultText, waitingForgetResultText]) {
      expect(text('a.dem', 0))
        .toBe('Nothing on record for a.dem any more, so nothing was forgotten. Press Find to list again.');
    }
  });
});

describe('undoOffTitle', () => {
  it('turns Undo off with the reason when the files are away', () => {
    expect(undoOffTitle({ path: 'a', away: 'another drive is at its letter now' }))
      .toBe('Undo is off: another drive is at its letter now. Plug in the drive with these files and press Find again to turn it back on.');
  });
  it('leaves Undo on otherwise', () => {
    expect(undoOffTitle({ path: 'a', away: null })).toBeNull();
    expect(undoOffTitle({ path: 'a', missing: true })).toBeNull();
  });
});

describe('rowNote', () => {
  it('says nothing for a demo with no converted copy', () => {
    expect(rowNote(plain)).toBeNull();
  });
  it('names the copy beside it that Convert takes', () => {
    expect(rowNote(beside).text).toContain('old_p48.dem');
    expect(rowNote(beside).text).toContain('writing nothing new');
  });
  it('shows the whole path of a copy in another folder', () => {
    expect(rowNote(elsewhere).text).toBe('Already converted: E:\\backup\\old.dem');
  });
  it('says a _p48 name holding another recording is left alone', () => {
    expect(rowNote(unrelated).text).toBe('old_p48.dem is not this demo converted: left alone');
  });
});

describe('tickedByDefault and pickOf', () => {
  it('leaves a demo converted elsewhere unticked, the rest ticked', () => {
    expect(tickedByDefault(plain)).toBe(true);
    expect(tickedByDefault(beside)).toBe(true);
    expect(tickedByDefault(unrelated)).toBe(true);
    expect(tickedByDefault(elsewhere)).toBe(false);
  });
  it('sends a twin only when it is beside the demo', () => {
    expect(pickOf(beside)).toEqual({ path: plain.path, twin: 'D:\\dod\\old_p48.dem' });
    expect(pickOf(elsewhere)).toEqual({ path: plain.path, twin: null });
    expect(pickOf(plain)).toEqual({ path: plain.path, twin: null });
  });
});

describe('run results', () => {
  const outcome = {
    done: [{ path: 'D:/dod/old.dem', kept: 'D:/dod/old_p47.dem', twin: null },
      { path: 'D:\\dod\\b.dem', kept: 'D:\\dod\\b_p47.dem', twin: 'D:\\dod\\b_p48.dem' }],
    skipped: [{ path: 'D:\\dod\\c.dem', reason: 'it is marked read-only' }],
  };
  it('matches rows by any spelling of the path', () => {
    expect(samePath('D:/DOD/old.dem', 'd:\\dod\\OLD.dem')).toBe(true);
    expect(convertResultText('D:\\dod\\old.dem', outcome)).toBe('Converted');
  });
  it('says when a copy was taken, and why a demo was skipped', () => {
    expect(convertResultText('D:\\dod\\b.dem', outcome)).toBe('Converted: took b_p48.dem');
    expect(convertResultText('D:\\dod\\c.dem', outcome)).toBe('Not converted: it is marked read-only');
    expect(convertResultText('D:\\dod\\never.dem', outcome)).toBeNull();
  });
  it('says what an undo did to each row', () => {
    expect(undoResultText('D:\\dod\\b.dem', outcome)).toBe('Put back');
    expect(undoResultText('D:\\dod\\c.dem', outcome)).toBe('Not put back: it is marked read-only');
  });
  it('ends on counts and time', () => {
    expect(summaryLine('convert', outcome, '1.0 s')).toBe('Converted 2 demos in 1.0 s; 1 skipped (see their rows).');
    expect(summaryLine('undo', { done: [{}], skipped: [] }, '0.2 s')).toBe('Put back 1 demo in 0.2 s.');
  });
});

describe('progressView', () => {
  it('starts at 0% before the first event', () => {
    expect(progressView('convert', null)).toEqual({ pct: 0, text: 'Starting…' });
  });
  it('counts demos for each kind', () => {
    expect(progressView('convert', { done: 1, total: 4, demo: 'a.dem' })).toEqual({ pct: 25, text: 'Converting 1 of 4 (a.dem)' });
    expect(progressView('undo', { done: 2, total: 2 }).text).toBe('Putting back 2 of 2');
  });
  it('names the audit-keys step after the last demo', () => {
    expect(progressView('convert', { step: 'keys', done: 0, total: 1 })).toEqual({ pct: 100, text: 'Saving what changed for the Duplicates audit…' });
  });
  it('gives the twin pass of a Find its own bar and words', () => {
    expect(scanProgressView({ step: 'reading', done: 1, total: 4, demo: 'a.dem' }))
      .toEqual({ pct: 25, text: 'Checking for protocol-47 demos: 1 of 4 (a.dem)' });
    expect(scanProgressView({ step: 'twins', done: 1, total: 2, demo: 'a.dem' }))
      .toEqual({ pct: 50, text: 'Looking for converted copies: 1 of 2 (a.dem)' });
  });
});

describe('a run cut short', () => {
  const stopped = { done: [{ path: 'D:\\dod\\a.dem', kept: 'x', twin: null }], skipped: [], stopped: 'the record could not be saved' };
  it('says rows the run never reached were not converted', () => {
    expect(convertResultText('D:\\dod\\b.dem', stopped)).toBe('Not converted: the convert stopped before this demo');
    expect(convertResultText('D:\\dod\\b.dem', { done: [], skipped: [], cancelled: true }))
      .toBe('Not converted: the convert stopped before this demo');
    expect(convertResultText('D:\\dod\\b.dem', { done: [], skipped: [] })).toBeNull();
  });
  it('ends on why it stopped, or that it was cancelled', () => {
    expect(summaryLine('convert', stopped, '1 s')).toBe('Stopped after 1 demo: the record could not be saved');
    expect(summaryLine('convert', { done: [{}], skipped: [], cancelled: true }, '1 s'))
      .toBe('Cancelled after converting 1 demo in 1 s; the rest are as they were.');
    expect(summaryLine('undo', { done: [], skipped: [], cancelled: true }, '1 s')).toBe('Cancelled after putting back 0 demos in 1 s.');
  });
});

describe('undoLastConfirm', () => {
  it('names the count and the folder, without the long-path prefix', () => {
    const c = undoLastConfirm({ count: 3, folders: ['\\\\?\\D:\\dod'] }, 'today');
    expect(c.title).toBe('Put back 3 demos?');
    expect(c.message).toContain('in D:\\dod go back');
  });
  it('lists every folder of a batch spread over several', () => {
    const c = undoLastConfirm({ count: 2, folders: ['D:\\a', 'E:\\b'] }, 'today');
    expect(c.message).toContain('in 2 folders (D:\\a, E:\\b)');
  });
  it('strips the long-path prefix from a twin elsewhere', () => {
    expect(rowNote({ ...plain, twin: { path: '\\\\?\\E:\\backup\\old.dem', beside: false } }).text)
      .toBe('Already converted: E:\\backup\\old.dem');
  });
});

describe('recoveryToast', () => {
  it('says what a check of converts cut short finished or put back', () => {
    const t = recoveryToast({ converted: 1, put_back: 2, changed: 0, waiting: [] });
    expect(t.type).toBe('info');
    expect(t.text).toContain('Put right 3');
    expect(t.text).toContain('1 finished');
    expect(t.text).toContain('2 put back');
  });
  it('warns when files changed since', () => {
    expect(recoveryToast({ converted: 0, put_back: 0, changed: 1, waiting: [] }).type).toBe('warning');
  });
  it('stays quiet when steps only wait, or nothing was done', () => {
    expect(recoveryToast({ converted: 0, put_back: 0, changed: 0, waiting: [{ path: 'E:/a.dem', why: 'away' }] })).toBeNull();
    expect(recoveryToast(null)).toBeNull();
  });
});
