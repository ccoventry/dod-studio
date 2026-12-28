// analyzer_pane.js — a demo that recorded more than one map (#217).
//
// The analyzer covers only the first map of such a demo, so a notice above
// the tabs says so and offers Split now: native splits off every map of a
// minute or more (split_demo_auto; which maps is native's keep_at_least,
// tested there), the notice shows its progress, and the first demo written
// opens. Once the maps were split next to it (demo_split_status), the notice
// is a quiet line instead. A first map with no kills (#1938) says so.
import { test, expect } from './fixtures.js';

const DEMO = 'C:/demos/wsod25_grp3_h1_dyelife.dem';
const FIRST = 'C:/demos/wsod25_grp3_h1_dyelife_dod_lennon2_1.dem';

const time = (secs) => ({ real_offset: { secs, nanos: 0 }, viewdemo_offset: { secs, nanos: 0 }, frame_index: 1 });

/** One player with `kills` kills in one life. */
const killer = (kills) => ({
  id: 'STEAM_1', name: 'killer', team: 'Allies', connection: { Connected: { client_id: 0 } }, stats: [0, kills, 0],
  mortality: [], weapon_breakdown: {},
  kill_streaks: [{ slot: 0, kills: Array.from({ length: kills }, (_, i) => [time(60 + i), 'K98', 'STEAM_2']) }],
});

/** native's AnalyzerReportPayload, cut to what the Summary tab reads. The
 *  first map holds `kills` kills (#1938's notice reads them). */
function report(fileName, signonMaps, kills = 2) {
  return {
    file_name: fileName,
    file_path: `C:/demos/${fileName}`,
    file_dir: 'C:/demos',
    file_size_mb: 85,
    file_created_unix_secs: 0,
    demo_info: {
      demo_protocol: 5, map_name: 'dod_lennon2', network_protocol: 48, playback_time: 1300,
      playback_frames: 1000, game_directory: 'dod', demo_type: 'POV', map_checksum: 1,
    },
    state: {
      players: [killer(kills)],
      rounds: [],
      chat_messages: [],
      team_scores: { timeline: [] },
      current_time: time(1288),
      allies_are_british: false,
      clan_match_detected: false,
      signon_maps: signonMaps,
    },
  };
}

/**
 * Opens DEMO. `split_demo_auto` waits until the test calls
 * window.__finishSplit(), so the progress in between can be checked; with
 * `splitFails` it rejects instead.
 */
async function open(page, signonMaps, { splitFails = false, kills = 2 } = {}) {
  await page.evaluate(({ two, one, splitFails, first }) => {
    window.__mockInvokeHandlers.analyze_demo_full = ({ demoPath }) => (demoPath.endsWith('_1.dem') ? one : two);
    window.__mockInvokeHandlers.browse_directory = () => ({ path: 'C:/demos', dirs: [], demos: [] });
    window.__mockInvokeHandlers.split_demo_auto = () => new Promise((resolve, reject) => {
      window.__finishSplit = () => (splitFails
        ? reject('the disk is full')
        : resolve({
          written: [{ index: 0, path: first, map: 'dod_lennon2', seconds: 1290, size_bytes: 84000000 }],
          left_out: [{ index: 1, map: 'dod_lennon2', seconds: 14 }],
          cancelled: false,
        }));
    });
  }, {
    two: report('wsod25_grp3_h1_dyelife.dem', signonMaps, kills),
    one: report('wsod25_grp3_h1_dyelife_dod_lennon2_1.dem', ['dod_lennon2']),
    splitFails,
    first: FIRST,
  });
  await page.evaluate((path) => window.__openDemo(path), DEMO);
}

const progress = (page, path, p) => page.evaluate(({ path, p }) => window.__mockEmit('split_progress', { path, progress: p }), { path, p });

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/analyzer-multimap.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

test('a demo with two maps says so above the tabs', async ({ page }) => {
  await open(page, ['dod_lennon2', 'dod_lennon2']);
  const banner = page.locator('#analyzer-multimap-banner');
  await expect(banner).toBeVisible();
  await expect(banner).toContainText('This demo recorded 2 maps (dod_lennon2, dod_lennon2).');
  await expect(banner).toContainText('Only the first is analysed');
  await expect(banner.locator('button')).toHaveText('Split now');
});

test('a demo not split yet says only the first map is used, and offers Split now', async ({ page }) => {
  await page.evaluate(() => { window.__mockInvokeHandlers.demo_split_status = () => ({ split: false, files: [] }); });
  await open(page, ['dod_lennon2', 'dod_anzio']);
  const banner = page.locator('#analyzer-multimap-banner');
  await expect(banner).toContainText('Only the first is analysed, and highlights and captures use it too. Split it to use the rest.');
  await expect(banner.locator('button')).toHaveText('Split now');
  await expect(banner).not.toHaveClass(/analyzer-multimap-quiet/);
  expect(await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'demo_split_status')?.args))
    .toEqual({ path: DEMO, maps: ['dod_lennon2', 'dod_anzio'], minSeconds: 60 });
});

