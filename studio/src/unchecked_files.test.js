import { describe, it, expect } from 'vitest';
import { badStartSentence, emptySentence, unreadSentence, withSentences } from './unchecked_files.js';

const unread = (n) => Array.from({ length: n }, (_, i) => ({ path: `C:\\demos\\m${i + 1}.dem`, error: 'in use' }));

describe('the files a search could say nothing about', () => {
  it('names one, and says why it could not be read', () => {
    expect(unreadSentence(unread(1))).toBe("1 file couldn't be read, so it wasn't checked: m1.dem (in use).");
  });

  it('names three of many and counts the rest', () => {
    expect(unreadSentence(unread(5)))
      .toBe("5 files couldn't be read, so they weren't checked: m1.dem (in use), m2.dem (in use), m3.dem (in use) and 2 more.");
  });

  it('says a file with no demo in it is not one that was checked', () => {
    expect(emptySentence(['C:\\demos\\a.dem']))
      .toBe('1 file has no demo in it (empty, only zeros, or cut off at the very start), so there is nothing to repair: a.dem.');
  });

  it('never says a file whose start is damaged holds nothing', () => {
    expect(badStartSentence(['C:\\demos\\a.dem']))
      .toBe("1 file doesn't start like a demo, which Repair can't mend: a.dem. Its recording may still be there, so keep it.");
  });

  it('adds nothing when every file was read', () => {
    expect(withSentences('Nothing.', emptySentence([]), badStartSentence([]), unreadSentence([]))).toBe('Nothing.');
  });
});
