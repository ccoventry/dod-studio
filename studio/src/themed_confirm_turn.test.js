import { describe, it, expect, vi } from 'vitest';
import { confirmInTurn } from './themed_confirm_turn.js';
import { themedConfirm, dismissThemedConfirm } from './themed_confirm.js';

const io = (over = {}) => ({ confirm: themedConfirm, dialogOpen: () => false, wait: async () => {}, ...over });

describe('confirmInTurn (#1963)', () => {
  it('waits until no other dialog is open', async () => {
    let open = 3;
    const confirm = vi.fn(async () => true);
    const answer = await confirmInTurn('?', { title: 't' }, { io: io({ confirm, dialogOpen: () => open > 0, wait: async () => { open -= 1; } }) });
    expect(answer).toBe(true);
    expect(open).toBe(0);
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(confirm.mock.calls[0]).toEqual(['?', expect.objectContaining({ title: 't' })]);
  });

  it('is asked again when another dialog took its place, and gets its own answer', async () => {
    const confirm = vi.fn(themedConfirm);
    const asked = confirmInTurn('copies?', {}, { io: io({ confirm }) });
    const other = themedConfirm('missing demo?');
    dismissThemedConfirm(false);
    expect(await other).toBe(false);
    await vi.waitFor(() => expect(confirm).toHaveBeenCalledTimes(2));
    dismissThemedConfirm(true);
    expect(await asked).toBe(true);
  });

  it('is dropped once what it asks about is gone, waiting or replaced', async () => {
    const confirm = vi.fn();
    let wanted = true;
    expect(await confirmInTurn('?', {}, { stillWanted: () => wanted, io: io({ confirm, dialogOpen: () => true, wait: async () => { wanted = false; } }) })).toBeNull();
    expect(confirm).not.toHaveBeenCalled();
  });
});

describe('themedConfirm', () => {
  it('tells a replaced caller only when it gave an answer for that', async () => {
    const plain = vi.fn();
    themedConfirm('a').then(plain);
    const told = themedConfirm('b', { replacedAnswer: 'gone' });
    const last = themedConfirm('c');
    expect(await told).toBe('gone');
    dismissThemedConfirm(true);
    expect(await last).toBe(true);
    expect(plain).not.toHaveBeenCalled();
  });
});