test('a demo already split next to it gets a quiet line naming the files, with no button', async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_split_status = () => ({ split: true, files: ['a_split1_lennon2.dem', 'a_split2_anzio.dem'] });
  });
  await open(page, ['dod_lennon2', 'dod_anzio']);
  const banner = page.locator('#analyzer-multimap-banner');
  await expect(banner).toHaveText('This demo recorded 2 maps (dod_lennon2, dod_anzio) and was already split. This report covers the first.');
  await expect(banner).toHaveClass(/analyzer-multimap-quiet/);
  await expect(banner).toHaveAttribute('title', 'Split next to it into: a_split1_lennon2.dem, a_split2_anzio.dem');
  await expect(banner.locator('button')).toHaveCount(0);
  // Not a warning: no gold.
  await expect(banner).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

test('a first map with no kills says so, and keeps Split now (#1938)', async ({ page }) => {
  await page.evaluate(() => { window.__mockInvokeHandlers.demo_split_status = () => ({ split: false, files: [] }); });
  await open(page, ['dod_lennon2', 'dod_anzio', 'dod_anzio'], { kills: 0 });
  const banner = page.locator('#analyzer-multimap-banner');
  await expect(banner).toContainText('Only the first is analysed, and no one gets a kill on it before the map change: everything after it is left out.');
  await expect(banner.locator('button')).toHaveText('Split now');
});

test('a first map with no kills stays a warning once split, pointing to the split demos (#1938)', async ({ page }) => {
  await page.evaluate(() => { window.__mockInvokeHandlers.demo_split_status = () => ({ split: true, files: ['a_dod_anzio_3.dem'] }); });
  await open(page, ['dod_lennon2', 'dod_anzio', 'dod_anzio'], { kills: 0 });
  const banner = page.locator('#analyzer-multimap-banner');
  await expect(banner).toHaveText('This demo recorded 3 maps (dod_lennon2, dod_anzio, dod_anzio) and was already split. '
    + 'This report covers only the first, where no one gets a kill: open the split demos for the rest.');
  await expect(banner).not.toHaveClass(/analyzer-multimap-quiet/);
  await expect(banner.locator('button')).toHaveCount(0);
});

test('a one-map demo, or an older cache entry with no map list, shows nothing', async ({ page }) => {
  await open(page, ['dod_lennon2']);
  await expect(page.locator('#analyzer-multimap-banner')).toBeHidden();
  await open(page, undefined);
  await expect(page.locator('#analyzer-multimap-banner')).toBeHidden();
});

test('Split now shows its progress at once and as native reports it', async ({ page }) => {
  await open(page, ['dod_lennon2', 'dod_lennon2']);
  const banner = page.locator('#analyzer-multimap-banner');
  await banner.locator('button').click();
  await expect(banner.locator('button')).toBeDisabled();
  await expect(banner.locator('.split-progress-text')).toHaveText('Reading the demo… 0%');

  await progress(page, DEMO, { fraction: 0.2, stage: 'reading', map: '', part: 0, parts: 0 });
  await expect(banner.locator('.split-progress-text')).toHaveText('Reading the demo… 20%');
  await expect(banner.locator('.progress-bar-fill')).toHaveAttribute('style', /width: 20%/);
  await progress(page, DEMO, { fraction: 0.55, stage: 'writing', map: 'dod_lennon2', part: 1, parts: 1 });
  await expect(banner.locator('.split-progress-text')).toHaveText('Writing dod_lennon2… 55%');
  // Another demo's split is not this one's.
  await progress(page, 'C:/demos/other.dem', { fraction: 0.9, stage: 'checking', map: 'dod_anzio', part: 1, parts: 1 });
  await expect(banner.locator('.split-progress-text')).toHaveText('Writing dod_lennon2… 55%');
});

test('Split now splits off the long maps, then opens the first demo written', async ({ page }) => {
  await open(page, ['dod_lennon2', 'dod_lennon2']);
  await page.locator('#analyzer-multimap-banner button').click();
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'split_demo_auto')?.args))
    .toEqual({ path: DEMO, minSeconds: 60 });
  await page.evaluate(() => window.__finishSplit());

  await expect(page.locator('#analyzer-current-file')).toHaveText('wsod25_grp3_h1_dyelife_dod_lennon2_1.dem');
  await expect(page.locator('#analyzer-multimap-banner')).toBeHidden();
  await expect(page.locator('#toast-container')).toContainText('Split into 1 demo: wsod25_grp3_h1_dyelife_dod_lennon2_1.dem');
  // The 14 s of the next half isn't written, and the toast says so (#2368).
  await expect(page.locator('#toast-container'))
    .toContainText('Left out 1 map under a minute, still in wsod25_grp3_h1_dyelife.dem: dod_lennon2 (14.0 s).');
});

test('a failed split says why and leaves the button usable', async ({ page }) => {
  await open(page, ['dod_lennon2', 'dod_lennon2'], { splitFails: true });
  const banner = page.locator('#analyzer-multimap-banner');
  await banner.locator('button').click();
  await page.waitForFunction(() => typeof window.__finishSplit === 'function');
  await page.evaluate(() => window.__finishSplit());
  await expect(banner).toContainText('Could not split it: the disk is full');
  await expect(banner.locator('.split-progress')).toHaveCount(0);
  await expect(banner.locator('button')).toBeEnabled();
  await expect(page.locator('#analyzer-current-file')).toHaveText('wsod25_grp3_h1_dyelife.dem');
});
