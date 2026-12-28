import { describe, it, expect } from 'vitest';
import { needsAnalyzerChoice, joinDemoList, resolveAnalyzerChoice } from './analyzer_demo_choice.js';

// The Demo Analyzer opens one demo, so several from Explorer ask (#2051).

describe('needsAnalyzerChoice', () => {
  it('asks for two or more demos going to the Analyzer', () => {
    expect(needsAnalyzerChoice(['a.dem', 'b.dem'], 'analyzer')).toBe(true);
  });
  it('does not ask for one demo, none, or the queue', () => {
    expect(needsAnalyzerChoice(['a.dem'], 'analyzer')).toBe(false);
    expect(needsAnalyzerChoice([], 'analyzer')).toBe(false);
    expect(needsAnalyzerChoice(['a.dem', 'b.dem'], 'queue')).toBe(false);
  });
});

describe('joinDemoList', () => {
  it('adds new demos in arrival order and skips ones already listed', () => {
    expect(joinDemoList(['a.dem', 'b.dem'], ['b.dem', 'c.dem', 'c.dem'])).toEqual(['a.dem', 'b.dem', 'c.dem']);
  });
});

describe('resolveAnalyzerChoice', () => {
  const demos = ['a.dem', 'b.dem'];
  it('a pick opens that demo in the Analyzer', () => {
    expect(resolveAnalyzerChoice({ kind: 'pick', path: 'b.dem' }, demos)).toEqual({ action: 'analyzer', path: 'b.dem' });
  });
  it('a pick of a demo not in the list opens nothing', () => {
    expect(resolveAnalyzerChoice({ kind: 'pick', path: 'x.dem' }, demos)).toEqual({ action: 'none' });
  });
  it('Studio queues them all and switches the setting to the queue', () => {
    expect(resolveAnalyzerChoice({ kind: 'studio' }, demos)).toEqual({ action: 'queue', demos, setTarget: 'queue' });
  });
  it('cancel, or no answer, opens none', () => {
    expect(resolveAnalyzerChoice({ kind: 'cancel' }, demos)).toEqual({ action: 'none' });
    expect(resolveAnalyzerChoice(undefined, demos)).toEqual({ action: 'none' });
  });
});
