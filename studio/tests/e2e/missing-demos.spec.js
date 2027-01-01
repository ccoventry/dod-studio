// Missing demos in the queue (#1964): the line with Look again, a row's own,
// and Locate… offering the others it finds near the picked file. Driven
// against tests/e2e/missing-demos.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

const line = (page) => page.locator('#missing-demos-line');
const lookAll = (page) => page.locator('#look-again-btn');
const row = (page, name) => page.locator('#master-demo-table-body tr', { hasText: name });
const list = (page) => page.locator('#moved-demos-modal');
const ticks = (page) => list(page).locator('.moved-demos-list input');
const toast = (page, text) => page.locator('.toast', { hasText: text });
const paths = (page) => page.evaluate(() => window.__demos.map((d) => d.path));
const OLD = ['alpha', 'bravo', 'charlie', 'delta'].map((n) => `G:/cloud/${n}.dem`);

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/missing-demos.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await expect(line(page)).toBeHidden();
  await page.evaluate(() => window.__markAllMissing());
  await expect(line(page)).toContainText('4 demos are missing');
});

const locate = async (page, name, to) => {
  await page.evaluate((p) => { window.__picked = p; }, to);
  await row(page, name).locator('.locate-demo-btn').click();
};
const movedTo = (page, folder, names) => page.evaluate(([f, ns]) => {
  ns.forEach((n) => { window.__moved[`G:/cloud/${n}.dem`] = `${f}/${n}.dem`; });
}, [folder, names]);

test('Look again shows it is working, then says what came back', async ({ page }) => {
  await page.evaluate((back) => {
    back.forEach((p) => window.__disk.add(p));
    window.__hold = new Promise((resolve) => { window.__release = resolve; });
  }, OLD.slice(0, 3));
  await lookAll(page).click();
  await expect(lookAll(page)).toBeDisabled();
  await expect(line(page)).toContainText('Checking where the 4 missing demos were');
  await expect(page.locator('#scan-status')).toContainText('Checking where the 4 missing demos were');
  await expect(row(page, 'alpha.dem').locator('.look-again-row-btn')).toBeDisabled();
  await page.evaluate(() => window.__release());
  await expect(toast(page, '3 demos are back, 1 still missing.')).toBeVisible();
  await expect(line(page)).toContainText('1 demo is missing');
  await expect(lookAll(page)).toBeEnabled();
  await expect(page.locator('#scan-status')).toHaveText('Ready');
});

test("a row's own Look again, from its button and its menu, looks for that demo only", async ({ page }) => {
  await page.evaluate((all) => all.forEach((p) => window.__disk.add(p)), OLD);
  await row(page, 'bravo.dem').locator('.look-again-row-btn').click();
  await expect(toast(page, 'bravo.dem is back.')).toBeVisible();
  await expect(line(page)).toContainText('3 demos are missing');
  await row(page, 'alpha.dem').click({ button: 'right' });
  await page.locator('.context-menu-item', { hasText: 'Look again' }).click();
  await expect(toast(page, 'alpha.dem is back.')).toBeVisible();
  await expect(line(page)).toContainText('2 demos are missing');
});

test("a row's own Look again answers in the new look's words too", async ({ page }) => {
  await page.evaluate(async () => {
    const [{ sayInstead }, { STRINGS }] = await Promise.all([import('/src/instead_words.js'), import('/src/strings.js')]);
    sayInstead(STRINGS.DEMOS_PAGE.INSTEAD);
  });
  await row(page, 'alpha.dem').locator('.look-again-row-btn').click();
  await expect(toast(page, 'alpha.dem is still missing.')).toBeVisible();
  await page.evaluate((all) => all.forEach((p) => window.__disk.add(p)), OLD);
  await row(page, 'bravo.dem').locator('.look-again-row-btn').click();
  await expect(toast(page, 'bravo.dem is back.')).toBeVisible();
  await expect(row(page, 'alpha.dem').locator('.look-again-row-btn')).toBeEnabled();
});

