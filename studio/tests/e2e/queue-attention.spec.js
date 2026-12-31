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
  await expect(page.locator('#queue-attention-text')).toHaveText('⚠ 6 demos need attention: 2 to split · 2 damaged · 2 with no camera');
  await expect(bar(page).locator('button')).toHaveText(['Review & fix']);
});

test('Review & fix lists each demo that needs something under its issue, naming its file', async ({ page }) => {
  await openWindow(page);
  await expect(page.locator('.queue-attention-heading h3')).toHaveText([
    'Two maps in one demo (2)', 'Damaged demos (2)', 'No camera data (2)',
  ]);
  await expect(rowFor(page, 'two_maps.dem')).toContainText('2 maps in one file');
  await expect(rowFor(page, 'broken.dem')).toContainText('Damaged partway');
  await expect(rowFor(page, 'frozen.dem')).toContainText('No camera data');
  await expect(rowFor(page, 'fine.dem')).toHaveCount(0);
  await expect(rowFor(page, 'done.dem')).toHaveCount(0);
});

test('the no-camera row says why nothing can fix it', async ({ page }) => {
  await openWindow(page);
  await expect(rowFor(page, 'frozen.dem').locator('.queue-attention-text')).toHaveAttribute('title', /Nothing can fix this/);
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
  await expect(page.locator('#queue-attention-text')).toContainText('1 with no camera');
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
  for (const name of ['two_maps.dem', 'twin.dem', 'broken.dem', 'broken2.dem', 'frozen.dem', 'worked.dem']) await rowFor(page, name).locator('.queue-attention-dismiss').click();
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
    const [a, b] = ['frozen.dem', 'fine.dem'].map((n) => window.__demos.find((d) => d.name === n));
    window.__offers = [{ keys: ['k1', 'k2'], demos: [a, b], half: { recorder_name: 'm00cat', map: 'dod_anzio', server: 'srv', confidence: 'Strong' } }];
    window.__redraw();
  });
  await openWindow(page);
  const group = page.locator('.queue-attention-section[data-kind="group"] .queue-attention-row');
  await expect(group.locator('.queue-attention-demo')).toHaveText('frozen.dem, fine.dem');
  await expect(group).toContainText('Look like one half of a match (m00cat, dod_anzio, srv)');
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
  expect(await endLog(page)).toContain('1 of 2 split, 0 failed, 0 cancelled, 1 skipped');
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
  await expect.poll(() => endLog(page)).toContain('1 of 2 split, 1 failed, 0 cancelled, 0 skipped');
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
  await expect.poll(() => endLog(page)).toContain('1 of 2 split, 1 failed, 0 cancelled, 0 skipped');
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

test('Tab stays inside the window, both ways (#2273)', async ({ page }) => {
  await openWindow(page);
  const close = page.locator('#queue-attention-close-btn');
  await expect(close).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(modal(page).locator('button').first()).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(close).toBeFocused();
});

test('dismissing a row by keyboard leaves the focus on the next row (#2273)', async ({ page }) => {
  await openWindow(page);
  const rows = section(page, 'camera').locator('tbody tr');
  await rows.first().locator('.queue-attention-dismiss').focus();
  await page.keyboard.press('Enter');
  await expect(rows).toHaveCount(1);
  await expect(rows.first().locator('.queue-attention-dismiss')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(section(page, 'camera')).toHaveCount(0);
  await expect(page.locator('#queue-attention-close-btn')).toBeFocused();
});

// The browser presses the focused button again on every repeat.
const holdEnter = async (page) => {
  for (let i = 0; i < 4; i += 1) await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
};

test('Enter held on a × dismisses one row and leaves the window open (#2273)', async ({ page }) => {
  await openWindow(page);
  const camera = section(page, 'camera').locator('tbody tr');
  await camera.first().locator('.queue-attention-dismiss').focus();
  await holdEnter(page);
  await expect(camera).toHaveCount(1);
  await expect(modal(page)).toBeVisible();
  await expect(camera.first().locator('.queue-attention-dismiss')).toBeFocused();
  // Let go: the next press counts.
  await page.keyboard.press('Enter');
  await expect(section(page, 'camera')).toHaveCount(0);
});

test('Enter held on Review & fix leaves the window open (#2273)', async ({ page }) => {
  await page.locator('#queue-attention-review-btn').focus();
  await holdEnter(page);
  await expect(modal(page)).toBeVisible();
  await expect(page.locator('#queue-attention-close-btn')).toBeFocused();
});

for (const [what, demo, selector] of [
  ['Split', 'two_maps.dem', '.multimap-split-btn'], ['Repair', 'broken.dem', '.damaged-repair-btn'],
]) {
  test(`${what} pressed by keyboard leaves the focus in the window while it runs (#2273)`, async ({ page }) => {
    await openWindow(page);
    const button = rowFor(page, demo).locator(selector);
    await button.focus();
    await page.keyboard.press('Enter');
    await expect(button).toBeDisabled();
    await expect(page.locator('.queue-attention-window')).toBeFocused();
  });
}

test('dismissing a map row by keyboard leaves the focus on the next one, then in the window (#2273)', async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.check_demo_maps = () => ['dod_x', 'dod_y'].map((mapName) => (
      { state: 'missing', mapName, demoName: 'a.dem', demoPath: 'a.dem', expectedChecksum: 1 }));
    return window.__checkMaps();
  });
  await openWindow(page);
  const dismiss = page.locator('#map-warning-banner .map-row-dismiss');
  await expect(dismiss).toHaveCount(2);
  await dismiss.first().focus();
  await holdEnter(page);
  await expect(dismiss).toHaveCount(1);
  await expect(dismiss).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('#map-warning-banner')).toBeHidden();
  await expect(page.locator('.queue-attention-window')).toBeFocused();
});

