import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

import { createMergedQuestion } from './themed_confirm_merge.js';
import { themedConfirm, dismissThemedConfirm, isThemedConfirmOpen } from './themed_confirm.js';

// A run of splits each asking about identical copies (#2130): no question
// may be lost to the one after it.

/** A question over the real themed dialog, recording each list it drew,
 *  whether it drew an open question again and each activity-log line. */
function question(more = {}) {
  const drawn = [];
  const redrawn = [];
  const logs = [];
  const onAnswer = vi.fn();
  const add = createMergedQuestion({
    name: 'Copies',
    ask: (items, replacedAnswer, redraw) => {
      drawn.push(items);
      redrawn.push(redraw);
      return themedConfirm('copies?', { replacedAnswer, redraw });
    },
    onAnswer,
    log: (line) => logs.push(line),
    ...more,
  });
  return { add, drawn, redrawn, logs, onAnswer };
}

const nextTick = () => new Promise((resolve) => { setTimeout(resolve, 0); });
const settle = async () => { for (let i = 0; i < 10; i += 1) await Promise.resolve(); };

describe('a question more callers add to while it is open (#2130)', () => {
  it('takes a second caller\'s items into the open dialog, drawn again with both lists', async () => {
    const { add, drawn, redrawn } = question();
    const first = add(['a.dem']);
    await settle();
    const second = add(['b.dem']);
    await settle();
    expect(drawn).toEqual([['a.dem'], ['a.dem', 'b.dem']]);
    // Only the second is the open question again: a dialog drawn over it stays there.
    expect(redrawn).toEqual([false, true]);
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

  it('an add right after the answer asks a question of its own', async () => {
    const { add, drawn, onAnswer } = question();
    const first = add(['a.dem']);
    await settle();
    dismissThemedConfirm(true);
    await Promise.resolve();
    const second = add(['b.dem']);
    expect(await first).toBe(true);
    expect(onAnswer).toHaveBeenCalledWith(true, ['a.dem']);
    await settle();
    expect(drawn).toEqual([['a.dem'], ['b.dem']]);
    dismissThemedConfirm(false);
    expect(await second).toBe(false);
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

  it('logs each scan that adds to the open question, with the count it now lists', async () => {
    const { add, logs } = question();
    const first = add(['a.dem']);
    await settle();
    add(['b.dem', 'c.dem']);
    await settle();
    expect(logs).toEqual(['[dialog] "Copies" now lists 3 items, added by 2 scans']);
    dismissThemedConfirm(true);
    await first;
  });

  it('logs the question asked again after another dialog took its place', async () => {
    const { add, drawn, logs } = question({ io: { dialogOpen: () => isThemedConfirmOpen(), wait: nextTick } });
    const asked = add(['a.dem']);
    await settle();
    const other = themedConfirm('missing demo?');
    await settle();
    dismissThemedConfirm(false);
    await other;
    await vi.waitFor(() => expect(drawn).toHaveLength(2));
    expect(logs).toEqual(['[dialog] "Copies" asked again with 1 item, after another dialog took its place']);
    dismissThemedConfirm(true);
    await asked;
  });

  it('is not drawn again when none of its items is kept once the dialog that took its place closes', async () => {
    let queued = ['a.dem'];
    const { add, drawn, logs, onAnswer } = question({
      keep: (items) => items.filter((item) => queued.includes(item)),
      io: { dialogOpen: () => isThemedConfirmOpen(), wait: nextTick },
    });
    const asked = add(['a.dem']);
    await settle();
    const other = themedConfirm('open another project?');
    await settle();
    queued = [];
    dismissThemedConfirm(true);
    await other;
    expect(await asked).toBeNull();
    expect(drawn).toEqual([['a.dem']]);
    expect(onAnswer).not.toHaveBeenCalled();
    expect(logs).toEqual(['[dialog] "Copies" not asked: nothing it listed is in the queue any more']);
  });

  it('acts on the answer only for the items still kept', async () => {
    let queued = ['a.dem', 'b.dem'];
    const { add, onAnswer } = question({ keep: (items) => items.filter((item) => queued.includes(item)) });
    const asked = add(['a.dem', 'b.dem']);
    await settle();
    queued = ['b.dem'];
    dismissThemedConfirm(true);
    expect(await asked).toBe(true);
    expect(onAnswer).toHaveBeenCalledExactlyOnceWith(true, ['b.dem']);
  });

  it('a question whose dialog failed to open leaves the next caller a question of its own', async () => {
    let fail = true;
    const { add, drawn } = question({
      ask: (items, replacedAnswer) => {
        if (fail) {
          fail = false;
          throw new Error('no dialog');
        }
        drawn.push(items);
        return themedConfirm('copies?', { replacedAnswer });
      },
    });
    await expect(add(['a.dem'])).rejects.toThrow('no dialog');
    const second = add(['b.dem']);
    await settle();
    expect(drawn).toEqual([['b.dem']]);
    dismissThemedConfirm(true);
    expect(await second).toBe(true);
  });
});
