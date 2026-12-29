// Likely Keeps in the new look's review options (likely_keeps_panel.js): what it
// plays, its ticks, how often each kind was kept and the change it offers. Every
// highlight and mark here is made up.
import { test, expect } from './fixtures.js';
import { bootList } from './new-demos-list-data.js';
import { makeKinds, makeSavedMarks } from './likely-keeps-data.js';

const review = (page) => page.locator('#review-highlights-btn');
const covers = (page) => page.locator('#review-covers-select');
const boxes = (page) => page.getByRole('group', { name: 'What counts as a likely Keep' });
const box = (page, name) => boxes(page).getByRole('checkbox', { name, exact: true });
const kept = (page, id) => page.locator('.demos-likely-kind', { has: page.locator(`#likely-${id}-cb`) }).locator('.demos-likely-kept');
/** A mark of the open demo's highlight `n`: a press on the one it has clears it. */
const mark = (page, n, word) => page.locator('#detail-streaks-list .highlights-item').nth(n)
  .getByRole('group', { name: 'Review' }).getByRole('button', { name: word });
const foot = (page) => page.locator('.demos-likely-foot');

/** Boots with `demos` queued, the review library holding `saved`, and Likely Keeps picked. */
async function bootLikely(page, { demos = makeKinds(), saved = {}, change = true } = {}) {
  await bootList(page, { demos });
  await page.evaluate((library) => {
    window.__savedSettings = [];
    Object.assign(window.__mockInvokeHandlers, {
      review_library_all: () => library,
      save_settings: ({ settings }) => { window.__savedSettings.push(settings); },
      files_exist: ({ paths }) => paths.map(() => true),
      check_running_game: () => ({ state: 'match', pid: 1 }),
      check_engine_processes: () => true,
      start_highlight_review: ({ highlights }) => ({ count: highlights.length, launched: false, pid: 1 }),
    });
  }, saved);
  await page.getByRole('button', { name: 'Review options' }).click();
  await covers(page).selectOption({ label: 'Likely Keeps' });
  if (change) await page.getByRole('button', { name: 'Change what counts as a likely Keep' }).click();
}

/** Takes one of the three demos out of the queue. Its menu opens once the list is still: a scroll closes it.
 *  Studio asks first only when the demo `hasWork`. */
async function removeDemo(page, name, { hasWork }) {
  const more = page.locator('.demo-card', { hasText: name }).locator('.demo-card-menu');
  await more.scrollIntoViewIfNeeded();
  await page.evaluate(() => new Promise((resolve) => { requestAnimationFrame(() => requestAnimationFrame(resolve)); }));
  await more.click();
  await page.locator('.context-menu-item', { hasText: 'Remove from Queue' }).click();
  if (hasWork) await page.locator('#clear-all-confirm-btn').click();
  await expect(page.locator('#master-demo-table-body tr')).toHaveCount(2);
}

test('it plays the unmarked highlights of the ticked kinds, and leaves the others for Unmarked', async ({ page }) => {
  await bootLikely(page, { change: false });
  await expect(page.locator('.demos-likely-head')).toHaveText('3 or more kills, melee kill, noscopeChange');
  await expect(page.locator('.demos-review-plays')).toContainText('Review plays: Likely Keeps');
  await expect(review(page)).toHaveText('Review 3 highlights in the game');
  await review(page).click();
  await expect(page.locator('.toast').last()).toContainText('Reviewing 3 highlights in Day of Defeat.');
  await covers(page).selectOption('unmarked');
  await expect(review(page)).toHaveText('Review 7 highlights in the game');
  await expect(page.locator('.demos-likely')).toBeHidden();
});

test('the count and the saved settings follow each tick, the kills number and the weapon', async ({ page }) => {
  await bootLikely(page);
  const saved = () => page.evaluate(() => {
    const s = window.__savedSettings.at(-1);
    return [s.review_covers, s.review_likely_kinds, s.review_likely_min_kills, s.review_likely_weapon];
  });
  await box(page, 'Wallshot').check();
  await expect(review(page)).toHaveText('Review 4 highlights in the game');
  await box(page, 'Headshot').check();
  await expect(review(page)).toHaveText('Review 5 highlights in the game');
  await box(page, 'Melee kill').uncheck();
  await expect(review(page)).toHaveText('Review 4 highlights in the game');
  await boxes(page).getByLabel('Kills', { exact: true }).selectOption('2');
  await expect(review(page)).toHaveText('Review 5 highlights in the game');
  await expect(box(page, '2 or more kills')).toBeChecked();
  await boxes(page).getByLabel('Weapon', { exact: true }).selectOption('Garand');
  await box(page, 'Kill with Garand').check();
  await expect(review(page)).toHaveText('Review 6 highlights in the game');
  await expect.poll(saved).toEqual(['likely', ['kills', 'noscope', 'wallshot', 'headshot', 'weapon'], 2, 'Garand']);
  await page.getByRole('button', { name: 'Done', exact: true }).click();
  await expect(boxes(page)).toBeHidden();
  await expect(page.locator('.demos-likely-head')).toHaveText('2 or more kills, noscope, wallshot, headshot, kill with GarandChange');
});

