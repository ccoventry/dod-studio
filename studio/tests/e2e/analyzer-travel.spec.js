// Distance walked in the Player Details tab (#448): the card shows metres and
// how long the player was followed, and a dash for a player never followed
// (or a report without the field), never 0 m.
import { test, expect } from './fixtures.js';

const DEMO = 'C:/demos/match.dem';
const time = (secs) => ({ real_offset: { secs, nanos: 0 }, viewdemo_offset: { secs, nanos: 0 }, frame_index: 1 });

const player = (id, name, team, extra = {}) => ({
  id, name, team, connection: { Connected: { client_id: 0 } }, stats: [0, 0, 0], mortality: [],
  kill_streaks: [], weapon_breakdown: {}, ...extra,
});

const report = () => ({
  file_name: 'match.dem', file_path: DEMO, file_dir: 'C:/demos', file_size_mb: 80, file_created_unix_secs: 0,
  demo_info: {
    demo_protocol: 5, map_name: 'dod_anzio', network_protocol: 48, playback_time: 600,
    playback_frames: 1000, game_directory: 'dod', demo_type: 'POV', map_checksum: 1,
  },
  state: {
    players: [
      // 39,370 units is 1,000 m; 4,000 units is 101.6 m.
      player('STEAM_1', 'walker', 'Allies', { travel: { distance: 39370.1, seconds: 600 } }),
      player('STEAM_2', 'short', 'Axis', { travel: { distance: 4000, seconds: 90 } }),
      player('STEAM_3', 'unseen', 'Axis', { travel: { distance: 0, seconds: 0 } }),
      player('STEAM_4', 'no field', 'Axis'),
    ],
    rounds: [], chat_messages: [], team_scores: { timeline: [] }, current_time: time(600),
    allies_are_british: false, clan_match_detected: false, kill_positions: [],
  },
});

async function openPlayer(page, id) {
  await page.evaluate((payload) => {
    window.__mockInvokeHandlers.analyze_demo_full = () => payload;
    window.__mockInvokeHandlers.browse_directory = () => ({ path: 'C:/demos', dirs: [], demos: [] });
  }, report());
  await page.evaluate((path) => window.__openDemo(path), DEMO);
  await page.locator('.analyzer-subtab-btn[data-subtab="player-details"]').click();
  await page.locator('#player-details-select').selectOption(id);
}

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/analyzer-kill-map.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

const card = (page) => page.locator('.analyzer-stat-card', { hasText: 'Distance Walked' });

test('the card shows kilometres past 1,000 m and how long the player was followed', async ({ page }) => {
  await openPlayer(page, 'STEAM_1');
  await expect(card(page)).toContainText('1.00 km');
  await expect(card(page)).toContainText('followed 10 min 0 s');
});

test('a shorter walk is in whole metres', async ({ page }) => {
  await openPlayer(page, 'STEAM_2');
  await expect(card(page)).toContainText('102 m');
  await expect(card(page)).toContainText('followed 1 min 30 s');
});

test('a player never followed, or with no stat, shows a dash and no badge', async ({ page }) => {
  for (const id of ['STEAM_3', 'STEAM_4']) {
    await openPlayer(page, id);
    await expect(card(page).locator('.stat-value')).toHaveText('—');
    await expect(card(page).locator('.stat-badge')).toHaveText('');
  }
});