test('Tab goes round in a window opened over this one (#2273)', async ({ page }) => {
  await openWindow(page);
  await page.evaluate(() => {
    const over = document.createElement('div');
    over.className = 'modal';
    over.style.display = 'flex';
    over.innerHTML = `<div class="modal-content"><details><summary id="over-more">More</summary><button>Folded</button></details>
      <input type="radio" name="over-kind"><input type="radio" name="over-kind" id="over-picked" checked>
      <button id="over-close">Close</button></div>`;
    document.body.append(over);
    // A window such as Setup focuses nothing as it opens.
    document.activeElement.blur();
  });
  await page.keyboard.press('Tab');
  await expect(page.locator('#over-more')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(page.locator('#over-close')).toBeFocused();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await expect(page.locator('#over-picked')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.locator('#over-close')).toBeFocused();
});

test('a redraw from elsewhere leaves the window where it was scrolled to (#2273)', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 420 });
  await openWindow(page);
  const scrolled = () => page.locator('.queue-attention-body').evaluate((el) => el.scrollTop);
  await rowFor(page, 'worked.dem').locator('.queue-attention-dismiss').focus();
  expect(await scrolled()).toBeGreaterThan(0);
  await page.locator('.queue-attention-body').evaluate((el) => { el.scrollTop = 0; });
  await page.evaluate(() => window.__redraw());
  await expect(rowFor(page, 'worked.dem').locator('.queue-attention-dismiss')).toBeFocused();
  expect(await scrolled()).toBe(0);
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
  await expect(rowFor(page, 'two_maps.dem').locator('.multimap-split-btn')).toHaveText('Split');
  await expect(rowFor(page, 'broken.dem').locator('.damaged-repair-btn')).toHaveText('Repair');
  expect(await size(rowFor(page, 'broken.dem').locator('.damaged-repair-btn'))).toBe('12px');
  expect(await size(queueRow(page, 'two_maps.dem').locator('.multimap-split-btn'))).not.toBe('12px');
});

test('Review & fix is the primary button', async ({ page }) => {
  await expect(page.locator('#queue-attention-review-btn')).toHaveClass(/primary-btn/);
});

const section = (page, kind) => page.locator(`.queue-attention-section[data-kind="${kind}"]`);
const allDone = (page) => page.evaluate(() => window.__finishRow());
const logLine = (page, text) => page.evaluate((t) => window.__mockInvocations.map((c) => c.args?.message).find((m) => m?.includes(t)), text);

test('Split all counts a split the user cancelled as cancelled, not failed', async ({ page }) => {
  await page.evaluate(() => { window.__splitCancels = ['two_maps.dem']; });
  await openWindow(page);
  await section(page, 'split').getByRole('button', { name: 'Split all' }).click();
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem']);
  await allDone(page);
  await expect.poll(() => calls(page)).toEqual(['split two_maps.dem', 'split twin.dem']);
  await allDone(page);
  await expect.poll(() => endLog(page)).toContain('1 of 2 split, 0 failed, 1 cancelled, 0 skipped');
});

