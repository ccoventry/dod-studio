// themed_confirm.js — driven against tests/e2e/themed-confirm.html.
// See tests/e2e/README.md for what this style of test covers.
import { test, expect } from './fixtures.js';

async function gotoHarness(page) {
  await page.goto('/tests/e2e/themed-confirm.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

test.describe('themed_confirm', () => {
  test('is hidden until triggered, and shows the message', async ({ page }) => {
    await gotoHarness(page);
    await expect(page.locator('#themed-confirm-modal')).toBeHidden();

    await page.locator('#trigger-default-btn').click();

    await expect(page.locator('#themed-confirm-modal')).toBeVisible();
    await expect(page.locator('#themed-confirm-message')).toHaveText('Delete 3 files?');
  });

  test('clicking Confirm resolves true and hides the modal', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-default-btn').click();
    await page.locator('#themed-confirm-ok-btn').click();

    await expect(page.locator('#themed-confirm-modal')).toBeHidden();
    await expect(page.locator('#result')).toHaveText('true');
  });

  test('clicking Cancel resolves false and hides the modal', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-default-btn').click();
    await page.locator('#themed-confirm-cancel-btn').click();

    await expect(page.locator('#themed-confirm-modal')).toBeHidden();
    await expect(page.locator('#result')).toHaveText('false');
  });

  test('custom title/labels override the defaults, and default labels come back on the next call', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-custom-btn').click();

    await expect(page.locator('#themed-confirm-title')).toHaveText('Remove Demo');
    await expect(page.locator('#themed-confirm-ok-btn')).toHaveText('Remove');
    await expect(page.locator('#themed-confirm-cancel-btn')).toHaveText('Keep It');
    await page.locator('#themed-confirm-ok-btn').click();

    await page.locator('#trigger-default-btn').click();
    await expect(page.locator('#themed-confirm-title')).toHaveText('Confirm');
    await expect(page.locator('#themed-confirm-ok-btn')).toHaveText('Confirm');
    await expect(page.locator('#themed-confirm-cancel-btn')).toHaveText('Cancel');
  });

  test('a second call while one is pending resolves the first call, not two independent answers', async ({ page }) => {
    await gotoHarness(page);
    // Fire both triggers back to back without waiting — the module only
    // tracks one pendingResolve, so the second call's modal state wins and
    // the one Promise in flight resolves to whatever button is actually
    // clicked. This documents that behavior rather than asserting a queue
    // that doesn't exist.
    await page.locator('#trigger-default-btn').click();
    await page.locator('#trigger-custom-btn').click();
    await expect(page.locator('#themed-confirm-message')).toHaveText('Remove this tracked demo?');

    await page.locator('#themed-confirm-ok-btn').click();
    await expect(page.locator('#result')).toHaveText('true');
  });
});

test.describe('themed_confirm details (#477)', () => {
  test('a long list scrolls on its own; the question and buttons stay outside it', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-details-btn').click();

    const details = page.locator('#themed-confirm-details');
    await expect(details.locator('.themed-confirm-detail')).toHaveCount(30);
    await expect(details.locator('.themed-confirm-detail').first()).toHaveAttribute('title', 'C:\games\dod\folder0\demo0.dem');
    const scrolls = await details.evaluate((el) => el.scrollHeight > el.clientHeight && getComputedStyle(el).overflowY === 'auto');
    expect(scrolls).toBe(true);

    await expect(page.locator('#themed-confirm-footer')).toHaveText('Use the new locations?');
    const outside = await page.evaluate(() => {
      const list = document.querySelector('#themed-confirm-details');
      return !list.contains(document.querySelector('#themed-confirm-footer'))
        && !list.contains(document.querySelector('#themed-confirm-ok-btn'));
    });
    expect(outside).toBe(true);
    await expect(page.locator('#themed-confirm-ok-btn')).toBeInViewport();
  });

  test('a plain confirm afterwards shows no list or footer', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-details-btn').click();
    await page.locator('#themed-confirm-cancel-btn').click();
    await page.locator('#trigger-default-btn').click();
    await expect(page.locator('#themed-confirm-details')).toBeHidden();
    await expect(page.locator('#themed-confirm-footer')).toBeHidden();
  });

  test('a notice hides Cancel, and the next confirm shows it again', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-notice-btn').click();
    await expect(page.locator('#themed-confirm-cancel-btn')).toBeHidden();
    await page.locator('#themed-confirm-ok-btn').click();
    await expect(page.locator('#result')).toHaveText('true');
    await page.locator('#trigger-default-btn').click();
    await expect(page.locator('#themed-confirm-cancel-btn')).toBeVisible();
  });

  test('Esc answers as Cancel and gives the focus back; a notice without Cancel stays open (part of #2273)', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-default-btn').focus();
    await page.keyboard.press('Enter');
    await expect(page.locator('#themed-confirm-modal')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.locator('#themed-confirm-modal')).toBeHidden();
    await expect(page.locator('#result')).toHaveText('false');
    await expect(page.locator('#trigger-default-btn')).toBeFocused();

    await page.locator('#trigger-notice-btn').click();
    await page.keyboard.press('Escape');
    await expect(page.locator('#themed-confirm-modal')).toBeVisible();
    await page.locator('#themed-confirm-ok-btn').click();
    await expect(page.locator('#result')).toHaveText('true');
  });
});

test('a red button keeps its red under the mouse (part of #2273)', async ({ page }) => {
  await gotoHarness(page);
  await page.addStyleTag({ url: '/src/styles.css' });
  await page.locator('#trigger-default-btn').click();
  const ok = page.locator('#themed-confirm-ok-btn');
  await ok.evaluate((el) => { el.className = 'danger-btn'; });
  const colours = () => ok.evaluate((el) => { const s = getComputedStyle(el); return [s.color, s.borderTopColor, s.backgroundColor]; });
  const [text, edge, fill] = await colours();
  await ok.hover();
  // The hover shows by its background alone.
  await expect.poll(async () => (await colours())[2]).not.toBe(fill);
  expect((await colours()).slice(0, 2)).toEqual([text, edge]);
});

test.describe('themed_confirm message updates', () => {
  test('rewrite the open dialog, and nothing once it has closed (#937)', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#trigger-default-btn').click();
    await page.evaluate(() => window.__setMessage('Delete 3 files? About 3 s.'));
    await expect(page.locator('#themed-confirm-message')).toHaveText('Delete 3 files? About 3 s.');
    await page.locator('#themed-confirm-cancel-btn').click();
    await page.evaluate(() => window.__setMessage('too late'));
    await expect(page.locator('#themed-confirm-message')).toHaveText('Delete 3 files? About 3 s.');
  });
});
