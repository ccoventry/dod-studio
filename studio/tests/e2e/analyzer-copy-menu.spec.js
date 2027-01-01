// The right-click menus in the Demo Analyzer's report (analyzer_copy_menu.js,
// #1111) — driven against tests/e2e/analyzer-kill-map.html, whose sub-tab
// buttons this turns into the two it needs.
import { test, expect } from './fixtures.js';

test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

const DEMO = 'C:/demos/match.dem';
const time = (secs) => ({ real_offset: { secs, nanos: 0 }, viewdemo_offset: { secs, nanos: 0 }, frame_index: 1 });
const player = (id, name, team) => ({
  id, name, team, connection: { Connected: { client_id: 0 } }, stats: [5, 4, 3], mortality: [], kill_streaks: [], weapon_breakdown: {},
});

const REPORT = {
  file_name: 'match.dem', file_path: DEMO, file_dir: 'C:/demos', file_size_mb: 80, file_created_unix_secs: 0,
  demo_info: {
    demo_protocol: 5, map_name: 'dod_anzio', network_protocol: 48, playback_time: 600,
    playback_frames: 1000, game_directory: 'dod', demo_type: 'POV', map_checksum: 1,
  },
  state: {
    players: [player('76561197960265731', 'ste"alth <3 &lt;', 'Allies'), player('PLAYER_3', 'Bot Fritz', 'Axis')],
    rounds: [],
    chat_messages: [{ chat_type: 'Mm2', time: time(75), sender_name: 'ste"alth <3 &lt;', sender_team: 'Allies', sender_dead: true, text: 'rush  middle' }],
    team_scores: { timeline: [] }, current_time: time(600), allies_are_british: false, clan_match_detected: false, kill_positions: [],
  },
};

async function openTab(page, subtab) {
  await page.goto('/tests/e2e/analyzer-kill-map.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(({ payload, name }) => {
    document.querySelector('[data-subtab="kill-map"]').dataset.subtab = name;
    window.__mockInvokeHandlers.analyze_demo_full = () => payload;
    window.__mockInvokeHandlers.browse_directory = () => ({ path: 'C:/demos', dirs: [], demos: [] });
  }, { payload: REPORT, name: subtab });
  await page.evaluate((path) => window.__openDemo(path), DEMO);
  await page.locator(`[data-subtab="${subtab}"]`).click();
}

const item = (page, label) => page.locator('.context-menu').getByRole('menuitem', { name: label, exact: true });
const copied = (page) => page.evaluate(() => navigator.clipboard.readText());

test("a scoreboard player's name and SteamID are copied, and the row isn't picked", async ({ page }) => {
  await openTab(page, 'scoreboard');
  const row = page.locator('.scoreboard-player-row', { hasText: 'ste"alth' });
  await row.click({ button: 'right' });
  await item(page, 'Copy name').click();
  await expect.poll(() => copied(page)).toBe('ste"alth <3 &lt;');
  await row.click({ button: 'right' });
  await item(page, 'Copy SteamID').click();
  await expect.poll(() => copied(page)).toBe('STEAM_0:1:1');
  await expect(row).toHaveAttribute('style', /^(?!.*background)/);

  await page.locator('.scoreboard-player-row', { hasText: 'Bot Fritz' }).click({ button: 'right' });
  await expect(item(page, 'Copy SteamID')).toHaveAttribute('aria-disabled', 'true');
});

test('a chat line is copied as it reads', async ({ page }) => {
  await openTab(page, 'chat');
  const line = page.locator('.analyzer-chat-row');
  await line.click({ button: 'right' });
  await item(page, 'Copy line').click();
  const text = await line.evaluate((el) => el.textContent.trim());
  expect(text).toContain('ste"alth <3 &lt;: rush');
  await expect.poll(() => copied(page)).toBe(text);
});

test('Shift+F10 works on the line or the player last clicked', async ({ page }) => {
  await openTab(page, 'chat');
  await page.locator('.analyzer-chat-row').click();
  await page.keyboard.press('Shift+F10');
  await expect(item(page, 'Copy line')).toBeFocused();
  await page.keyboard.press('Escape');
  await openTab(page, 'scoreboard');
  await page.locator('.scoreboard-player-row', { hasText: 'ste"alth' }).click();
  await page.keyboard.press('Shift+F10');
  await expect(item(page, 'Copy name')).toBeFocused();
});
