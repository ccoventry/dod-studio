import { describe, it, expect, vi } from 'vitest';

vi.mock('./master_pane.js', () => ({ getCheckedDemoPaths: () => [], setCheckedDemoPaths: () => {} }));

import { createQueueState } from './queue_state.js';

function setup({ ticked = [] } = {}) {
  const deps = {
    renderList: vi.fn(),
    renderDetail: vi.fn(),
    clearChecked: vi.fn(() => { deps.ticked = []; }),
    checkedRows: { get: () => deps.ticked, set: (paths) => { deps.ticked = paths; } },
    ticked,
    resetMapWarnings: vi.fn(),
    keepMapWarningsFor: vi.fn(),
    updateFooter: vi.fn(),
    markDirty: vi.fn(),
    afterLoad: vi.fn(),
  };
  return { queue: createQueueState(deps), deps };
}

const demo = (name) => ({ path: `demos/${name}.dem` });

describe('createQueueState', () => {
  it('starts empty with nothing selected', () => {
    const { queue } = setup();
    expect(queue.getDemos()).toEqual([]);
    expect(queue.getSelectedIdx()).toBeNull();
    expect(queue.selectedDemo()).toBeNull();
  });

  it('load selects the first demo, draws, and runs afterLoad', () => {
    const { queue, deps } = setup();
    const [a, b] = [demo('a'), demo('b')];
    queue.load([a, b]);
    expect(queue.getDemos()).toEqual([a, b]);
    expect(queue.getSelectedIdx()).toBe(0);
    expect(deps.renderList).toHaveBeenCalledWith([a, b], 0, queue.select);
    expect(deps.renderDetail).toHaveBeenCalledWith(a, 0);
    expect(deps.updateFooter).toHaveBeenCalledWith([a, b]);
    expect(deps.afterLoad).toHaveBeenCalledTimes(1);
  });

  it("load keeps the map banner to the loaded project's demos (#2007)", () => {
    const { queue, deps } = setup();
    queue.load([demo('a')]);
    queue.load([demo('c'), demo('d')]);
    expect(deps.keepMapWarningsFor).toHaveBeenLastCalledWith(['demos/c.dem', 'demos/d.dem']);
  });

  it('load of an empty project clears the map banner', () => {
    const { queue, deps } = setup();
    queue.load([]);
    expect(deps.resetMapWarnings).toHaveBeenCalledTimes(1);
    expect(deps.keepMapWarningsFor).not.toHaveBeenCalled();
  });

  it('load of an empty list selects nothing and skips the detail view', () => {
    const { queue, deps } = setup();
    queue.load([]);
    expect(queue.getSelectedIdx()).toBeNull();
    expect(deps.renderDetail).not.toHaveBeenCalled();
    expect(deps.afterLoad).toHaveBeenCalledTimes(1);
  });

  it('select records the index and shows that demo', () => {
    const { queue, deps } = setup();
    const [a, b] = [demo('a'), demo('b')];
    queue.load([a, b]);
    queue.select(b, 1);
    expect(queue.getSelectedIdx()).toBe(1);
    expect(queue.selectedDemo()).toBe(b);
    expect(deps.renderDetail).toHaveBeenLastCalledWith(b, 1);
  });

  it('redrawSelected draws the selected demo, and nothing when none is selected', () => {
    const { queue, deps } = setup();
    queue.redrawSelected();
    expect(deps.renderDetail).not.toHaveBeenCalled();
    const [a, b] = [demo('a'), demo('b')];
    queue.load([a, b]);
    queue.select(b, 1);
    deps.renderDetail.mockClear();
    queue.redrawSelected();
    expect(deps.renderDetail).toHaveBeenCalledWith(b, 1);
  });

  it('redrawDemos draws the rows, and the details only when they show one of the demos', () => {
    const { queue, deps } = setup();
    const [a, b, c] = [demo('a'), demo('b'), demo('c')];
    queue.load([a, b, c]);
    const detailsDrawn = (changed, shown) => {
      deps.renderDetail.mockClear();
      deps.renderList.mockClear();
      queue.redrawDemos(changed, shown);
      expect(deps.renderList).toHaveBeenCalledTimes(1);
      return deps.renderDetail.mock.calls.length;
    };
    expect(detailsDrawn([a, b], [a])).toBe(1);
    expect(detailsDrawn([b, c], [a])).toBe(0);
    expect(detailsDrawn([b, c], [a, b])).toBe(1); // the two halves of a match
    expect(detailsDrawn([b, c], [])).toBe(0);
  });

  it('renderQueue redraws the list with the current selection', () => {
    const { queue, deps } = setup();
    const [a, b] = [demo('a'), demo('b')];
    queue.load([a, b]);
    queue.select(b, 1);
    queue.renderQueue();
    expect(deps.renderList).toHaveBeenLastCalledWith([a, b], 1);
  });

  describe('replace', () => {
    it('keeps the same demo selected by identity when it survives', () => {
      const { queue, deps } = setup();
      const [a, b, c] = [demo('a'), demo('b'), demo('c')];
      queue.load([a, b, c]);
      queue.select(c, 2);
      queue.replace([b, c]);
      expect(queue.getSelectedIdx()).toBe(1);
      expect(queue.selectedDemo()).toBe(c);
      expect(deps.renderDetail).toHaveBeenLastCalledWith(c, 1);
      expect(deps.markDirty).toHaveBeenCalledTimes(1);
      expect(deps.resetMapWarnings).not.toHaveBeenCalled();
    });

    it('keeps the ticks of the demos still in the queue, and drops those of the ones that left', () => {
      const [a, b, c] = [demo('a'), demo('b'), demo('c')];
      const { queue, deps } = setup({ ticked: [a.path, c.path] });
      queue.load([a, b, c]);
      queue.replace([b, c]); // a's Split or Repair swaps its row out
      expect(deps.ticked).toEqual([c.path]);
      queue.replace([]);
      expect(deps.ticked).toEqual([]);
    });

    it('resets the ticks before the kept ones go back, and draws the list after', () => {
      const [a, b] = [demo('a'), demo('b')];
      const { queue, deps } = setup({ ticked: [b.path] });
      queue.load([a, b]);
      deps.renderList.mockImplementation(() => { deps.tickedWhenDrawn = deps.ticked; });
      queue.replace([b]);
      expect(deps.clearChecked).toHaveBeenCalledTimes(1);
      expect(deps.tickedWhenDrawn).toEqual([b.path]);
    });

    it('falls back to the first demo when the selected one was removed', () => {
      const { queue } = setup();
      const [a, b, c] = [demo('a'), demo('b'), demo('c')];
      queue.load([a, b, c]);
      queue.select(b, 1);
      queue.replace([a, c]);
      expect(queue.getSelectedIdx()).toBe(0);
    });

    it('an emptied queue selects nothing, clears the detail view and the map banner', () => {
      const { queue, deps } = setup();
      queue.load([demo('a')]);
      queue.replace([]);
      expect(queue.getSelectedIdx()).toBeNull();
      expect(deps.renderDetail).toHaveBeenLastCalledWith(null, null);
      expect(deps.resetMapWarnings).toHaveBeenCalledTimes(1);
      expect(deps.updateFooter).toHaveBeenLastCalledWith([]);
    });

    it('keeps the map banner to the demos still in the queue (#2007)', () => {
      const { queue, deps } = setup();
      const [a, b, c] = [demo('a'), demo('b'), demo('c')];
      queue.load([a, b, c]);
      queue.replace([c]);
      expect(deps.keepMapWarningsFor).toHaveBeenLastCalledWith(['demos/c.dem']);
      expect(deps.resetMapWarnings).not.toHaveBeenCalled();
    });

    it('selects the first demo when nothing was selected before', () => {
      const { queue } = setup();
      const a = demo('a');
      queue.replace([a]);
      expect(queue.getSelectedIdx()).toBe(0);
    });
  });

  describe('remove (the row trash button)', () => {
    it('shifts the selection down when a row above it goes', () => {
      const { queue, deps } = setup();
      const [a, b, c] = [demo('a'), demo('b'), demo('c')];
      queue.load([a, b, c]);
      queue.select(c, 2);
      expect(queue.remove(0, [b, c])).toBe(1);
      expect(queue.getSelectedIdx()).toBe(1);
      expect(deps.markDirty).toHaveBeenCalledTimes(1);
      expect(deps.updateFooter).toHaveBeenLastCalledWith([b, c]);
    });

    it('keeps the selection when a row below it goes', () => {
      const { queue } = setup();
      const [a, b, c] = [demo('a'), demo('b'), demo('c')];
      queue.load([a, b, c]);
      expect(queue.remove(2, [a, b])).toBe(0);
    });

    it('moves the selection to the first demo when the selected row goes', () => {
      const { queue, deps } = setup();
      const [a, b, c] = [demo('a'), demo('b'), demo('c')];
      queue.load([a, b, c]);
      queue.select(b, 1);
      expect(queue.remove(1, [a, c])).toBe(0);
      expect(deps.renderDetail).toHaveBeenLastCalledWith(a, 0);
    });

    it('keeps the map banner to the demos left (#2007)', () => {
      const { queue, deps } = setup();
      const [a, b] = [demo('a'), demo('b')];
      queue.load([a, b]);
      queue.remove(0, [b]);
      expect(deps.keepMapWarningsFor).toHaveBeenLastCalledWith(['demos/b.dem']);
    });

    it('clears the map banner when the last demo goes', () => {
      const { queue, deps } = setup();
      queue.load([demo('a')]);
      queue.remove(0, []);
      expect(deps.resetMapWarnings).toHaveBeenCalledTimes(1);
    });

    it('clears the detail view when the last demo goes', () => {
      const { queue, deps } = setup();
      queue.load([demo('a')]);
      expect(queue.remove(0, [])).toBeNull();
      expect(deps.renderDetail).toHaveBeenLastCalledWith(null, null);
    });
  });

  describe('refreshAfterRelocation', () => {
    it('only redraws the list when nothing changed', () => {
      const { queue, deps } = setup();
      queue.load([demo('a')]);
      deps.renderDetail.mockClear();
      deps.markDirty.mockClear();
      queue.refreshAfterRelocation(false);
      expect(deps.renderList).toHaveBeenLastCalledWith(queue.getDemos(), 0, queue.select);
      expect(deps.renderDetail).not.toHaveBeenCalled();
      expect(deps.markDirty).not.toHaveBeenCalled();
    });

    it('redraws the selected demo and marks the project dirty when changed', () => {
      const { queue, deps } = setup();
      const a = demo('a');
      queue.load([a]);
      deps.renderDetail.mockClear();
      queue.refreshAfterRelocation(true);
      expect(deps.renderDetail).toHaveBeenCalledWith(a, 0);
      expect(deps.markDirty).toHaveBeenCalledTimes(1);
    });
  });

  it('setSelectedIdx lets a scan move the selection', () => {
    const { queue } = setup();
    queue.load([demo('a'), demo('b')]);
    queue.setSelectedIdx(1);
    expect(queue.getSelectedIdx()).toBe(1);
  });
});
