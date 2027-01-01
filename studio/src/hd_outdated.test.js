import { describe, it, expect } from 'vitest';
import { outdatedLines } from './hd_outdated.js';

describe('outdatedLines', () => {
  it('says nothing for an empty or missing report', () => {
    expect(outdatedLines([])).toEqual([]);
    expect(outdatedLines(undefined)).toEqual([]);
    expect(outdatedLines(null)).toEqual([]);
  });

  it('gives one line per style, naming what changed and the cost', () => {
    const lines = outdatedLines([
      { style: 'ultrasharp', step: 'killfeed_icons' },
      { style: 'remacri', step: 'killfeed_icons' },
    ]);
    expect(lines).toHaveLength(2);
    expect(lines[0]).toMatch(/^ultrasharp was built with an older version: build it again to get the new kill-feed icons \(about 5 minutes\)\. /);
    expect(lines[1]).toContain('remacri');
  });

  it('warns that the even kill feed changes, naming the freeze step (#2086)', () => {
    const [line] = outdatedLines([{ style: 'ultrasharp', step: 'killfeed_icons' }]);
    expect(line).toContain('even kill feed');
    // Both forms, with the folder the command needs (#2093's round 3).
    expect(line).toContain('killfeed_icons.py <dod_addon>\\dodstudio_hd\\sprites --to-overrides ultrasharp,');
    expect(line).toContain('adding --from-shared while ultrasharp has no kill-feed atlas of its own yet');
    expect(line).toContain('has nothing to keep');
  });

  it('joins two steps of one style into one line', () => {
    const lines = outdatedLines([
      { style: 'plain', step: 'killfeed_icons' },
      { style: 'plain', step: 'killfeed_icons' },
    ]);
    expect(lines).toHaveLength(1);
    expect(lines[0].split('--from-shared')).toHaveLength(2); // the note once
  });

  it('skips a step it has no words for', () => {
    expect(outdatedLines([{ style: 'plain', step: 'something_new' }])).toEqual([]);
  });
});
