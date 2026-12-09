// Missing demos in the queue (#1964): the line with Look again, a row's own,
// and Locate… offering the others it finds near the picked file. Driven
// against tests/e2e/missing-demos.html. See tests/e2e/README.md.
import { test, expect } from '@playwright/test';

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
