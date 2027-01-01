// Review highlights plays the demos in the queue's order (#1741): the real
// button over the real queue, driven against the real shell (sizing-data.js),
// comparing the demos sent to the game with the rows on screen.
import { test, expect } from './fixtures.js';
import { bootWithDemos, makeDemos } from './sizing-data.js';

// In the order they are added. Different maps, so no highlight counts as
// another demo's (#1584).
const ADDED = [['c.dem', 'dod_flash'], ['a.dem', 'dod_caen'], ['d.dem', 'dod_anzio'], ['b.dem', 'dod_avalanche']];

const queue = () => makeDemos(ADDED.length).map((demo, i) => {
  const [name, map] = ADDED[i];
  const path = `D:/demos/${name}`;
  const streaks = demo.streaks.map((s) => ({ ...s, source_demo: path, curation: '' }));
  return { ...demo, name, path, map_name: map, signon_maps: [map], streaks, is_pov: true, local_player_index: 2, missing: false, damage: null, peak_packet_entities: 100 };
});

const rows = (page) => page.locator('#master-demo-table-body tr:not(.queue-match-header)');
const drawn = (page) => rows(page).locator('.queue-name-cell > span:first-child').allTextContents();

/** Clicks Review highlights; returns the demos of the review it sent, in order. */
async function review(page) {
  const sent = () => page.evaluate(() => window.__mockInvocations.filter((i) => i.cmd === 'start_highlight_review').map((i) => i.args.highlights));
  const before = (await sent()).length;
  const button = page.locator('#review-highlights-btn');
  await button.click();
  await expect.poll(async () => (await sent()).length).toBe(before + 1);
  await expect(button).toBeEnabled();
  return [...new Set((await sent())[before].map((h) => h.demo.split('/').pop()))];
}

test.beforeEach(async ({ page }) => {
  await bootWithDemos(page, ADDED.length, {}, queue());
  await page.evaluate(() => Object.assign(window.__mockInvokeHandlers, {
    files_exist: ({ paths }) => paths.map(() => true),
    check_running_game: () => ({ state: 'match', pid: 1 }),
    check_engine_processes: () => true,
    start_highlight_review: ({ highlights }) => ({ count: highlights.length, launched: false, pid: 1 }),
  }));
});

test('ticked demos play from the top row down, whatever order they were ticked in', async ({ page }) => {
  await page.selectOption('#master-sort-by-select', 'name');
  await expect.poll(() => drawn(page)).toEqual(['a.dem', 'b.dem', 'c.dem', 'd.dem']);
  for (const i of [3, 1, 0]) await rows(page).nth(i).locator('input[type="checkbox"]').click();
  expect(await review(page)).toEqual(['a.dem', 'b.dem', 'd.dem']);
});

test('with none ticked, the review follows the rows under Sort by and Group by', async ({ page }) => {
  await page.selectOption('#master-sort-by-select', 'name');
  expect(await review(page)).toEqual(['a.dem', 'b.dem', 'c.dem', 'd.dem']);
  await page.selectOption('#master-group-by-select', 'map');
  const grouped = await drawn(page);
  expect(grouped).not.toEqual(['a.dem', 'b.dem', 'c.dem', 'd.dem']);
  expect(await review(page)).toEqual(grouped);
});
