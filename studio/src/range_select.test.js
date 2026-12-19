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
});