test('Locate on one offers the others: Use all moves them, and a ticked row stays ticked', async ({ page }) => {
  await movedTo(page, 'E:/new', ['bravo', 'charlie', 'delta']);
  await row(page, 'bravo.dem').locator('input[type=checkbox]').first().check();
  await locate(page, 'alpha.dem', 'E:/new/alpha.dem');
  await expect(list(page)).toContainText('Found the others too');
  await expect(list(page).locator('#moved-demos-use-btn')).toHaveText('Use all 3');
  await list(page).locator('#moved-demos-use-btn').click();
  await expect(list(page)).toHaveCount(0);
  await expect.poll(() => paths(page)).toEqual(OLD.map((p) => p.replace('G:/cloud', 'E:/new')));
  await expect(line(page)).toBeHidden();
  expect(await page.evaluate(() => window.__checked())).toEqual(['E:/new/bravo.dem']);
});

test('only the ticked ones move', async ({ page }) => {
  await movedTo(page, 'E:/new', ['bravo', 'charlie', 'delta']);
  await locate(page, 'alpha.dem', 'E:/new/alpha.dem');
  await ticks(page).nth(1).uncheck();
  await expect(list(page).locator('#moved-demos-use-btn')).toHaveText('Use 2 of 3');
  await list(page).locator('#moved-demos-use-btn').click();
  await expect.poll(() => paths(page)).toEqual(['E:/new/alpha.dem', 'E:/new/bravo.dem', OLD[2], 'E:/new/delta.dem']);
  await expect(line(page)).toContainText('1 demo is missing');
});

