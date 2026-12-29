// TEMPORARY, dropped before the review ends: prints pictures of the Analyzer's
// copy menus to the job log as SHOT lines.
import { test, waitForBoot } from './fixtures.js';

const time = (secs) => ({ real_offset: { secs, nanos: 0 }, viewdemo_offset: { secs, nanos: 0 }, frame_index: 1 });
const player = (n, name, team, stats) => ({
  id: String(76561197960265730n + BigInt(n)), name, team, class: 'Rifleman', connection: { Connected: { client_id: n } }, stats, mortality: [], kill_streaks: [], weapon_breakdown: {},
});
const say = (secs, sender_name, sender_team, text) => ({ chat_type: 'Mm1', time: time(secs), sender_name, sender_team, sender_dead: false, text });
const REPORT = {
  file_name: 'match.dem', file_path: 'D:/demos/match.dem', file_dir: 'D:/demos', file_size_mb: 80, file_created_unix_secs: 0,
  demo_info: { demo_protocol: 5, map_name: 'dod_anzio', network_protocol: 48, playback_time: 600, playback_frames: 1000, game_directory: 'dod', demo_type: 'POV', map_checksum: 1 },
  state: {
    players: [player(1, 'stealth', 'Allies', [12, 31, 14]), player(2, 'flash', 'Allies', [8, 22, 19]), player(3, 'krieg', 'Axis', [10, 27, 20]), player(4, 'donner', 'Axis', [4, 15, 25])],
    rounds: [], chat_messages: [say(12, 'stealth', 'Allies', 'gl hf'), say(15, 'krieg', 'Axis', 'gl'), say(301, 'flash', 'Allies', 'nice shot'), say(598, 'donner', 'Axis', 'gg')],
    team_scores: { timeline: [] }, current_time: time(600), allies_are_british: false, clan_match_detected: false, kill_positions: [],
  },
};

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

test('pictures of the copy menus', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.addInitScript((report) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, new_ui: true }),
      hook_dll_override_allowed: () => true,
      analyze_demo_full: () => report,
    };
  }, REPORT);
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(async () => {
    document.querySelector('.nav-tab-btn[data-nav="demo-analyzer"]').click();
    const { openAnalyzerDemo } = await import('/src/analyzer_pane.js');
    await openAnalyzerDemo('D:/demos/match.dem');
    document.querySelector('[data-subtab="scoreboard"]').click();
  });
  await page.locator('.scoreboard-player-row', { hasText: 'flash' }).click({ button: 'right' });
  await page.locator('.context-menu-item').nth(1).hover();
  await shot(page, 'analyzer-player');
  await page.keyboard.press('Escape');
  await page.evaluate(() => document.querySelector('[data-subtab="chat"]').click());
  await page.locator('.analyzer-chat-row', { hasText: 'nice shot' }).click({ button: 'right' });
  await shot(page, 'analyzer-chat');
});
