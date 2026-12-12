// Review highlights and Launch Preview getting demos ready (#1962): the steps
// go on a status line with a bar, and the button that started it keeps its
// label and its width. Driven against the real shell (sizing-data.js).
import { test, expect } from './fixtures.js';
import { bootWithDemos } from './sizing-data.js';

const DEMOS = 124;
const LONG_NAME = 'wsod25_group_stage_round_3_vs_the_extraordinarily_long_clan_name_gaming_dod_anzio_final_pov_m00cat.dem';

const step = (job, demo, demos, percent) => ({
  job, demo, demos, percent, done: false,
  status: `Checking ${demo % 2 ? LONG_NAME : 'a.dem'} for too many entities (${percent}%)`,
});
const emit = (page, payload) => page.evaluate((p) => window.__mockEmit('preview_trim', p), payload);
/** Ends the job the mocked backend is holding: with an answer, or an error. */
const finish = (page, error = null) => page.evaluate((e) => window.__finish(e), error);

async function boot(page) {
  await page.setViewportSize({ width: 1280, height: 720 });
  await bootWithDemos(page, 4);
  await page.evaluate(() => {
    const held = () => new Promise((resolve, reject) => {
      window.__finish = (error) => (error ? reject(error) : resolve({ count: 1, launched: false, pid: 1 }));
    });
    Object.assign(window.__mockInvokeHandlers, {
      files_exist: ({ paths }) => paths.map(() => true),
      check_running_game: () => ({ state: 'match', pid: 1 }),
      check_engine_processes: () => true,
      start_highlight_review: held,
      send_preview_to_running_game: held,
    });
  });
}

const held = (page, cmd) => expect.poll(() => page.evaluate(
  (c) => window.__mockInvocations.some((i) => i.cmd === c), cmd,
)).toBe(true);

/** The button's box and label, which must stay as they are. */
const look = async (button) => ({ box: await button.boundingBox(), label: await button.textContent() });

test.describe('Review highlights', () => {
  async function startReview(page) {
    await boot(page);
    const button = page.locator('#review-highlights-btn');
    const line = page.locator('#scan-status');
    const before = { ...(await look(button)), line: await line.textContent(), lineBox: await line.boundingBox() };
    await button.click();
    await held(page, 'start_highlight_review');
    return { button, line, before };
  }

  for (const [how, error] of [['ends', null], ['fails', 'a.dem cannot be trimmed']]) {
    test(`the button keeps its width while demos are checked, and the line goes back when it ${how}`, async ({ page }) => {
      const { button, line, before } = await startReview(page);
      await expect(button).toBeDisabled();
      const heights = new Set();
      for (const demo of [1, 12, 123]) {
        await emit(page, step('review', demo, DEMOS, demo / 2));
        await expect(line).toContainText(`Demo ${demo} of ${DEMOS}: Checking `);
        const now = await look(button);
        expect(now.label).toBe(before.label);
        expect(now.box.width).toBe(before.box.width);
        // Nor does it move up and down with the length of the demo's name.
        heights.add(now.box.y);
        expect(await line.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
      }
      expect(heights.size).toBe(1);
      await expect(page.locator('#scan-progress')).toBeVisible();
      await expect(page.locator('#scan-progress .progress-bar-fill')).toHaveAttribute('style', /width: 61.5%/);
      await finish(page, error);
      await expect(button).toBeEnabled();
      await expect(line).toHaveText(before.line);
      // Back to the height it had, not held at two lines.
      await expect(line).not.toHaveClass(/two-lines/);
      expect((await line.boundingBox()).height).toBe(before.lineBox.height);
      await expect(page.locator('#scan-progress')).toBeHidden();
    });
  }
});

test.describe('Launch Preview', () => {
  test('the button keeps its place and width, and stays greyed when another demo is picked', async ({ page }) => {
    await boot(page);
    const rows = page.locator('#master-demo-table-body tr');
    await rows.nth(2).click();
    const button = page.locator('#btn-launch-preview');
    const row = page.locator('#preview-progress');
    const queueLine = await page.locator('#scan-status').textContent();
    await expect(row).toBeHidden();
    const before = await look(button);
    await button.click();
    await held(page, 'send_preview_to_running_game');
    await expect(row).toContainText('Launching…');
    for (const percent of [10, 55]) {
      await emit(page, step('preview', 1, 1, percent));
      await expect(row).toContainText(`(${percent}%)`);
      await expect(row).not.toContainText('Demo 1 of 1');
      expect(await look(button)).toEqual(before);
    }
    await expect(page.locator('#preview-progress-bar .progress-bar-fill')).toHaveAttribute('style', /width: 55%/);
    await expect(page.locator('#scan-status')).toHaveText(queueLine);

    await rows.nth(3).click();
    await expect(button).toBeDisabled();
    await finish(page, 'a.dem cannot be trimmed');
    await expect(row).toBeHidden();
    await expect(button).toBeEnabled();
  });
});