test('a review with nothing to play says why', async ({ page }) => {
  await bootLikely(page);
  for (const name of ['3 or more kills', 'Melee kill', 'Noscope']) await box(page, name).uncheck();
  await expect(foot(page)).toHaveText('Tick at least one, or nothing plays.');
  await expect(review(page)).toHaveText('Review 0 highlights in the game');
  await review(page).click();
  await expect(page.locator('.toast').last()).toContainText('Likely Keeps has nothing ticked.');
  await box(page, 'Noscope').check();
  await page.locator('#demo-search-input').fill('plain');
  await expect(review(page)).toHaveText('Review 0 highlights in the game');
  await review(page).click();
  await expect(page.locator('.toast').last()).toContainText('No likely Keeps left. Pick Unmarked for the other 1 highlight.');
});

test('a new user sees the starting ticks and no percentages', async ({ page }) => {
  const demos = makeKinds();
  demos.forEach((d) => d.streaks.forEach((s) => { delete s.curation; }));
  await bootLikely(page, { demos });
  for (const name of ['3 or more kills', 'Melee kill', 'Noscope']) await expect(box(page, name)).toBeChecked();
  for (const name of ['Wallshot', 'Headshot', 'Kill with BAR']) await expect(box(page, name)).not.toBeChecked();
  await expect(page.locator('.demos-likely-kept')).toHaveText(['', '', '', '', '', '']);
  await expect(foot(page)).toHaveText('Percentages show once 10 of a kind are marked.');
});

test('marks from other projects show how often each kind was kept, and offer one tick', async ({ page }) => {
  await bootLikely(page, { saved: makeSavedMarks() });
  await expect(kept(page, 'kills')).toHaveText('39% kept');
  await expect(box(page, '3 or more kills')).toHaveAccessibleDescription('39% kept');
  await expect(kept(page, 'melee')).toHaveText('60% kept');
  await expect(kept(page, 'noscope')).toHaveText('1 of 3 so far');
  await expect(kept(page, 'wallshot')).toHaveText('45% kept');
  await expect(kept(page, 'wallshot')).toHaveAttribute('title', /^You marked 20 of these and kept 9\./);
  await expect(foot(page).getByRole('status')).toHaveText('You keep 45% of wallshots that no other tick plays.');
  // Nothing changes until it is pressed.
  await expect(box(page, 'Wallshot')).not.toBeChecked();
  await expect(review(page)).toHaveText('Review 3 highlights in the game');
  await foot(page).getByRole('button', { name: 'Tick Wallshot' }).click();
  await expect(box(page, 'Wallshot')).toBeChecked();
  await expect(review(page)).toHaveText('Review 4 highlights in the game');
  await expect(foot(page)).toHaveText('These ticks fit your marks.');
  await expect(page.getByRole('button', { name: 'Done', exact: true })).toBeFocused();
});

test('a double click takes one offer, not the one that comes after it', async ({ page }) => {
  await bootLikely(page, { saved: makeSavedMarks({ headshotsKept: 30 }) });
  await foot(page).getByRole('button', { name: 'Tick Wallshot' }).dblclick();
  await expect(box(page, 'Wallshot')).toBeChecked();
  await expect(box(page, 'Headshot')).not.toBeChecked();
  await expect(foot(page).getByRole('button')).toHaveText('Tick Headshot');
});

test('the other projects\' marks are read again each time the boxes come into view', async ({ page }) => {
  await bootLikely(page);
  await expect(kept(page, 'wallshot')).toHaveText('');
  const save = (library) => page.evaluate((now) => { window.__mockInvokeHandlers.review_library_all = () => now; }, library);
  await save(makeSavedMarks());
  const options = page.getByRole('button', { name: 'Review options' });
  await options.click();
  await expect(boxes(page)).toBeHidden();
  await options.click();
  await expect(kept(page, 'wallshot')).toHaveText('45% kept');
  await save({});
  await covers(page).selectOption('unmarked');
  await covers(page).selectOption('likely');
  await expect(kept(page, 'wallshot')).toHaveText('');
});

