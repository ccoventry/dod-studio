// The Master Demo Queue's needs-attention bar and Review & fix window
// (#2065), driven against tests/e2e/queue-attention.html: the bar counts
// what is left, the window lists every demo as a row grouped by issue with
// its action and a ×, and the queue rows keep their own buttons. The group
// question itself is in demo-groups.spec.js.
import { test, expect } from './fixtures.js';

const bar = (page) => page.locator('#queue-attention-bar');
const modal = (page) => page.locator('#queue-attention-modal');
const rows = (page) => page.locator('#queue-attention-rows .queue-attention-row');
const rowFor = (page, name) => rows(page).filter({ hasText: name });
const queueRow = (page, name) => page.locator('#master-demo-table-body tr', { hasText: name });
// The window covers the queue, so a click on a queue row's button goes by event.
const clickQueueButton = (page, name, selector) => queueRow(page, name).locator(selector).dispatchEvent('click');
const calls = (page) => page.evaluate(() => window.__calls);
const endLog = (page) => page.evaluate(() => window.__mockInvocations
  .map((c) => c.args?.message).find((m) => m?.includes('Split all done')));
const settle = (page) => page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 150)));

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/queue-attention.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

async function openWindow(page) {
  await page.locator('#queue-attention-review-btn').click();
  await expect(modal(page)).toBeVisible();
}

test('the bar counts the demos and what each needs, and has no dismiss', async ({ page }) => {
  await expect(bar(page)).toBeVisible();
  await expect(page.locator('#queue-attention-text')).toHaveText('⚠ 4 demos need attention: 2 to split · 1 damaged · 1 with no camera');
  await expect(bar(page).locator('button')).toHaveText(['Review & fix']);
});

test('Review & fix lists each demo that needs something under its issue, naming its file', async ({ page }) => {
  await openWindow(page);
  await expect(page.locator('.queue-attention-heading h3')).toHaveText([
    'Two maps in one demo (2)', 'Damaged demos (1)', 'No camera data (1)',
  ]);
  await expect(rowFor(page, 'two_maps.dem')).toContainText('2 maps in one file');
  await expect(rowFor(page, 'broken.dem')).toContainText('damaged partway');
  await expect(rowFor(page, 'frozen.dem')).toContainText('no camera data');
  await expect(rowFor(page, 'fine.dem')).toHaveCount(0);
  await expect(rowFor(page, 'done.dem')).toHaveCount(0);
});

test('the no-camera row says why it has no button', async ({ page }) => {
  await openWindow(page);
  await expect(rowFor(page, 'frozen.dem')).toHaveAttribute('title', /Nothing can fix this/);
});

test('the window closes with Close and with Escape', async ({ page }) => {
  await openWindow(page);
  await page.locator('#queue-attention-close-btn').click();
  await expect(modal(page)).toBeHidden();
  await openWindow(page);
  await page.keyboard.press('Escape');
  await expect(modal(page)).toBeHidden();
});

test('the queue rows keep their own buttons', async ({ page }) => {
  await expect(queueRow(page, 'two_maps.dem').locator('.multimap-split-btn')).toBeVisible();
  await expect(queueRow(page, 'broken.dem').locator('.damaged-repair-btn')).toBeVisible();
});

test('Split in the window runs the split once, and the queue row is held with it, redraws included', async ({ page }) => {
  await openWindow(page);
  await rowFor(page, 'two_maps.dem').locator('.multimap-split-btn').click();
  await expect(queueRow(page, 'two_maps.dem').locator('.multimap-split-btn')).toBeDisabled();
  await page.evaluate(() => window.__redraw());
  await expect(queueRow(page, 'two_maps.dem').locator('.multimap-split-btn')).toBeDisabled();
  await expect(rowFor(page, 'two_maps.dem').locator('.multimap-split-btn')).toBeDisabled();
  await clickQueueButton(page, 'two_maps.dem', '.multimap-split-btn');
  expect(await calls(page)).toEqual(['split two_maps.dem']);
});

test('Split on the queue row holds the window row too', async ({ page }) => {
  await openWindow(page);
  await clickQueueButton(page, 'two_maps.dem', '.multimap-split-btn');
  await expect(rowFor(page, 'two_maps.dem').locator('.multimap-split-btn')).toBeDisabled();
});

