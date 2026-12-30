// The Demo Auditor in an installed build (auditor_page.js, page_off.js): its tab,
// and its line in the new look, stay in the window grey with the reason, nothing
// opens the page or starts its tools, and its saved settings are kept. The other
// specs run as a build made on this PC, where the page opens.
import { test, expect, waitForBoot } from './fixtures.js';

const REASON = "emporarily disabled while it's being tested";
const SAVED = { audit_look_in_zips: true, demo_rename_pov_template: '{map}_{player}', demo_rename_lowercase: true };

async function boot(page, { newUi = false } = {}) {
  await page.addInitScript(([on, saved]) => {
    window.__saves = [];
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], new_ui: on, auditor_table_height_px: 500, ...saved }),
      save_settings: ({ settings }) => { window.__saves.push(settings); },
      demo_auditor_allowed: () => false,
      // The new look shows only in a build made on this PC so far; here it stands
      // for a later release that has it.
      hook_dll_override_allowed: () => on,
      scan_demo_folders: () => [],
    };
  }, [newUi, SAVED]);
  await page.goto('/index.html');
  await waitForBoot(page);
}

const tab = (page) => page.locator('.nav-tab-btn[data-nav="demo-auditor"]');
const auditorLine = (page) => page.locator('.shell-item[data-page="auditor"]');
const tip = (page) => page.locator('.info-tooltip.visible');

/** Hover and keyboard focus say why; no press opens the page. */
async function expectShut(page, button, reason) {
  await expect(button).toBeVisible();
  await expect(button).toHaveAttribute('aria-disabled', 'true');
  await expect(button).toHaveAccessibleDescription(reason);
  await button.hover();
  await expect(tip(page)).toHaveText(reason);
  await page.mouse.move(600, 500);
  await expect(tip(page)).toHaveCount(0);
  await button.focus();
  await expect(button).toBeFocused();
  await expect(tip(page)).toHaveText(reason);
  await page.keyboard.press('Enter');
  await page.keyboard.press('Space');
  await button.click({ force: true });
  await expect(page.locator('#pane-demo-auditor')).toBeHidden();
  await expect(page.locator('#footer-demo-auditor')).toBeHidden();
}

test('its tab is grey, says why, and opens nothing', async ({ page }) => {
  await boot(page);
  await expect(tab(page)).toHaveText('Demo Auditor disabled');
  await expectShut(page, tab(page), `T${REASON}`);
  await expect(page.locator('.nav-tab-btn.active')).toHaveAttribute('data-nav', 'workspace');
  await expect(page.locator('#pane-workspace')).toBeVisible();
  // The tabs beside it still open.
  await page.locator('.nav-tab-btn[data-nav="demo-analyzer"]').click();
  await expect(page.locator('#pane-demo-analyzer')).toBeVisible();
  await tab(page).click({ force: true });
  await expect(page.locator('#pane-demo-analyzer')).toBeVisible();
});

test('none of its tools starts, and its settings are saved as they were', async ({ page }) => {
  await boot(page);
  const asked = await page.evaluate(() => window.__mockInvocations.map((call) => call.cmd));
  expect(asked).toContain('demo_auditor_allowed');
  expect(asked.filter((cmd) => /audit_|_audit|fixed_drives|protocol47|demo_rename|damaged|multi_map/.test(cmd))).toEqual([]);
  // Any other setting's change writes the whole file.
  await page.locator('[data-capture-subtab="configuration"]').click();
  const before = await page.evaluate(() => window.__saves.length);
  await page.evaluate(() => document.querySelector('#hlae-path-input').dispatchEvent(new Event('change')));
  await expect.poll(() => page.evaluate(() => window.__saves.length)).toBeGreaterThan(before);
  expect(await page.evaluate(() => window.__saves.at(-1))).toMatchObject({ ...SAVED, auditor_table_height_px: 500 });
});

// The smallest window Studio allows, one just wide enough for the word, and the size
// it opens at.
for (const width of [800, 1060, 1200]) {
  test(`the top bar holds the tab at ${width} px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await boot(page);
    const bar = await page.locator('#top-navbar').evaluate((el) => {
      const boxes = [...el.children].map((child) => child.getBoundingClientRect());
      const tabs = [...el.querySelectorAll('.nav-tab-btn')].map((b) => b.getBoundingClientRect());
      return {
        overflow: el.scrollWidth - el.clientWidth,
        overlaps: boxes.slice(1).filter((box, i) => box.left < boxes[i].right - 1).length,
        rows: new Set(tabs.map((box) => Math.round(box.height))).size,
      };
    });
    expect(bar).toEqual({ overflow: 0, overlaps: 0, rows: 1 });
  });
}

for (const [kind, width] of [['full', 1400], ['thin', 1000]]) {
  test(`its line in the new look's ${kind} sidebar is grey, says why, and opens nothing`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await boot(page, { newUi: true });
    await expectShut(page, auditorLine(page), `Auditor: t${REASON}`);
    await expect(auditorLine(page).locator('.shell-item-count')).toBeVisible({ visible: kind === 'full' });
    await expect(page.locator('.shell-item[aria-current="page"]')).toHaveAttribute('data-page', 'demos');
    // One of the frame's own pages stays open too.
    await page.locator('.shell-item[data-page="help"]').click();
    await auditorLine(page).click({ force: true });
    await expect(page.locator('.shell-item[aria-current="page"]')).toHaveAttribute('data-page', 'help');
  });
}