test('Repair all repairs every damaged demo one after the other and logs the counts', async ({ page }) => {
  await openWindow(page);
  await section(page, 'repair').getByRole('button', { name: 'Repair all' }).click();
  await expect.poll(() => calls(page)).toEqual(['repair broken.dem']);
  await expect(rowFor(page, 'broken.dem').locator('.damaged-repair-btn')).toBeDisabled();
  await allDone(page);
  await expect.poll(() => calls(page)).toEqual(['repair broken.dem', 'repair broken2.dem']);
  await allDone(page);
  await expect.poll(() => logLine(page, 'Repair all done')).toContain('2 of 2 repaired, 0 failed, 0 cancelled, 0 skipped');
  expect(await logLine(page, 'Repair all: 2 demos')).toBeTruthy();
});

test('Repair all skips a demo that left the queue and counts one that fails', async ({ page }) => {
  await page.evaluate(() => { window.__splitFails = ['broken.dem']; });
  await openWindow(page);
  await page.locator('.queue-attention-section[data-kind="repair"]').getByRole('button', { name: 'Repair all' }).click();
  await expect.poll(() => calls(page)).toEqual(['repair broken.dem']);
  await page.evaluate(() => {
    window.__demos.splice(window.__demos.findIndex((d) => d.name === 'broken2.dem'), 1);
    window.__finishRow();
  });
  await expect.poll(() => logLine(page, 'Repair all done')).toContain('0 of 2 repaired, 1 failed, 0 cancelled, 1 skipped');
});

// Repair all's BUSY path (#2231): a row's own Repair is still running for
// broken2.dem when Repair all reaches it, so Repair all starts nothing for it
// and counts it skipped. The harness keeps one __finishRow, so the row's job
// is kept apart and ended last.
test('Repair all skips a demo whose row Repair is already running', async ({ page }) => {
  await openWindow(page);
  await rowFor(page, 'broken2.dem').locator('.damaged-repair-btn').click();
  await expect.poll(() => calls(page)).toEqual(['repair broken2.dem']);
  await page.evaluate(() => { window.__finishRowJob = window.__finishRow; });
  await section(page, 'repair').getByRole('button', { name: 'Repair all' }).click();
  await expect.poll(() => calls(page)).toEqual(['repair broken2.dem', 'repair broken.dem']);
  await allDone(page);
  await expect.poll(() => logLine(page, 'Repair all done')).toContain('1 of 2 repaired, 0 failed, 0 cancelled, 1 skipped');
  expect(await calls(page)).toEqual(['repair broken2.dem', 'repair broken.dem']);
  await page.evaluate(() => window.__finishRowJob());
});

test('Repair all goes on past a repair that throws, and says so', async ({ page }) => {
  await page.evaluate(() => { window.__splitThrows = ['broken.dem']; });
  await openWindow(page);
  await section(page, 'repair').getByRole('button', { name: 'Repair all' }).click();
  await expect.poll(() => calls(page)).toEqual(['repair broken.dem']);
  await allDone(page);
  await expect.poll(() => calls(page)).toEqual(['repair broken.dem', 'repair broken2.dem']);
  await allDone(page);
  await expect.poll(() => logLine(page, 'Repair all done')).toContain('1 of 2 repaired, 1 failed');
});

test('Dismiss all hides every row of one section only', async ({ page }) => {
  await openWindow(page);
  await section(page, 'repair').getByRole('button', { name: 'Dismiss all' }).click();
  await expect(section(page, 'repair')).toHaveCount(0);
  await expect(section(page, 'split')).toHaveCount(1);
  await expect(page.locator('#queue-attention-text')).not.toContainText('damaged');
  expect(await logLine(page, 'dismissed all repair: 2 rows')).toBeTruthy();
});

test('every section has Dismiss all and the group section has no Group all', async ({ page }) => {
  await page.evaluate(() => {
    const [a, b] = window.__demos.slice(0, 2);
    window.__offers = [{ keys: ['k1', 'k2'], demos: [a, b], half: { map: 'dod_anzio', confidence: 'Strong' } }];
    window.__redraw();
  });
  await openWindow(page);
  await expect(page.getByRole('button', { name: 'Dismiss all' })).toHaveCount(4);
  await expect(section(page, 'group').getByRole('button')).toHaveText(['Dismiss all', 'Group', 'Never for these', '×']);
});