test('a split that ends takes its row off the list and the bar', async ({ page }) => {
  await openWindow(page);
  await rowFor(page, 'two_maps.dem').locator('.multimap-split-btn').click();
  await page.evaluate(() => {
    window.__splitAnswers['C:\\demos\\two_maps.dem'] = { split: true, files: [] };
    window.__finishRow();
    window.__redraw(); // the queue redraws as the split's pieces arrive
  });
  await expect(rowFor(page, 'two_maps.dem')).toHaveCount(0);
  await expect(page.locator('#queue-attention-text')).toContainText('1 to split');
});

test('Split all splits every demo of the section, one after the other', async ({ page }) => {
  await openWindow(page);
  await page.getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem']);
  await page.evaluate(() => window.__finishRow());
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem', 'split twin.dem']);
  await page.evaluate(() => window.__finishRow());
  await expect(page.getByRole('button', { name: 'Split all' })).toBeEnabled();
});

test('Repair in the window runs the same repair', async ({ page }) => {
  await openWindow(page);
  await rowFor(page, 'broken.dem').locator('.damaged-repair-btn').click();
  expect(await calls(page)).toEqual(['repair broken.dem']);
});

test('a × hides the row and lowers the bar, and the row comes back when the project is opened again', async ({ page }) => {
  await openWindow(page);
  await rowFor(page, 'frozen.dem').locator('.queue-attention-dismiss').click();
  await expect(rowFor(page, 'frozen.dem')).toHaveCount(0);
  await expect(page.locator('#queue-attention-text')).not.toContainText('no camera');
  await page.evaluate(() => { window.__redraw(); });
  await expect(rowFor(page, 'frozen.dem')).toHaveCount(0);
  await page.evaluate(() => window.__reset());
  await expect(rowFor(page, 'frozen.dem')).toHaveCount(1);
});

test('a hidden row comes back when its demo leaves the queue and is added again', async ({ page }) => {
  await openWindow(page);
  await rowFor(page, 'frozen.dem').locator('.queue-attention-dismiss').click();
  const frozen = await page.evaluate(() => {
    const [gone] = window.__demos.splice(window.__demos.findIndex((d) => d.name === 'frozen.dem'), 1);
    window.__redraw();
    window.__demos.push(gone);
    window.__redraw();
    return gone.name;
  });
  await expect(rowFor(page, frozen)).toHaveCount(1);
});

test('the bar goes when the last row is hidden', async ({ page }) => {
  await openWindow(page);
  for (const name of ['two_maps.dem', 'twin.dem', 'broken.dem', 'frozen.dem']) await rowFor(page, name).locator('.queue-attention-dismiss').click();
  await expect(bar(page)).toBeHidden();
  await expect(page.locator('#queue-attention-clear')).toBeVisible();
});

test('a draw whose status checks arrive after a newer draw does not redraw the list', async ({ page }) => {
  await openWindow(page);
  await page.evaluate(() => { window.__holdChecks = true; window.__redraw(); });
  await expect.poll(() => page.evaluate(() => window.__held.length)).toBeGreaterThanOrEqual(2);
  const first = await page.evaluate(() => window.__held.length);
  await page.evaluate(() => window.__redraw());
  await expect.poll(() => page.evaluate(() => window.__held.length)).toBe(first * 2);
  await page.evaluate(() => {
    window.__splitAnswers['C:\\demos\\two_maps.dem'] = { split: true, files: [] };
  });
  // The older draw's checks answer last-but-one: no redraw from them.
  await page.evaluate((n) => window.__release(0, n), first);
  await settle(page);
  await expect(rowFor(page, 'two_maps.dem')).toHaveCount(1);
  await page.evaluate((n) => window.__release(n, 2 * n), first);
  await expect(rowFor(page, 'two_maps.dem')).toHaveCount(0);
});

test('a map problem shows in the bar and in the window, with its download and Cancel inside the window', async ({ page }) => {
  await page.evaluate(() => { window.__mapsMissing = true; return window.__checkMaps(); });
  await expect(page.locator('#queue-attention-text')).toContainText('1 map needed');
  await openWindow(page);
  await expect(modal(page).locator('#map-warning-banner')).toContainText('dod_x');
  await expect(modal(page).locator('#map-warning-banner')).toContainText('a.dem');
  await modal(page).locator('.map-download-btn').first().click();
  await expect(modal(page).locator('#map-download-cancel-btn')).toBeVisible();
  // A redraw of the queue while it runs keeps the step line and Cancel (#1639).
  await page.evaluate(() => window.__redraw());
  await expect(modal(page).locator('#map-download-cancel-btn')).toBeVisible();
  await modal(page).locator('#map-download-cancel-btn').click();
  await expect(modal(page).locator('#map-download-cancel-btn')).toHaveCount(0);
  await expect(modal(page).locator('.map-download-btn').first()).toBeEnabled();
});

