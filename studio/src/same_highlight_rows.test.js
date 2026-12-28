import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { handTickTitle, undoUseOnBoth, wireUseOnBoth, demoLabels, rowDim, UNDO_REFUSED_TOAST_MS } = await import('./same_highlight_rows.js');
const { applyAnswerToOtherCopy, snapshotAnswers } = await import('./same_highlight_answer.js');
const { showToast } = await import('./toast.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { STRINGS } = await import('./strings.js');

describe('Use on both', () => {
  function pressed(conflictNow) {
    let press;
    const card = { querySelector: () => ({ addEventListener: (_, f) => { press = f; } }) };
    const onChanged = vi.fn();
    const streak = { kills: [], curation: 'Skip' };
    wireUseOnBoth(card, { streak, demo: { path: 'D:/a.dem' }, conflictNow, onChanged });
    return { press, onChanged };
  }

  it('writes to the copy that is there at the press, not the one a rescan replaced', () => {
    const [before, after] = [{ kills: [], curation: 'Keep' }, { kills: [], curation: 'Keep' }];
    let other = before;
    const { press, onChanged } = pressed(() => ({ other, otherDemo: { path: 'D:/b.dem' } }));
    other = after;
    press();
    expect(after.curation).toBe('Skip');
    expect(before.curation).toBe('Keep');
    expect(onChanged).toHaveBeenCalledTimes(1);
  });

  it('says nothing once the copies agree', () => {
    showToast.mockClear();
    const { press, onChanged } = pressed(() => null);
    press();
    expect(onChanged).not.toHaveBeenCalled();
    expect(showToast).not.toHaveBeenCalled();
  });
});

describe('Undo of Use on both (#1590)', () => {
  function used() {
    const from = { kills: [], curation: 'Skip' };
    const to = { kills: [], curation: 'Keep', notes: 'mine', selected: true };
    const before = applyAnswerToOtherCopy(from, to);
    const after = snapshotAnswers([from, to]);
    const onChanged = vi.fn();
    const undo = (stillInQueue = () => true) =>
      undoUseOnBoth({ before, after, here: 'a.dem', there: 'b.dem', onChanged, stillInQueue });
    return { from, to, onChanged, undo };
  }

  it('puts both rows back when nothing changed since', () => {
    const { to, onChanged, undo } = used();
    expect(undo()).toBe(true);
    expect(to).toMatchObject({ curation: 'Keep', notes: 'mine', selected: true });
    expect(onChanged).toHaveBeenCalledTimes(1);
  });

  it('changes nothing, and says so, once a rescan or load replaced the rows', () => {
    showToast.mockClear();
    logFrontendEvent.mockClear();
    const { to, onChanged, undo } = used();
    expect(undo(() => false)).toBe(false);
    // toast.js logs the toast: the code adds no second line.
    expect(logFrontendEvent).not.toHaveBeenCalled();
    expect(to.curation).toBe('Skip');
    expect(onChanged).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith(STRINGS.SAME_HIGHLIGHT.undoGone('a.dem', 'b.dem'), 'info', UNDO_REFUSED_TOAST_MS);
  });

  it('never overwrites a change made after the click', () => {
    showToast.mockClear();
    const { to, undo } = used();
    to.curation = 'Maybe';
    expect(undo()).toBe(false);
    expect(to.curation).toBe('Maybe');
    expect(showToast).toHaveBeenCalledWith(STRINGS.SAME_HIGHLIGHT.undoChanged('a.dem', 'b.dem'), 'info', UNDO_REFUSED_TOAST_MS);
  });
});

const same = ({ repeat = null, mark = null } = {}) => ({ repeatOf: () => repeat, markOf: () => mark });

describe('handTickTitle (#1590)', () => {
  it('says why Select All leaves a row out, for a repeat or an other copy that says Skip', () => {
    expect(handTickTitle(same({ repeat: { number: 2 } }), {})).toBe(STRINGS.SAME_HIGHLIGHT.CHECKBOX_TITLE);
    expect(handTickTitle(same({ mark: 'Skip' }), {})).toBe(STRINGS.SAME_HIGHLIGHT.OTHER_COPY_SKIP_CHECKBOX_TITLE);
  });

  it('has no tooltip for a row Select All ticks', () => {
    expect(handTickTitle(same(), {})).toBe('');
    expect(handTickTitle(same({ mark: 'Keep' }), {})).toBe('');
    // Its own mark wins over the other copy's Skip.
    expect(handTickTitle(same({ mark: 'Skip' }), { curation: 'Keep' })).toBe('');
  });
});

describe('demoLabels (#1590)', () => {
  it('uses file names, and adds the folders when the two names are the same', () => {
    expect(demoLabels('C:/a/x.dem', 'C:/b/y.dem')).toEqual(['x.dem', 'y.dem']);
    expect(demoLabels('C:/a/x.dem', 'C:/b/x.dem')).toEqual(['x.dem (C:/a)', 'x.dem (C:/b)']);
  });
});

describe('rowDim (#1590)', () => {
  it('dims a Skip row 0.5, a repeat that is not Skip 0.6, and nothing else', () => {
    expect(rowDim(true, false)).toBe('0.5');
    expect(rowDim(true, true)).toBe('0.5');
    expect(rowDim(false, true)).toBe('0.6');
    expect(rowDim(false, false)).toBe('');
  });
});
