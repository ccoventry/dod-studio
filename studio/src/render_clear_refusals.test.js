import { describe, it, expect, vi } from 'vitest';
import { queueIsClearing, isClearRefusal, clearRefusalToast, toastRenderFailure } from './render_clear_refusals.js';

const clearing = 'Clear Queue is stopping the render batch, so nothing new joins the list until it has stopped.';
const emptied = 'Clear Queue emptied the list before the batch started.';
const asError = (err) => `Could not retry the render jobs: ${err}`;

describe('clearRefusalToast', () => {
  it('Retry or Reset refused while Clear Queue stops the batch is a warning in its own words (#1881)', () => {
    expect(clearRefusalToast(clearing, asError)).toEqual({ toast: clearing, level: 'warning' });
    expect(clearRefusalToast(new Error(clearing), asError)).toEqual({ toast: clearing, level: 'warning' });
  });

  it('a Start whose list Clear Queue emptied is a warning in its own words (#1885)', () => {
    expect(clearRefusalToast(emptied, asError)).toEqual({ toast: emptied, level: 'warning' });
  });

  it('anything else is an error in the caller\'s words', () => {
    expect(clearRefusalToast('disk gone', asError)).toEqual({
      toast: 'Could not retry the render jobs: disk gone',
      level: 'error',
    });
    expect(clearRefusalToast(`D:/x: ${clearing}`, asError).level).toBe('error');
  });
});

describe('queueIsClearing', () => {
  it('matches only the refusal\'s first words', () => {
    expect(queueIsClearing(clearing)).toBe(true);
    expect(queueIsClearing(emptied)).toBe(false);
    expect(queueIsClearing(undefined)).toBe(false);
  });
});

describe('toastRenderFailure', () => {
  it('shows the toast at its level', () => {
    const show = vi.fn();
    toastRenderFailure(show, clearing, asError);
    toastRenderFailure(show, 'disk gone', asError);
    expect(show.mock.calls).toEqual([
      [clearing, 'warning'],
      ['Could not retry the render jobs: disk gone', 'error'],
    ]);
  });
});

describe('isClearRefusal', () => {
  it('matches both refusals Clear Queue causes and nothing else (#2011)', () => {
    expect(isClearRefusal(clearing)).toBe(true);
    expect(isClearRefusal(new Error(emptied))).toBe(true);
    expect(isClearRefusal('Nothing queued to render — scan for takes first.')).toBe(false);
    expect(isClearRefusal(undefined)).toBe(false);
  });
});
