import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';

// main.js once wrapped the settings save for the close guard in a function
// that returned nothing, so a failed save still closed Studio (#2012). The
// guard now takes the flush and the save as they are; this keeps a wrapper
// from coming back.
describe('main.js wires the close guard (#2012)', () => {
  const main = readFileSync(new URL('./main.js', import.meta.url), 'utf8');
  const call = main.match(/startCloseGuard\(\{[^}]*\}\)/s)?.[0];

  it('passes the review-library flush and the settings save unwrapped', () => {
    expect(call).toBeDefined();
    expect(call).toMatch(/flushReviewLibrary: reviewLibrary\.flush\b/);
    expect(call).toMatch(/[{,]\s*persistAppSettings\s*[,}]/);
    expect(call).not.toMatch(/persistAppSettings:/);
  });

  it("passes the updater's own steps the same two unwrapped (#2206)", () => {
    const updater = main.match(/createPrepareToQuit\(\{[^}]*\}\)/s)?.[0];
    expect(updater).toBeDefined();
    expect(updater).toMatch(/flushReviewLibrary: reviewLibrary\.flush\b/);
    expect(updater).toMatch(/[{,]\s*persistAppSettings\s*[,}]/);
    expect(updater).not.toMatch(/persistAppSettings:/);
  });

  it('hands the updater what says a Review is running (#2206)', () => {
    const updater = main.match(/initUpdater\(\{.*?\}\) \}\);/s)?.[0];
    expect(updater).toMatch(/isReviewing: \(\) => reviewMode\.isReviewing\(\)/);
  });
});
