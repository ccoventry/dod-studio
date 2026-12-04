import { describe, it, expect } from 'vitest';
import { settingName, unreadSettingsLine } from './settings_unread_notice.js';

describe('the toast for settings kept unread (#1623)', () => {
  it('names a setting from its path in the file', () => {
    expect(settingName('/render_codec')).toBe('render codec');
    expect(settingName('/players/crosshair_fallback')).toBe('players crosshair fallback');
  });

  it('says nothing when every value was read', () => {
    expect(unreadSettingsLine([])).toBeNull();
    expect(unreadSettingsLine(undefined)).toBeNull();
  });

  it('names the settings, the first three and a count of the rest', () => {
    expect(unreadSettingsLine(['/render_codec'])).toContain('render codec');
    const many = unreadSettingsLine(['/a', '/b', '/c', '/d', '/e']);
    expect(many).toContain('a, b, c and 2 more');
    expect(many).not.toContain('d,');
  });
});