test('a cleared mark stops counting at once, and a mark that leaves with its demo goes on counting', async ({ page }) => {
  const demos = makeKinds();
  const skipped = demos[0].streaks[3];
  const library = { saved: { name: 'saved.dem', highlights: { 1: skipped } } };
  await bootLikely(page, { demos, saved: library });
  await expect(kept(page, 'kills')).toHaveText('0 of 1 so far');
  await mark(page, 3, 'Skip').click();
  await expect(kept(page, 'kills')).toHaveText('');
  await mark(page, 0, 'Keep').click();
  await expect(kept(page, 'kills')).toHaveText('1 of 1 so far');
  // Taken out of the queue, as with another project: the library has the new mark by then.
  await page.evaluate((keep) => {
    window.__mockInvokeHandlers.review_library_all = () => ({ saved: { name: 'saved.dem', highlights: { 1: keep } } });
  }, { ...demos[0].streaks[0], curation: 'Keep' });
  await removeDemo(page, 'monday_scrim', { hasWork: true });
  await expect(kept(page, 'kills')).toHaveText('1 of 1 so far');
});

test('a mark cleared before its demo leaves stays out, and answering reads the library no more', async ({ page }) => {
  const demos = makeKinds();
  const saved = { saved: { name: 'saved.dem', highlights: { 1: demos[0].streaks[3], 2: { ...demos[0].streaks[0], curation: 'Skip' } } } };
  await bootLikely(page, { demos, saved, change: false });
  await page.evaluate((library) => {
    window.__libraryReads = 0;
    window.__mockInvokeHandlers.review_library_all = () => { window.__libraryReads += 1; return library; };
  }, saved);
  await page.getByRole('button', { name: 'Change what counts as a likely Keep' }).click();
  // The first is marked only in another project, the last here too.
  await expect(kept(page, 'kills')).toHaveText('0 of 2 so far');
  await mark(page, 0, 'Keep').click();
  await expect(kept(page, 'kills')).toHaveText('1 of 2 so far');
  await mark(page, 0, 'Keep').click();
  await mark(page, 3, 'Skip').click();
  await expect(kept(page, 'kills')).toHaveText('');
  expect(await page.evaluate(() => window.__libraryReads)).toBe(1);
  await page.evaluate(() => { window.__mockInvokeHandlers.review_library_all = () => ({}); });
  await removeDemo(page, 'monday_scrim', { hasWork: false });
  await expect(kept(page, 'kills')).toHaveText('');
});

test('a library that can\'t be read leaves the ticks working', async ({ page }) => {
  await bootLikely(page, { change: false });
  await page.evaluate(() => { window.__mockInvokeHandlers.review_library_all = () => Promise.reject(new Error('damaged')); });
  await page.getByRole('button', { name: 'Change what counts as a likely Keep' }).click();
  await expect(page.locator('.toast').last()).toContainText('damaged');
  await box(page, 'Wallshot').check();
  await expect(review(page)).toHaveText('Review 4 highlights in the game');
});

test('today\'s look doesn\'t offer it, and a review there still plays it when it was left on', async ({ page }) => {
  await bootLikely(page);
  const flip = () => page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(covers(page)).toHaveAttribute('title', /Likely Keeps plays the unmarked ones/);
  await flip();
  await expect(covers(page)).toHaveAttribute('title', /^Which highlights the review plays(?!.*Likely Keeps)/);
  await expect(page.locator('.demos-likely')).toHaveCount(0);
  await expect(covers(page)).toHaveValue('likely');
  await expect(covers(page).locator('option[value="likely"]')).toHaveJSProperty('hidden', true);
  await review(page).click();
  await expect(page.locator('.toast').last()).toContainText('Reviewing 3 highlights in Day of Defeat.');
  await flip();
  await expect(covers(page).locator('option[value="likely"]')).toHaveJSProperty('hidden', false);
});

for (const width of [1440, 800]) {
  test(`the boxes fit, and work by key, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await bootLikely(page, { saved: makeSavedMarks() });
    await expect(foot(page).getByRole('button')).toBeVisible();
    const cut = await page.locator('.demos-likely, .demos-likely *').evaluateAll((nodes) => nodes
      .filter((n) => n.clientWidth && n.scrollWidth > n.clientWidth && n.tagName !== 'SELECT').map((n) => n.outerHTML.slice(0, 80)));
    expect(cut).toEqual([]);
    await box(page, 'Noscope').focus();
    await page.keyboard.press('Space');
    await expect(box(page, 'Noscope')).not.toBeChecked();
    await expect(box(page, 'Noscope')).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(boxes(page)).toBeHidden();
    await expect(page.getByRole('button', { name: 'Review options' })).toBeFocused();
  });
}
