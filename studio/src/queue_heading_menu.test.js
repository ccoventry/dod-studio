// The menu of a group's heading in the demo queue (queue_heading_menu.js, #1111):
// what it holds and what each item is handed.
import { describe, it, expect, vi, beforeEach } from 'vitest';

let menuOf;
vi.mock('./row_menu.js', () => ({ startRowMenu: (list, selector, answer) => { menuOf = answer; } }));
let under;
vi.mock('./queue_heading.js', () => ({ underHeading: () => under }));
vi.mock('./shell_nodes.js', () => ({ find: () => ({ value: 'keep' }) }));

const { startQueueHeadingMenu } = await import('./queue_heading_menu.js');
const startReview = vi.fn();
const removeUnderHeading = vi.fn();
startQueueHeadingMenu({}, { startReview, removeUnderHeading });

beforeEach(() => {
  vi.clearAllMocks();
  under = { paths: ['C:/demos/a.dem', 'C:/demos/b.dem'], text: 'dod_anzio · 2 demos, 5 highlights' };
});

describe('a queue heading\'s menu', () => {
  it('has Remove last, apart from Review and in red, and says how many', () => {
    const { label, items } = menuOf({});
    expect(label).toBe('Actions for dod_anzio · 2 demos, 5 highlights');
    expect(items.map((i) => (i.separator ? '-' : i.label))).toEqual(['Review these 2 demos', '-', 'Remove these 2 demos from Queue...']);
    expect(items.at(-1).danger).toBe(true);
  });

  it('says one demo as one', () => {
    under.paths.pop();
    expect(menuOf({}).items.filter((i) => i.label).map((i) => i.label)).toEqual(['Review this demo', 'Remove this demo from Queue...']);
  });

  it('reviews the demos under it, as Review plays says, and hands them on to be removed', () => {
    const { items } = menuOf({});
    items[0].onSelect();
    expect(startReview).toHaveBeenCalledWith(under.paths, { covers: 'keep' });
    items.at(-1).onSelect();
    expect(removeUnderHeading).toHaveBeenCalledWith(under.paths, under.text);
  });
});