test('a map row has a ×, which lowers the bar', async ({ page }) => {
  await page.evaluate(() => { window.__mapsMissing = true; return window.__checkMaps(); });
  await openWindow(page);
  await modal(page).locator('.map-row-dismiss').click();
  await expect(modal(page).locator('#map-warning-banner')).toBeHidden();
  await expect(page.locator('#queue-attention-text')).not.toContainText('map needed');
});

test('a group offer is a row naming its demos, answered through demo_groups', async ({ page }) => {
  await page.evaluate(() => {
    const [a, b] = window.__demos.slice(3, 5);
    window.__offers = [{ keys: ['k1', 'k2'], demos: [a, b], half: { recorder_name: 'm00cat', map: 'dod_anzio', server: 'srv', confidence: 'Strong' } }];
    window.__redraw();
  });
  await openWindow(page);
  const group = page.locator('.queue-attention-section[data-kind="group"] .queue-attention-row');
  await expect(group).toContainText('frozen.dem, fine.dem: look like one half of a match (m00cat, dod_anzio, srv)');
  await group.getByRole('button', { name: 'Never for these' }).click();
  expect(await page.evaluate(() => window.__answered)).toEqual([['k1', 'k2'], 'never']);
});

test('Split all skips a demo that was split since the list was made', async ({ page }) => {
  await openWindow(page);
  await page.getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem']);
  await page.evaluate(() => {
    window.__splitAnswers['C:\\demos\\twin.dem'] = { split: true, files: [] };
    window.__finishRow();
  });
  await expect(page.getByRole('button', { name: 'Split all' })).toBeEnabled();
  expect(await calls(page)).toEqual(['split two_maps.dem']);
  expect(await endLog(page)).toContain('1 of 2 split, 0 failed, 1 skipped');
});

test('Split all skips a demo that left the queue', async ({ page }) => {
  await openWindow(page);
  await page.getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem']);
  await page.evaluate(() => {
    window.__demos.splice(window.__demos.findIndex((d) => d.name === 'twin.dem'), 1);
    window.__finishRow();
  });
  await expect(page.getByRole('button', { name: 'Split all' })).toBeEnabled();
  expect(await calls(page)).toEqual(['split two_maps.dem']);
});

test('Split all skips a demo whose split is already running from its row', async ({ page }) => {
  await openWindow(page);
  await clickQueueButton(page, 'twin.dem', '.multimap-split-btn');
  await page.getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split twin.dem', 'split two_maps.dem']);
  await page.evaluate(() => window.__finishRow());
  await page.evaluate(() => window.__finishRow());
  await expect(page.getByRole('button', { name: 'Split all' })).toBeEnabled();
  expect(await calls(page)).toEqual(['split twin.dem', 'split two_maps.dem']);
});

test('Split all counts a split that fails as failed, not done', async ({ page }) => {
  await page.evaluate(() => { window.__splitFails = ['two_maps.dem']; });
  await openWindow(page);
  await page.getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem']);
  await page.evaluate(() => window.__finishRow());
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem', 'split twin.dem']);
  await page.evaluate(() => window.__finishRow());
  await expect.poll(() => endLog(page)).toContain('1 of 2 split, 1 failed, 0 skipped');
});

test('Split all goes on past a split that throws, and says so', async ({ page }) => {
  await page.evaluate(() => { window.__splitThrows = ['two_maps.dem']; });
  await openWindow(page);
  await page.getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem']);
  await page.evaluate(() => window.__finishRow());
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem', 'split twin.dem']);
  await expect(page.locator('#toast-container')).toContainText('two_maps.dem could not be split');
  await page.evaluate(() => window.__finishRow());
  await expect.poll(() => endLog(page)).toContain('1 of 2 split, 1 failed, 0 skipped');
});

