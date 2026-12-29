import { describe, it, expect } from 'vitest';
import { newerHlaeHtml } from './hlae_update.js';
import { doneSummary } from './setup_card.js';

const NEWER = {
  latest: '2.195.0',
  installed: '2.192.4',
  tested: '2.194.0',
  untested: true,
  url: 'https://github.com/advancedfx/advancedfx/releases/tag/v2.195.0',
};

describe("the HLAE step's note on a newer HLAE", () => {
  it('is empty when there is none', () => {
    expect(newerHlaeHtml(null)).toBe('');
    expect(newerHlaeHtml(undefined)).toBe('');
  });

  it('names the new one, the installed one and the tested one', () => {
    const html = newerHlaeHtml(NEWER);
    expect(html).toContain('HLAE 2.195.0 is out. You have 2.192.4.');
    expect(html).toContain('last tested with 2.194.0, so if you try the new one');
  });

  it('gives no advice on one DoD Studio was tested with', () => {
    const html = newerHlaeHtml({ ...NEWER, latest: '2.194.0', untested: false });
    expect(html).toContain('DoD Studio was last tested with 2.194.0.');
    expect(html).not.toContain('keep the one you have');
  });
});

describe("the HLAE step's line in the list of steps", () => {
  it('says a newer one is out, before the path', () => {
    const snapshot = { hlaePath: 'C:\\HLAE\\HLAE.exe', newerHlae: NEWER };
    expect(doneSummary('hlae', snapshot)).toBe('2.195.0 is out · C:\\HLAE\\HLAE.exe');
  });

  it('is the path alone otherwise', () => {
    expect(doneSummary('hlae', { hlaePath: 'C:\\HLAE\\HLAE.exe', newerHlae: null })).toBe('C:\\HLAE\\HLAE.exe');
  });
});
