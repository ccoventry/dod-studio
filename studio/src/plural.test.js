import { describe, expect, it } from 'vitest';
import { counted, countedWithCommas, plural } from './plural.js';

describe('plural', () => {
  it('gives the singular word for exactly one', () => {
    expect(plural(1, 'take', 'takes')).toBe('take');
    expect(plural('1', 'copy', 'copies')).toBe('copy');
  });

  it('gives the plural word for every other count', () => {
    for (const n of [0, 2, 11, 1.5, '1,204', -1]) {
      expect(plural(n, 'take', 'takes'), String(n)).toBe('takes');
    }
  });
});

describe('counted', () => {
  it('puts the count before the word that fits it', () => {
    expect(counted(1, 'take', 'takes')).toBe('1 take');
    expect(counted(0, 'take', 'takes')).toBe('0 takes');
    expect(counted(3, 'entry', 'entries')).toBe('3 entries');
  });
});

it('countedWithCommas puts commas in a big count', () => {
  expect(countedWithCommas(1, 'demo', 'demos')).toBe('1 demo');
  expect(countedWithCommas(43053, 'demo', 'demos')).toBe('43,053 demos');
});
