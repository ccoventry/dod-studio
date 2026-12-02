import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { handTickTitle } = await import('./same_highlight_rows.js');
const { STRINGS } = await import('./strings.js');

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
