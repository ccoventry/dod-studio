import { describe, it, expect } from 'vitest';
import { createRangeSelect } from './range_select.js';

const order = ['a', 'b', 'c', 'd', 'e'];

describe('createRangeSelect', () => {
  it('a plain click covers just that row', () => {
    const r = createRangeSelect();
    expect(r.pick(order, 'c', false)).toEqual(['c']);
  });

  it('shift-click with no anchor covers just that row', () => {
    const r = createRangeSelect();
    expect(r.pick(order, 'c', true)).toEqual(['c']);
  });

  it('shift-click below the anchor covers the rows between, both ends included', () => {
    const r = createRangeSelect();
    r.pick(order, 'b', false);
    expect(r.pick(order, 'e', true)).toEqual(['b', 'c', 'd', 'e']);
  });

  it('shift-click above the anchor covers the same rows in list order', () => {
    const r = createRangeSelect();
    r.pick(order, 'd', false);
    expect(r.pick(order, 'b', true)).toEqual(['b', 'c', 'd']);
  });

  it('follows the order it is given, across group headings and re-sorts', () => {
    const r = createRangeSelect();
    r.pick(['a', 'b', 'x', 'y'], 'b', false);
    expect(r.pick(['a', 'b', 'x', 'y'], 'y', true)).toEqual(['b', 'x', 'y']);
    r.pick(['y', 'b', 'a', 'x'], 'y', false);
    expect(r.pick(['y', 'b', 'a', 'x'], 'a', true)).toEqual(['y', 'b', 'a']);
  });

  it('leaves out rows a filter hides (they are not in the order)', () => {
    const r = createRangeSelect();
    r.pick(order, 'a', false);
    const filtered = ['a', 'b', 'd', 'e'];
    expect(r.pick(filtered, 'e', true)).toEqual(['a', 'b', 'd', 'e']);
  });

  it('a shift-click moves the anchor to the clicked row', () => {
    const r = createRangeSelect();
    r.pick(order, 'a', false);
    r.pick(order, 'c', true);
    expect(r.pick(order, 'e', true)).toEqual(['c', 'd', 'e']);
  });

  it('a plain click resets the anchor', () => {
    const r = createRangeSelect();
    r.pick(order, 'a', false);
    r.pick(order, 'd', false);
    expect(r.pick(order, 'e', true)).toEqual(['d', 'e']);
  });

  it('covers just the clicked row when the anchor was removed from the list', () => {
    const r = createRangeSelect();
    r.pick(order, 'b', false);
    expect(r.pick(['a', 'c', 'd', 'e'], 'e', true)).toEqual(['e']);
  });

  it('covers just the clicked row when it is not in the order', () => {
    const r = createRangeSelect();
    r.pick(order, 'b', false);
    expect(r.pick(order, 'zz', true)).toEqual(['zz']);
  });

  it('shift-clicking the anchor itself covers one row', () => {
    const r = createRangeSelect();
    r.pick(order, 'c', false);
    expect(r.pick(order, 'c', true)).toEqual(['c']);
  });

  it('starts at the end of the anchor\'s span nearest the click', () => {
    const span = (k) => (k === 'c' ? ['b', 'c', 'd'] : null);
    const down = createRangeSelect();
    down.pick(order, 'c', false);
    expect(down.pick(order, 'e', true, span)).toEqual(['b', 'c', 'd', 'e']);
    const up = createRangeSelect();
    up.pick(order, 'c', false);
    expect(up.pick(order, 'a', true, span)).toEqual(['a', 'b', 'c', 'd']);
  });

  it('a heading box is the start: a shift-click below runs from the end of its group', () => {
    const r = createRangeSelect();
    r.anchorOn(['b', 'c']);
    expect(r.pick(order, 'e', true)).toEqual(['b', 'c', 'd', 'e']);
  });

  it('a heading box is the start: a shift-click above runs to the far end of its group', () => {
    const r = createRangeSelect();
    r.anchorOn(['c', 'd']);
    expect(r.pick(order, 'a', true)).toEqual(['a', 'b', 'c', 'd']);
  });

  it('a heading box replaces an earlier row anchor (the owner\'s sequence)', () => {
    const o = ['a', 'b', 'c', 'd', 'e', 'f', 'g'];
    const r = createRangeSelect();
    r.pick(o, 'g', false);
    r.anchorOn(['a', 'b']);
    expect(r.pick(o, 'd', true)).toEqual(['a', 'b', 'c', 'd']);
  });

  it('a heading anchor is used once: the shift-click becomes the anchor', () => {
    const r = createRangeSelect();
    r.anchorOn(['a', 'b']);
    r.pick(order, 'c', true);
    expect(r.pick(order, 'e', true)).toEqual(['c', 'd', 'e']);
  });

  it('a heading with no demo drawn any more makes the next shift-click a plain one', () => {
    const r = createRangeSelect();
    r.anchorOn(['x', 'y']);
    expect(r.pick(order, 'c', true)).toEqual(['c']);
  });

  it('reset forgets the anchor, a heading\'s too', () => {
    const r = createRangeSelect();
    r.anchorOn(['a', 'b']);
    r.reset();
    expect(r.pick(order, 'e', true)).toEqual(['e']);
    r.pick(order, 'a', false);
    r.reset();
    expect(r.pick(order, 'd', true)).toEqual(['d']);
  });

  it('a heading\'s demos scattered by a regroup or re-sort make the next shift-click a plain one', () => {
    const r = createRangeSelect();
    r.anchorOn(['a', 'c']);
    expect(r.pick(order, 'e', true)).toEqual(['e']);
  });

  it('a heading whose group is partly hidden by a filter starts at the nearest drawn end', () => {
    const r = createRangeSelect();
    r.anchorOn(['b', 'c', 'd']);
    const filtered = ['a', 'b', 'd', 'e'];
    expect(r.pick(filtered, 'e', true)).toEqual(['b', 'd', 'e']);
    r.anchorOn(['b', 'c', 'd']);
    expect(r.pick(filtered, 'a', true)).toEqual(['a', 'b', 'd']);
  });

  it('a shift-click inside the heading\'s own group runs from the far end of it to the click', () => {
    const r = createRangeSelect();
    r.anchorOn(['b', 'c', 'd']);
    expect(r.pick(order, 'c', true)).toEqual(['c', 'd']);
  });
});
