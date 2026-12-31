// analyzer_report.js — the Demo Analyzer's Timeline tab: the mouse meets the
// score chart's points where they are drawn, also after the page got wider or
// narrower. Uses the Kill Map's harness (analyzer-kill-map.html).
import { test, expect } from './fixtures.js';

const DEMO = 'C:/demos/match.dem';
const at = (secs) => ({ real_offset: { secs, nanos: 0 }, viewdemo_offset: { secs, nanos: 0 }, frame_index: 1 });

const REPORT = {
  file_name: 'match.dem', file_path: DEMO, file_dir: 'C:/demos', file_size_mb: 80, file_created_unix_secs: 0,
  demo_info: {
    demo_protocol: 5, map_name: 'dod_anzio', network_protocol: 48, playback_time: 600,
    playback_frames: 1000, game_directory: 'dod', demo_type: 'HLTV', map_checksum: 1,
  },
  state: {
    players: [], rounds: [], chat_messages: [], current_time: at(600),
    team_scores: { timeline: [[at(100), 'Allies', 0], [at(200), 'Allies', 10], [at(400), 'Allies', 25]] },
    allies_are_british: false, clan_match_detected: false, kill_positions: [],
  },
};

// The chart's margin (drawTimelineChart): its last, highest point sits this far
// from the right and the top edge.
const MARGIN = 36;

async function hoverLastPoint(page) {
  const box = await page.locator('#analyzer-timeline-canvas').boundingBox();
  await page.mouse.move(box.x + box.width - MARGIN, box.y + MARGIN);
  return box.width;
}

test('the last point of the score chart answers the mouse at every page width', async ({ page }) => {
  await page.goto('/tests/e2e/analyzer-kill-map.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate((payload) => {
    window.__mockInvokeHandlers.analyze_demo_full = () => payload;
    window.__mockInvokeHandlers.browse_directory = () => ({ path: 'C:/demos', dirs: [], demos: [] });
  }, REPORT);
  await page.evaluate((path) => window.__openDemo(path), DEMO);
  await page.locator('.analyzer-subtab-btn[data-subtab="timeline"]').click();

  const tooltip = page.locator('#analyzer-timeline-tooltip');
  const wide = await hoverLastPoint(page);
  await expect(tooltip).toContainText('Allies: 25');

  for (const width of ['500px', '1000px']) {
    await page.mouse.move(0, 0);
    await expect(tooltip).toBeHidden();
    await page.evaluate((w) => { document.querySelector('#analyzer-tab-content').style.width = w; }, width);
    // Drawn for the new width, not stretched to it.
    await expect.poll(() => page.evaluate(() => {
      const canvas = document.querySelector('#analyzer-timeline-canvas');
      return canvas.width === canvas.clientWidth;
    })).toBe(true);
    expect(await hoverLastPoint(page)).not.toBe(wide);
    await expect(tooltip).toContainText('Allies: 25');
  }
});
