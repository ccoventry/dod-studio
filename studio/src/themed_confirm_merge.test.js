import { describe, it, expect, vi } from 'vitest';
import { createMergedQuestion } from './themed_confirm_merge.js';
import { themedConfirm, dismissThemedConfirm, isThemedConfirmOpen } from './themed_confirm.js';

// A run of splits each asking about identical copies (#2130): no question
// may be lost to the one after it.

/** A question over the real themed dialog, recording each list it drew. */
function question(more = {}) {
  const drawn = [];
  const onAnswer = vi.fn();
  const add = createMergedQuestion({
    ask: (items, replacedAnswer) => {
      drawn.push(items);
      return themedConfirm('copies?', { replacedAnswer });
    },
    onAnswer,
    ...more,
  });
  return { add, drawn, onAnswer };
}

const nextTick = () => new Promise((resolve) => { setTimeout(resolve, 0); });
const settle = async () => { for (let i = 0; i < 10; i += 1) await Promise.resolve(); };

describe('a question more callers add to while it is open (#2130)', () => {
  it('takes a second caller\'s items into the open dialog, drawn again with both lists', async () => {
    const { add, drawn } = question();
    const first = add(['a.dem']);
    await settle();
    const second = add(['b.dem']);
    await settle();
    expect(drawn).toEqual([['a.dem'], ['a.dem', 'b.dem']]);
    dismissThemedConfirm(true);
    expect(await Promise.all([first, second])).toEqual([true, true]);
  });

  it('acts on the one answer once, for every item', async () => {
    const { add, onAnswer } = question();
    const first = add(['a.dem']);
    await settle();
    const second = add(['b.dem', 'c.dem']);
    await settle();
    dismissThemedConfirm(false);
    await Promise.all([first, second]);
    expect(onAnswer).toHaveBeenCalledExactlyOnceWith(false, ['a.dem', 'b.dem', 'c.dem']);
  });

  it('asks a new question for items added after the answer', async () => {
    const { add, drawn, onAnswer } = question();
    const first = add(['a.dem']);
    await settle();
    dismissThemedConfirm(true);
    await first;
    const second = add(['b.dem']);
    await settle();
    expect(drawn).toEqual([['a.dem'], ['b.dem']]);
    dismissThemedConfirm(false);
    expect(await second).toBe(false);
    expect(onAnswer.mock.calls).toEqual([[true, ['a.dem']], [false, ['b.dem']]]);
  });

  it('joins items the way `merge` says', async () => {
    const { add, drawn } = question({ merge: (items, more) => [...new Set([...items, ...more])] });
    const first = add(['a.dem']);
    await settle();
    add(['a.dem', 'b.dem']);
    await settle();
    expect(drawn.at(-1)).toEqual(['a.dem', 'b.dem']);
    dismissThemedConfirm(true);
    await first;
  });

  it('is asked again with its items once another dialog that took its place closes', async () => {
    const { add, drawn } = question({ io: { dialogOpen: () => isThemedConfirmOpen(), wait: nextTick } });
    const asked = add(['a.dem']);
    await settle();
    const other = themedConfirm('missing demo?');
    await settle();
    dismissThemedConfirm(false);
    expect(await other).toBe(false);
    await vi.waitFor(() => expect(drawn).toHaveLength(2));
    expect(drawn[1]).toEqual(['a.dem']);
    dismissThemedConfirm(true);
    expect(await asked).toBe(true);
  });

  it('waits while another themed dialog is open instead of taking its place', async () => {
    let open = 2;
    const { add, drawn } = question({ io: { dialogOpen: () => open > 0, wait: async () => { open -= 1; } } });
    const asked = add(['a.dem']);
    await vi.waitFor(() => expect(drawn).toHaveLength(1));
    expect(open).toBe(0);
    dismissThemedConfirm(true);
    expect(await asked).toBe(true);
  });

  it('takes items added while it waits for its turn, and draws them once', async () => {
    let open = true;
    const { add, drawn } = question({ io: { dialogOpen: () => open, wait: nextTick } });
    const first = add(['a.dem']);
    const second = add(['b.dem']);
    await settle();
    expect(drawn).toEqual([]);
    open = false;
    await vi.waitFor(() => expect(drawn).toEqual([['a.dem', 'b.dem']]));
    dismissThemedConfirm(true);
    expect(await Promise.all([first, second])).toEqual([true, true]);
  });
});