test('Only this one, and Esc, leave the others missing with their found copies', async ({ page }) => {
  await movedTo(page, 'E:/new', ['bravo', 'charlie']);
  await locate(page, 'alpha.dem', 'E:/new/alpha.dem');
  await list(page).getByRole('button', { name: 'Only this one' }).click();
  await expect(list(page)).toHaveCount(0);
  expect(await paths(page)).toEqual(['E:/new/alpha.dem', ...OLD.slice(1)]);
  await expect(row(page, 'bravo.dem').locator('.use-found-copy-btn')).toBeVisible();
  await locate(page, 'delta.dem', 'E:/new/delta.dem');
  await expect(list(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(list(page)).toHaveCount(0);
  await expect(line(page)).toContainText('2 demos are missing');
});

const hold = (page) => page.evaluate(() => {
  window.__hold = new Promise((resolve) => { window.__release = resolve; });
});
const release = (page) => page.evaluate(() => window.__release());

// The click that brings the window to the front also starts the focus look,
// which redraws the rows when another demo is back.
for (const [button, happened] of [
  ['.look-again-row-btn', 'alpha.dem is still missing.'],
  ['.locate-demo-btn', 'Updated the location of 1 moved demo.'],
]) {
  test(`a press on a row's ${button} is not lost when the focus look redraws the queue`, async ({ page }) => {
    await page.evaluate((p) => { window.__disk.add(p); window.__picked = 'E:/new/alpha.dem'; }, OLD[1]);
    await row(page, 'alpha.dem').locator(button).hover();
    await page.mouse.down();
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await page.waitForFunction(() => window.__demos[1].missing === false);
    await page.waitForTimeout(100);
    await page.mouse.up();
    await expect(toast(page, happened)).toBeVisible();
    await expect(toast(page, '1 demo is back')).toBeVisible();
  });
}

test("a row's menu dims Look again while a look runs, with the reason", async ({ page }) => {
  await hold(page);
  await lookAll(page).click();
  await row(page, 'alpha.dem').click({ button: 'right' });
  const item = page.locator('.context-menu-item', { hasText: 'Look again' });
  await expect(item).toHaveAttribute('aria-disabled', 'true');
  await expect(item).toHaveAttribute('title', /already looking for missing demos/);
  await release(page);
});

test('counts the places it looks at beside the located demo', async ({ page }) => {
  await hold(page);
  await locate(page, 'alpha.dem', 'E:/new/alpha.dem');
  await expect(line(page)).toContainText('Looking for 3 other missing demos near the one you located');
  await page.evaluate(() => {
    const id = window.__mockInvocations.filter((c) => c.cmd === 'locate_missing_demos').at(-1).args.searchId;
    window.__mockEmit('missing_demos_same_place', { id, done: 2, total: 3 });
  });
  await expect(line(page)).toContainText('Looking beside the demo you located… 2 of 3');
  await expect(page.locator('#scan-status')).toContainText('Looking beside the demo you located… 2 of 3');
  await release(page);
  await expect(line(page)).toContainText('3 demos are missing');
});

test('Esc pressed for a dialog above the list leaves the list open', async ({ page }) => {
  await movedTo(page, 'E:/new', ['bravo']);
  await locate(page, 'alpha.dem', 'E:/new/alpha.dem');
  await expect(list(page)).toBeVisible();
  await page.evaluate(() => {
    const above = document.createElement('div');
    above.className = 'modal';
    above.id = 'above';
    document.body.append(above);
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape') above.remove(); }, { once: true });
  });
  await page.keyboard.press('Escape');
  await expect(page.locator('#above')).toHaveCount(0);
  await expect(list(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(list(page)).toHaveCount(0);
});

test('a relocated demo keeps who recorded it, and its row under Tracked only', async ({ page }) => {
  await page.evaluate(() => {
    window.__addTracked();
    window.__mockEmit('demo_players', { lane: 'queue', path: 'G:/cloud/alpha.dem', players: [{ id: 'STEAM_0:1:1', name: 'm00cat', recorder: true }] });
  });
  await row(page, 'alpha.dem').click();
  await page.locator('#master-tracked-only-cb').check();
  await expect(page.locator('#master-demo-table-body tr')).toHaveCount(2);
  await locate(page, 'alpha.dem', 'E:/new/alpha.dem');
  await expect.poll(async () => (await paths(page))[0]).toBe('E:/new/alpha.dem');
  await expect(row(page, 'alpha.dem')).toBeVisible();
  expect(await page.evaluate(() => window.__recorder(0))).toEqual({ id: 'STEAM_0:1:1', name: 'm00cat' });
});

// A scan and a split change the queue while a look waits for the disk.
test('a file a scan gave to a row of its own during the look is not used for a second row', async ({ page }) => {
  await movedTo(page, 'E:/new', ['alpha', 'bravo']);
  await hold(page);
  await lookAll(page).click();
  await page.evaluate(() => {
    const added = (name, path) => ({ name, path, file_key: `k-${name}`, is_pov: true, recorder_id: null, streaks: [] });
    window.__demos.push(added('bravo.dem', 'E:\\new\\bravo.dem'), added('x_split1_anzio.dem', 'G:/cloud/x_split1_anzio.dem'));
    window.__draw();
  });
  await release(page);
  await expect(list(page)).toBeVisible();
  await list(page).locator('#moved-demos-use-btn').click();
  await expect(toast(page, '1 demo found in a new place, 3 still missing.')).toBeVisible();
  expect(await paths(page)).toEqual(['E:/new/alpha.dem', ...OLD.slice(1), 'E:\\new\\bravo.dem', 'G:/cloud/x_split1_anzio.dem']);
  await expect(page.locator('.use-found-copy-btn')).toHaveCount(0);
  await expect(toast(page, 'Not used: bravo.dem.')).toBeVisible();
  await expect(page.locator('#scan-status')).toHaveText('Ready');
});

test('Locate… opens one file picker, however often and on whichever row it is pressed', async ({ page }) => {
  await page.evaluate(() => {
    window.__pickers = 0;
    const open = new Promise((resolve) => { window.__pick = resolve; });
    window.__mockInvokeHandlers['plugin:dialog|open'] = () => { window.__pickers += 1; return open; };
    // Pressed by script: a real picker disables the window under it, but not before it is up.
    document.querySelectorAll('.locate-demo-btn').forEach((b) => { b.click(); b.click(); });
  });
  await expect.poll(() => page.evaluate(() => window.__pickers)).toBe(1);
  await page.evaluate(() => document.querySelectorAll('.locate-demo-btn').forEach((b) => b.click()));
  await page.evaluate(() => window.__pick('E:/new/alpha.dem'));
  await expect(toast(page, 'Updated the location of 1 moved demo.')).toBeVisible();
  expect(await paths(page)).toEqual(['E:/new/alpha.dem', ...OLD.slice(1)]);
  expect(await page.evaluate(() => window.__pickers)).toBe(1);
});
