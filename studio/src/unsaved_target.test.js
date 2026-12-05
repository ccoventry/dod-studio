import { describe, it, expect } from 'vitest';
import { unsavedTargetLine, unsavedPromptWording } from './unsaved_target.js';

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

describe('unsavedTargetLine for a project saved by a newer build (#1747)', () => {
  it('says Save will ask where to put a copy, not that it writes the file', () => {
    const line = unsavedTargetLine('C:\\Users\\<name>\\Projects\\myproject.dodstudio', { needsCopy: true });
    expect(line).toContain('myproject.dodstudio');
    expect(line).not.toContain('Projects');
    expect(line).toMatch(/ask where to put a copy/);
    expect(line).not.toMatch(/Save writes to/);
  });
  it('has no copy to make without a project', () => {
    expect(unsavedTargetLine(null, { needsCopy: true })).toMatch(/isn't saved to a project yet/);
  });
});

describe('unsavedPromptWording (#1747)', () => {
  it('says Close only when the prompt guards closing', () => {
    expect(unsavedPromptWording(true)).toMatchObject({ save: 'Save & Close', discard: 'Close Without Saving' });
    expect(unsavedPromptWording(true).message).toMatch(/before closing/);
  });
  it("says Save and Don't Save for any other prompt", () => {
    const w = unsavedPromptWording(false);
    expect(w).toMatchObject({ save: 'Save', discard: "Don't Save" });
    expect(w.message).not.toMatch(/clos/i);
  });
});
