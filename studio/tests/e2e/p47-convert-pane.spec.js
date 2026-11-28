// p47_convert_pane.js — the Damaged Demos tab's Old Protocol-47 Demos (#1553):
// the tab's Find lists them, Convert Checked converts the ticked ones in
// place after a confirm, and Undo puts one or the last batch back.
import { test, expect } from './fixtures.js';

const OLD = 'C:\\demos\\merderet_round1.dem';
const TWINNED = 'C:\\demos\\harrington.dem';
const ELSEWHERE = 'C:\\demos\\sub\\anzio.dem';
const listing = {
  old: [
    { path: TWINNED, size_bytes: 20587396, twin: { path: 'C:\\demos\\harrington_p48.dem', beside: true }, unrelated_p48: null },
    { path: OLD, size_bytes: 20203834, twin: null, unrelated_p48: null },
    { path: ELSEWHERE, size_bytes: 9000000, twin: { path: 'E:\\backup\\anzio.dem', beside: false }, unrelated_p48: null },
  ],
  converted: [],
};

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/p47-convert-pane.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate((listing) => {
    window.__listing = listing;
    window.__mockInvokeHandlers.find_protocol47_demos_cmd = () => window.__listing;
  }, listing);
});

async function find(page) {
  await page.click('#repair-find-btn');
  await expect(page.locator('#p47-status')).toHaveText('3 protocol-47 demos.');
}

test('Find lists each demo with what is known about a converted copy, and ticks the ones to convert here', async ({ page }) => {
  await find(page);
  const rows = page.locator('#p47-body tr');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toContainText('Yes, as harrington_p48.dem');
  await expect(rows.nth(2)).toContainText('Already converted: E:\\backup\\anzio.dem');
  await expect(rows.nth(0).locator('input')).toBeChecked();
  await expect(rows.nth(1).locator('input')).toBeChecked();
  await expect(rows.nth(2).locator('input')).not.toBeChecked();
  await expect(page.locator('#p47-convert-btn')).toBeEnabled();
  await expect(page.locator('#p47-undo-last-btn')).toBeDisabled();
});

test('Convert Checked asks first, shows its bar while it runs, sends the ticked demos and their twins, then relists', async ({ page }) => {
  await find(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.convert_protocol47_demos_cmd = ({ picks }) => new Promise((resolve) => {
      window.__picks = picks;
      window.__finishConvert = () => {
        window.__undoable = { record: 'r.json', count: 1, created_unix_secs: 1795878574 };
        window.__listing = {
          old: window.__listing.old.filter((d) => !d.path.endsWith('merderet_round1.dem') && !d.path.endsWith('harrington.dem')),
          converted: [{ path: 'C:\\demos\\merderet_round1.dem', kept: 'C:\\demos\\merderet_round1_p47.dem', twin: null, record: 'r.json' }],
        };
        resolve({
          done: [{ path: 'C:\\demos\\merderet_round1.dem', kept: 'C:\\demos\\merderet_round1_p47.dem', twin: null }],
          skipped: [{ path: 'C:\\demos\\harrington.dem', reason: 'another program has it open' }],
          record: 'r.json',
          leftovers: [],
        });
      };
    });
  });
  await page.click('#p47-convert-btn');
  await expect(page.locator('#themed-confirm-title')).toHaveText('Convert 2 demos?');
  await page.click('#themed-confirm-ok-btn');
  await expect(page.locator('#p47-convert-btn')).toBeDisabled();
  await expect(page.locator('#repair-find-btn')).toBeDisabled();
  await expect(page.locator('#p47-progress .split-progress-text')).toHaveText('Starting…');
  await page.evaluate(() => window.__mockEmit('p47_convert_progress', { done: 1, total: 2, demo: 'harrington.dem' }));
  await expect(page.locator('#p47-progress .split-progress-text')).toHaveText('Converting 1 of 2 (harrington.dem)');
  await expect(page.locator('#p47-progress .progress-bar-fill')).toHaveAttribute('style', /width: 50%/);
  expect(await page.evaluate(() => window.__picks)).toEqual([
    { path: TWINNED, twin: 'C:\\demos\\harrington_p48.dem' },
    { path: OLD, twin: null },
  ]);
  await page.evaluate(() => window.__finishConvert());
  await expect(page.locator('#p47-status')).toHaveText(/^Converted 1 demo in .*; 1 skipped \(see their rows\)\.$/);
  await expect(page.locator('#p47-progress')).toBeHidden();
  await expect(page.locator('#p47-body tr')).toHaveCount(1);
  await expect(page.locator('#p47-converted-body tr')).toHaveCount(1);
  await expect(page.locator('#p47-converted-body tr')).toContainText('merderet_round1_p47.dem');
  await expect(page.locator('#p47-undo-last-btn')).toBeEnabled();
});

test('Cancel in the confirm converts nothing', async ({ page }) => {
  await find(page);
  await page.evaluate(() => {
    window.__converted = 0;
    window.__mockInvokeHandlers.convert_protocol47_demos_cmd = () => { window.__converted += 1; return { done: [], skipped: [], record: null, leftovers: [] }; };
  });
  await page.click('#p47-convert-btn');
  await page.click('#themed-confirm-cancel-btn');
  await expect(page.locator('#p47-convert-btn')).toBeEnabled();
  expect(await page.evaluate(() => window.__converted)).toBe(0);
});

test('Undo on a converted demo puts that one back', async ({ page }) => {
  await page.evaluate(() => {
    window.__listing = {
      old: [],
      converted: [{ path: 'C:\\demos\\a.dem', kept: 'C:\\demos\\a_p47.dem', twin: null, record: 'r.json' }],
    };
    window.__mockInvokeHandlers.undo_protocol47_convert_cmd = ({ request }) => {
      window.__request = request;
      window.__listing = { old: [{ path: 'C:\\demos\\a.dem', size_bytes: 1, twin: null, unrelated_p48: null }], converted: [] };
      return { done: [{ path: 'C:\\demos\\a.dem', kept: 'C:\\demos\\a_p47.dem', twin: null }], skipped: [], record: null, leftovers: [] };
    };
  });
  await page.click('#repair-find-btn');
  await expect(page.locator('#p47-converted-body tr')).toHaveCount(1);
  await page.click('#p47-converted-body .p47-undo-btn');
  await expect(page.locator('#p47-status')).toHaveText(/^Put back 1 demo in /);
  expect(await page.evaluate(() => window.__request)).toEqual({ kind: 'demos', paths: ['C:\\demos\\a.dem'] });
  await expect(page.locator('#p47-body tr')).toHaveCount(1);
  await expect(page.locator('#p47-converted-wrap')).toBeHidden();
});
