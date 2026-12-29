import { describe, it, expect, vi } from 'vitest';
import { playerMenuItems } from './analyzer_copy_menu.js';
import { STRINGS } from './strings.js';

const S = STRINGS.ANALYZER_COPY_MENU;

describe('playerMenuItems', () => {
  it("copies a real player's name and classic SteamID", () => {
    const copy = vi.fn();
    const [name, steamId] = playerMenuItems({ name: 'stealth', id: '76561197960265731' }, copy);
    expect(steamId.disabled).toBe(false);
    name.onSelect();
    steamId.onSelect();
    expect(copy.mock.calls).toEqual([['stealth', S.WHAT_NAME], ['STEAM_0:1:1', S.WHAT_STEAM_ID]]);
  });
  it('dims the SteamID of a player the demo has none for, and says why', () => {
    ['PLAYER_117', 'CONNECTION_4'].forEach((id) => {
      expect(playerMenuItems({ name: 'stealth', id })[1].disabled).toBe("This demo doesn't give a SteamID for this player.");
    });
  });
  it('names a SteamID as one in the log', () => {
    expect(S.copiedLog(S.WHAT_STEAM_ID)).toBe("Right-click menu: copied from the Demo Analyzer's report: SteamID.");
  });
});