test('a No camera row has a garbage-can button that removes the demo from the project, no confirm without work', async ({ page }) => {
  await openWindow(page);
  const can = rowFor(page, 'frozen.dem').locator('.list-editor-remove-btn');
  await expect(can).toHaveAttribute('title', 'Remove from project');
  await expect(can).toHaveAttribute('aria-label', 'Remove from project');
  await can.click();
  await expect(rowFor(page, 'frozen.dem')).toHaveCount(0);
  expect(await page.evaluate(() => window.__demos.some((d) => d.name === 'frozen.dem'))).toBe(false);
  expect(await logLine(page, 'removed frozen.dem from the project')).toBeTruthy();
});

test('removing a demo with work asks the way the queue row does, and No keeps it', async ({ page }) => {
  await openWindow(page);
  await page.evaluate(() => { window.__trackedAnswer = false; });
  await rowFor(page, 'worked.dem').locator('.list-editor-remove-btn').click();
  await expect(rowFor(page, 'worked.dem')).toHaveCount(1);
  await page.evaluate(() => { window.__trackedAnswer = true; });
  await rowFor(page, 'worked.dem').locator('.list-editor-remove-btn').click();
  await expect(rowFor(page, 'worked.dem')).toHaveCount(0);
  expect(await page.evaluate(() => window.__trackedAsked)).toEqual(['worked.dem', 'worked.dem']);
});

test('a demo already gone from the queue when the answer comes is not logged as removed', async ({ page }) => {
  await openWindow(page);
  await page.evaluate(() => { window.__gate = new Promise((resolve) => { window.__openGate = resolve; }); });
  await rowFor(page, 'worked.dem').locator('.list-editor-remove-btn').click();
  await page.evaluate(() => {
    window.__demos.splice(window.__demos.findIndex((d) => d.name === 'worked.dem'), 1);
    window.__openGate();
  });
  await settle(page);
  expect(await logLine(page, 'removed worked.dem from the project')).toBeFalsy();
});

test('the garbage can keeps a demo being repaired and says why (#2137)', async ({ page }) => {
  await openWindow(page);
  await page.evaluate(() => window.__beginJob('frozen.dem', 'REPAIR'));
  await rowFor(page, 'frozen.dem').locator('.list-editor-remove-btn').click();
  await expect(page.locator('#toast-container')).toContainText('"frozen.dem" stays in the queue while it is being repaired or its repair is added. Remove it once that ends.');
  await expect(rowFor(page, 'frozen.dem')).toHaveCount(1);
  expect(await page.evaluate(() => window.__demos.some((d) => d.name === 'frozen.dem'))).toBe(true);
  await page.evaluate(() => window.__endJob());
});

test('Remove all keeps a demo being split, says why, and removes the others (#2137)', async ({ page }) => {
  await openWindow(page);
  await page.evaluate(() => window.__beginJob('frozen.dem', 'SPLIT'));
  await section(page, 'camera').getByRole('button', { name: 'Remove all' }).click();
  await expect(page.locator('#toast-container')).toContainText('"frozen.dem" stays in the queue while it is being split or its maps are added. Remove it once that ends.');
  await expect(page.locator('#themed-confirm-message')).toContainText('Remove 1 demo from the project?');
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(rowFor(page, 'worked.dem')).toHaveCount(0);
  expect(await page.evaluate(() => window.__demos.map((d) => d.name))).toContain('frozen.dem');
  expect(await page.evaluate(() => window.__demos.map((d) => d.name))).not.toContain('worked.dem');
  expect(await logLine(page, 'Remove all done: 1 of 1 removed')).toBeTruthy();
  await page.evaluate(() => window.__endJob());
});

test('Remove all keeps a demo whose split starts while its confirm is open, with one toast (#2137)', async ({ page }) => {
  await openWindow(page);
  await section(page, 'camera').getByRole('button', { name: 'Remove all' }).click();
  await expect(page.locator('#themed-confirm-message')).toContainText('Remove 2 demos from the project?');
  await page.evaluate(() => window.__beginJob('frozen.dem', 'SPLIT'));
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(rowFor(page, 'worked.dem')).toHaveCount(0);
  await expect(page.locator('#toast-container')).toContainText('"frozen.dem" stays in the queue while it is being split or its maps are added. Remove it once that ends.');
  await expect(page.locator('#toast-container .toast-warning')).toHaveCount(1);
  expect(await page.evaluate(() => window.__demos.map((d) => d.name))).toContain('frozen.dem');
  expect(await logLine(page, 'Remove all: 1 demo, 1 with work')).toBeTruthy();
  expect(await logLine(page, 'Remove all done: 1 of 1 removed')).toBeTruthy();
  await page.evaluate(() => window.__endJob());
});

