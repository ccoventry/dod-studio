import { describe, it, expect } from 'vitest';
import { unsavedTargetLine } from './unsaved_target.js';

describe('unsavedTargetLine (#1747)', () => {
  it('names the loaded project file, not its folder', () => {
    const line = unsavedTargetLine('C:\\Users\\<name>\\Projects\\myproject.dodstudio');
    expect(line).toContain('myproject.dodstudio');
    expect(line).not.toContain('Projects');
  });
  it('says the session is not a project yet when none is loaded', () => {
    for (const none of [null, undefined, '']) {
      expect(unsavedTargetLine(none)).toMatch(/isn't saved to a project yet/);
    }
  });
});
