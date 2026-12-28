import { describe, it, expect } from 'vitest';
import { isRefusedPreview, previewErrorText } from './preview_error.js';

describe('preview_error (#2269)', () => {
  it('tells a refusal from a failure', () => {
    expect(isRefusedPreview({ message: 'x', refused: true })).toBe(true);
    expect(isRefusedPreview({ message: 'x', refused: false })).toBe(false);
    expect(isRefusedPreview('pipe closed')).toBe(false);
    expect(isRefusedPreview(null)).toBe(false);
  });

  it('shows the message, plain text, or JSON, never [object Object]', () => {
    expect(previewErrorText({ message: 'The game can\'t open a.dem', refused: true })).toBe('The game can\'t open a.dem');
    expect(previewErrorText('Background task crashed')).toBe('Background task crashed');
    expect(previewErrorText({ other: 1 })).toBe('{"other":1}');
  });
});
