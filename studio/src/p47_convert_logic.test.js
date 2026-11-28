import { describe, it, expect } from 'vitest';
import {
  samePath, rowNote, tickedByDefault, pickOf, convertResultText, undoResultText, progressView, summaryLine,
} from './p47_convert_logic.js';

const plain = { path: 'D:\\dod\\old.dem', size_bytes: 9, twin: null, unrelated_p48: null };
const beside = { ...plain, twin: { path: 'D:\\dod\\old_p48.dem', beside: true } };
const elsewhere = { ...plain, twin: { path: 'E:\\backup\\old.dem', beside: false } };
const unrelated = { ...plain, unrelated_p48: 'D:\\dod\\old_p48.dem' };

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
});
