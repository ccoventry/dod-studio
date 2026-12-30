import { describe, it, expect, vi } from 'vitest';
import { tellOpenedBeside } from './opened_beside.js';
import { STRINGS } from './strings.js';

describe('tellOpenedBeside', () => {
  it('says why there is a second window, until the user closes it', async () => {
    const toast = vi.fn();
    await tellOpenedBeside({ take: async () => true, toast });
    expect(toast).toHaveBeenCalledTimes(1);
    const [text, type, , options] = toast.mock.calls[0];
    expect(text).toBe(STRINGS.OPENED_BESIDE);
    expect(type).toBe('warning');
    expect(options).toEqual({ sticky: true });
  });

  it('says nothing in any other window', async () => {
    const toast = vi.fn();
    await tellOpenedBeside({ take: async () => false, toast });
    await tellOpenedBeside({ take: async () => undefined, toast });
    expect(toast).not.toHaveBeenCalled();
  });
});