test('Split all keeps its state when the window is closed and opened again mid-run', async ({ page }) => {
  await openWindow(page);
  await page.getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem']);
  await page.locator('#queue-attention-close-btn').click();
  await openWindow(page);
  await expect(page.getByRole('button', { name: 'Split all' })).toBeDisabled();
  await expect(rowFor(page, 'two_maps.dem').locator('.multimap-split-btn')).toBeDisabled();
  await page.evaluate(() => window.__finishRow());
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem', 'split twin.dem']);
});

test('the bar counts a map installed while another still downloads', async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.check_demo_maps = () => [
      { state: 'missing', mapName: 'dod_x', demoName: 'a.dem', demoPath: 'a.dem', expectedChecksum: 1 },
      { state: 'missing', mapName: 'dod_y', demoName: 'b.dem', demoPath: 'b.dem', expectedChecksum: 2 },
    ];
    window.__downloads = [];
    window.__mockInvokeHandlers.download_map = () => new Promise((resolve) => { window.__downloads.push(resolve); });
    return window.__checkMaps();
  });
  await expect(page.locator('#queue-attention-text')).toContainText('2 maps needed');
  await openWindow(page);
  await page.locator('#map-download-all-btn').click();
  await expect.poll(() => page.evaluate(() => window.__downloads.length)).toBe(1);
  await page.evaluate(() => window.__downloads[0]({ alreadyCorrect: false, replacedPath: null }));
  await expect(page.locator('#queue-attention-text')).toContainText('1 map needed');
  await page.evaluate(() => window.__downloads[1]?.({ alreadyCorrect: false, replacedPath: null }));
});

test('a map row hidden with × comes back, and counts, when another demo needs the same map', async ({ page }) => {
  await page.evaluate(() => { window.__mapsMissing = true; return window.__checkMaps(); });
  await openWindow(page);
  await modal(page).locator('.map-row-dismiss').click();
  await expect(modal(page).locator('#map-warning-banner')).toBeHidden();
  await page.evaluate(() => {
    window.__mockInvokeHandlers.check_demo_maps = () => [
      { state: 'missing', mapName: 'dod_x', demoName: 'a.dem', demoPath: 'a.dem', expectedChecksum: 1 },
      { state: 'missing', mapName: 'dod_x', demoName: 'c.dem', demoPath: 'c.dem', expectedChecksum: 1 },
    ];
    return window.__checkMaps();
  });
  await expect(modal(page).locator('#map-warning-banner')).toContainText('c.dem');
  await expect(page.locator('#queue-attention-text')).toContainText('1 map needed');
});

test('opening the window puts focus in it, and closing returns it to Review & fix', async ({ page }) => {
  await openWindow(page);
  await expect(page.locator('#queue-attention-close-btn')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(modal(page)).toBeHidden();
  await expect(page.locator('#queue-attention-review-btn')).toBeFocused();
});

test('Escape leaves the window open while another dialog is on top', async ({ page }) => {
  await openWindow(page);
  await page.evaluate(() => {
    const other = document.createElement('div');
    other.className = 'modal';
    other.id = 'other-dialog';
    document.body.append(other);
  });
  await page.keyboard.press('Escape');
  await expect(modal(page)).toBeVisible();
  await page.evaluate(() => document.querySelector('#other-dialog').remove());
  await page.keyboard.press('Escape');
  await expect(modal(page)).toBeHidden();
});

test('the open window covers the queue: a click on a queue row lands in the window', async ({ page }) => {
  await openWindow(page);
  const hit = await queueRow(page, 'two_maps.dem').locator('input[type="checkbox"]').evaluate((el) => {
    const box = el.getBoundingClientRect();
    const top = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
    return !!top?.closest('#queue-attention-modal');
  });
  expect(hit).toBe(true);
});

test('in the window, Split and Repair are full-size buttons like Group, not badges', async ({ page }) => {
  await openWindow(page);
  const size = (locator) => locator.evaluate((el) => getComputedStyle(el).fontSize);
  expect(await size(rowFor(page, 'two_maps.dem').locator('.multimap-split-btn'))).toBe('12px');
  expect(await size(rowFor(page, 'broken.dem').locator('.damaged-repair-btn'))).toBe('12px');
  expect(await size(queueRow(page, 'two_maps.dem').locator('.multimap-split-btn'))).not.toBe('12px');
});

test('Review & fix is the primary button', async ({ page }) => {
  await expect(page.locator('#queue-attention-review-btn')).toHaveClass(/primary-btn/);
});
