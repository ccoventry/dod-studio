// A saved value a select doesn't offer (a newer Studio's codec) is shown on an
// extra option, saved back unchanged, and replaced by the player's own pick
// (#1580, #1623). Real <select> behaviour: what the browser does when the
// selected option is added or removed is the part a stand-in can't check.
import { test, expect, waitForBoot } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ render_codec: 'av1_future', target_drives: ['E:/caps'] }),
    };
  });
});

/** The render_codec of the newest save_settings call. */
const lastSavedCodec = (page) => page.evaluate(() => {
  const saves = window.__mockInvocations.filter((c) => c.cmd === 'save_settings');
  return saves.length ? saves[saves.length - 1].args.settings.render_codec : null;
});

/** Any change that makes the app save the settings. */
async function triggerSave(page, folder) {
  await page.evaluate((f) => {
    document.querySelector('#drive-path-input').value = f;
    document.querySelector('#add-drive-btn').click();
  }, folder);
}

test('a kept codec shows on an extra option, saves unchanged, and a pick replaces it (#1623)', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  const select = page.locator('#render-codec-select');
  const before = await select.locator('option').count();
  await expect.poll(() => select.locator('option').count()).toBe(before);
  await expect(select).toHaveValue('prores_422');
  const extra = select.locator('option', { hasText: 'av1_future' });
  await expect(extra).toHaveCount(1);
  await expect(extra).toHaveText(/in use; "av1_future" is saved by another version/);

  await triggerSave(page, 'G:/one');
  await expect.poll(() => lastSavedCodec(page)).toBe('av1_future');

  // Picking the option the extra one stands for changes the setting.
  // (The select is on a tab that isn't showing, so the pick is made in the page.)
  await select.evaluate((el) => {
    el.selectedIndex = [...el.options].findIndex((o) => o.value === 'prores_422');
    el.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await expect(select.locator('option', { hasText: 'av1_future' })).toHaveCount(0);
  await triggerSave(page, 'G:/two');
  await expect.poll(() => lastSavedCodec(page)).toBe('prores_422');
});