test('Remove all is disabled while its confirm is open, and comes back on No', async ({ page }) => {
  await openWindow(page);
  const removeAll = section(page, 'camera').getByRole('button', { name: 'Remove all' });
  await removeAll.click();
  await expect(page.locator('#themed-confirm-modal')).toBeVisible();
  await expect(removeAll).toBeDisabled();
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect(removeAll).toBeEnabled();
});

test('Esc on Remove all\'s confirm keeps the window open and the focus on Remove all (#2418)', async ({ page }) => {
  await openWindow(page);
  const removeAll = section(page, 'camera').getByRole('button', { name: 'Remove all' });
  await removeAll.focus();
  await removeAll.click();
  await expect(page.locator('#themed-confirm-modal')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
  await expect(modal(page)).toBeVisible();
  await expect(removeAll).toBeEnabled();
  await expect(removeAll).toBeFocused();
});

test('removing the last No camera demo puts the focus on Close (#2418)', async ({ page }) => {
  await openWindow(page);
  await section(page, 'camera').getByRole('button', { name: 'Remove all' }).click();
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(section(page, 'camera')).toHaveCount(0);
  await expect(page.locator('#queue-attention-close-btn')).toBeFocused();
});

test('Remove all asks once, naming the count and how many have work, then removes them all', async ({ page }) => {
  await openWindow(page);
  await section(page, 'camera').getByRole('button', { name: 'Remove all' }).click();
  await expect(page.locator('#themed-confirm-message')).toContainText('Remove 2 demos from the project? 1 has work on it');
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(section(page, 'camera')).toHaveCount(0);
  expect(await page.evaluate(() => window.__demos.map((d) => d.name))).not.toContain('worked.dem');
  expect(await logLine(page, 'Remove all: 2 demos, 1 with work')).toBeTruthy();
  expect(await logLine(page, 'Remove all done: 2 of 2 removed')).toBeTruthy();
});

test('Remove all keeps everything when the confirm is refused', async ({ page }) => {
  await openWindow(page);
  await section(page, 'camera').getByRole('button', { name: 'Remove all' }).click();
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect(section(page, 'camera').locator('tbody tr')).toHaveCount(2);
});

test('each section is a table with Demo, Problem, Action columns', async ({ page }) => {
  await openWindow(page);
  await expect(section(page, 'split').locator('thead th')).toHaveText(['Demo', 'Problem', 'Action', '']);
});

test('a long table scrolls after about eight rows, its header staying', async ({ page }) => {
  await page.evaluate(() => {
    for (let i = 0; i < 12; i += 1) window.__demos.push({ name: `cam${i}.dem`, path: `C:\\demos\\cam${i}.dem`, streaks: [], signon_maps: ['dod_anzio'], no_camera_data: true });
    window.__redraw();
  });
  await openWindow(page);
  const wrap = section(page, 'camera').locator('.queue-attention-table-wrap');
  const [client, scroll] = await wrap.evaluate((el) => [el.clientHeight, el.scrollHeight]);
  expect(scroll).toBeGreaterThan(client);
  expect(client).toBeLessThan(320);
});

test('the Maps needed list is a table with Map, Problem, Demos, Action columns', async ({ page }) => {
  await page.evaluate(() => { window.__mapsMissing = true; return window.__checkMaps(); });
  await openWindow(page);
  await expect(modal(page).locator('#map-warning-banner thead th')).toHaveText(['Map', 'Problem', 'Demos', 'Action', '']);
  await expect(modal(page).locator('#map-download-all-btn')).toBeVisible();
  await expect(modal(page).locator('#map-dismiss-btn')).toBeVisible();
});

test('closing after the last row is fixed puts focus on the queue, not the page top', async ({ page }) => {
  await openWindow(page);
  for (const kind of ['split', 'repair', 'camera']) await section(page, kind).getByRole('button', { name: 'Dismiss all' }).click();
  await expect(bar(page)).toBeHidden();
  await page.locator('#queue-attention-close-btn').click();
  expect(await page.evaluate(() => document.activeElement?.id)).toBe('master-demo-table');
  // Focusable only until it loses the focus: a later click on it takes none.
  await page.evaluate(() => document.activeElement.blur());
  await expect(page.locator('#master-demo-table')).not.toHaveAttribute('tabindex');
});
