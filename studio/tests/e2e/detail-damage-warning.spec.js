// Highlight Details' damaged-demo warning (#1668) -- driven against
// tests/e2e/detail-damage-warning.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/detail-damage-warning.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

const warning = (page) => page.locator('#detail-streaks-container .detail-damage-warning');
const note = (page) => warning(page).locator('.detail-damage-afterroll');
const show = (page, name) => page.evaluate((n) => window.__show(n), name);
const repairBtn = (page) => warning(page).locator('.damaged-repair-btn', { hasText: /^Repair$/ });
// Holds a repair open until `window.__release()`.
const holdRepairs = (page) => page.evaluate(() => {
  window.__gate = new Promise((resolve) => { window.__release = resolve; });
});

test('a whole demo shows no warning', async ({ page }) => {
  await show(page, 'whole');
  await expect(warning(page)).toHaveCount(0);
  await expect(page.locator('#detail-streaks-list')).toBeVisible();
});

test('a damaged demo says where, above the list, with a Repair that repairs it', async ({ page }) => {
  await show(page, 'broken');
  await expect(warning(page)).toContainText("Damaged at 5:00: highlights after this aren't listed. Repair may recover some of them.");
  const above = await page.evaluate(() => {
    const w = document.querySelector('.detail-damage-warning');
    const t = document.querySelector('#detail-streaks-list');
    return !!(w.compareDocumentPosition(t) & Node.DOCUMENT_POSITION_FOLLOWING);
  });
  expect(above).toBe(true);
  await repairBtn(page).click();
  await expect.poll(() => page.evaluate(() => window.__repaired)).toEqual(['broken.dem']);
});

test('the note counts highlights a capture (Stop Trail + Post-roll) runs into the damage from', async ({ page }) => {
  await show(page, 'broken');
  await expect(note(page)).toHaveText('2 highlights end within 5 s of the damage: a capture runs that long past its last kill (Stop Trail + Post-roll) and can stop short. Repair first.');
  // Changing a setting on the Configuration tab redraws the pane: 0 + 2 s reaches only the last one.
  await page.fill('#config-record-stop-trail', '0');
  await expect(note(page)).toHaveText(/^1 highlight ends within 2 s of the damage/);
  await page.fill('#config-post-roll', '0');
  await expect(note(page)).toHaveCount(0);
});

test('a blank Post-roll counts as capture reads it, 1 s; a long decimal is rounded', async ({ page }) => {
  await page.fill('#config-record-stop-trail', '0.5');
  await page.fill('#config-post-roll', '');
  await show(page, 'broken');
  await expect(note(page)).toHaveText(/^1 highlight ends within 1\.5 s of the damage/);
  await page.fill('#config-post-roll', '1.2999999');
  await expect(note(page)).toHaveText(/^1 highlight ends within 1\.8 s of the damage/);
});

test('the count leaves out highlights the Player filter hides', async ({ page }) => {
  await show(page, 'hltv');
  await expect(note(page)).toHaveText(/^1 highlight ends within 5 s/);
  await page.selectOption('#detail-player-filter', 'Early');
  await expect(warning(page)).toBeVisible();
  await expect(note(page)).toHaveCount(0);
});

test('a damaged demo with no highlights still warns', async ({ page }) => {
  await show(page, 'empty');
  await expect(warning(page)).toContainText('Damaged at 0:20');
  await expect(page.locator('#detail-streaks-container')).toContainText('No highlights detected before the damage.');
});

test('damage Repair cannot fix does not tell the user to repair', async ({ page }) => {
  await show(page, 'empty');
  await expect(warning(page)).toContainText("Repair can't fix this damage.");
  await expect(warning(page)).not.toContainText('Repair may recover some of them');
  await expect(warning(page).locator('.damaged-repair-hint')).toBeHidden();
});

test('a demo cut off before its end says it plays up to the cut, offers Repair without promising it (#1983)', async ({ page }) => {
  await show(page, 'cut');
  await expect(warning(page)).toContainText("Damaged demo: cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console.");
  await expect(warning(page)).not.toContainText("can't play");
  await expect(warning(page)).not.toContainText('Repair may recover some of them');
  await expect(repairBtn(page)).toHaveAttribute('title', /^Damaged demo: cut off at 6:50\. It plays up to there\./);
  await repairBtn(page).click();
  await expect.poll(() => page.evaluate(() => window.__repaired)).toEqual(['cut.dem']);
});

test('an interrupted copy says its end is missing and a full copy can bring it back', async ({ page }) => {
  await show(page, 'shortcut');
  await expect(warning(page)).toContainText("cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console. The file is missing the end of the recording, so its last highlights may be missing. If you can still copy or download the full demo, add it to the queue again to bring them back. Repair can't bring back a missing end.");
  await expect(repairBtn(page)).toHaveAttribute('title', /The end of the recording is missing: Repair can't bring it back, but a full copy of the demo can\.$/);
  await show(page, 'cut');
  await expect(warning(page)).toContainText('cut off at 6:50');
  await expect(warning(page)).not.toContainText('missing');
});

test('a gap in a file that was also cut off later is a gap: Repair may recover some of them, and no cut-off words (#1983)', async ({ page }) => {
  await show(page, 'gapcut');
  await expect(warning(page)).toContainText("Damaged at 3:00: highlights after this aren't listed. Repair may recover some of them.");
  await expect(warning(page)).not.toContainText('cut off');
  await expect(repairBtn(page)).not.toHaveAttribute('title', /cut off/);
});

test("Repair first runs as the path's one repair job: the row and the pane show its bar and a click starts nothing (#1983)", async ({ page }) => {
  await page.evaluate(() => window.__rowHint('cut'));
  await show(page, 'cut');
  const row = page.locator('#row-host .damaged-repair-hint');
  await holdRepairs(page);
  const first = page.evaluate(() => window.__repairFirst('cut'));
  await expect(row.locator('.multimap-split-progress')).toHaveCount(1);
  await expect(warning(page).locator('.multimap-split-progress')).toHaveCount(1);
  expect(await row.locator('button:enabled:visible').count()).toBe(0);
  // A button that missed the running state is refused by the job guard.
  await page.evaluate(() => {
    const b = document.querySelector('#row-host .damaged-repair-btn');
    b.disabled = false; b.hidden = false; b.click();
  });
  expect(await page.evaluate(() => window.__repaired)).toEqual(['cut.dem']);
  await page.evaluate(() => window.__release());
  expect(await first).toEqual({ 'C:/demos/cut.dem': { path: 'C:/demos/cut_repaired.dem' } });
  await expect(row.locator('.multimap-split-progress')).toHaveCount(0);
});

test("Repair first while the row's repair runs waits on it: one repair, and its result (#1983)", async ({ page }) => {
  await page.evaluate(() => window.__rowHint('cut'));
  const row = page.locator('#row-host .damaged-repair-hint');
  await holdRepairs(page);
  await row.locator('.damaged-repair-btn').first().click();
  await expect(row.locator('.multimap-split-progress')).toHaveCount(1);
  const second = page.evaluate(() => window.__repairFirst('cut'));
  await page.evaluate(() => window.__release());
  expect(await second).toEqual({ 'C:/demos/cut.dem': { path: 'C:/demos/cut_repaired.dem' } });
  expect(await page.evaluate(() => window.__repaired)).toEqual(['cut.dem']);
});

test('a demo already repaired and split says so, not "Repair"', async ({ page }) => {
  await show(page, 'multi');
  await expect(warning(page)).toContainText('Its repair is already split next to it.');
  await expect(warning(page)).not.toContainText('Repair may recover some of them');
});

test('a group names the part by number and file, and repairs that one', async ({ page }) => {
  await show(page, 'half2');
  await expect(warning(page).locator('.detail-damage-line')).toHaveCount(1);
  await expect(warning(page)).toContainText("Part 2/2 (half2.dem) is damaged at 2:05: highlights after this aren't listed. Repair may recover some of them.");
  await repairBtn(page).click();
  await expect.poll(() => page.evaluate(() => window.__repaired)).toEqual(['half2.dem']);
});

test('a redraw during a repair keeps one bar and no enabled button, and a second click starts nothing', async ({ page }) => {
  await show(page, 'broken');
  await holdRepairs(page);
  await repairBtn(page).click();
  await expect(warning(page).locator('.multimap-split-progress')).toHaveCount(1);
  await show(page, 'broken'); // anything that redraws the pane
  await expect(warning(page).locator('.multimap-split-progress')).toHaveCount(1);
  expect(await warning(page).locator('button:enabled:visible').count()).toBe(0);
  // A button that missed the running state (disabled and hidden) cannot be
  // clicked by hand, so enable it and click from the page: the job guard alone
  // must refuse the second start.
  await page.evaluate(() => {
    const b = document.querySelector('.detail-damage-warning .damaged-repair-btn');
    b.disabled = false; b.hidden = false; b.click();
  });
  expect(await page.evaluate(() => window.__repaired)).toEqual(['broken.dem']);
  await page.evaluate(() => window.__release());
  await expect(warning(page).locator('.multimap-split-progress')).toHaveCount(0);
  await expect(repairBtn(page)).toBeEnabled();
});

test("the queue row's hint and the pane's share one running state, and Repair & Split refuses a second start", async ({ page }) => {
  await page.evaluate(() => window.__rowHint('multi'));
  // A demo with two maps that is not already split: use the pane's own hint for it.
  await page.evaluate(() => { window.__demos.multi.path = 'C:/demos/two.dem'; });
  await page.evaluate(() => window.__rowHint('multi'));
  await show(page, 'multi');
  const row = page.locator('#row-host .damaged-repair-hint').last();
  await expect(row.locator('button', { hasText: 'Repair & Split' })).toBeVisible();
  await holdRepairs(page);
  await row.locator('button', { hasText: 'Repair & Split' }).click();
  // The pane's hint (a different DOM node, same path) shows the bar too.
  await expect(page.locator('#detail-streaks-container .multimap-split-progress')).toHaveCount(1);
  await expect(row.locator('.multimap-split-progress')).toHaveCount(1);
  expect(await page.evaluate(() => window.__repaired)).toEqual(['multi.dem (split)']);
  await page.evaluate(() => window.__release());
  await expect(row.locator('.multimap-split-progress')).toHaveCount(0);
  await expect(page.locator('#detail-streaks-container .multimap-split-progress')).toHaveCount(0);
});

test('after a repair that found nothing to cut out, the pane stops offering Repair', async ({ page }) => {
  await show(page, 'broken');
  await expect(repairBtn(page)).toBeVisible();
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_repairable = () => ({ repairable: false, maps: ['dod_anzio'] });
  });
  // The repair's own verdict comes while its job runs: the handler waits on
  // __gate, which notes it then.
  await page.evaluate(async () => {
    const { noteRepairResult } = await import('/src/repair_status.js');
    window.__repaired = [];
    window.__gate = { then: (done) => { noteRepairResult('C:/demos/broken.dem', { verdict: 'not_damaged' }); done(); } };
  });
  await repairBtn(page).click();
  await expect(warning(page)).toContainText("Repair can't fix this damage.");
  await expect(warning(page).locator('.damaged-repair-hint')).toBeHidden();
});

test('in a narrow pane the line, the button and the note stay inside the box, above the list', async ({ page }) => {
  await page.evaluate(() => { document.querySelector('#detail-streaks-container').style.width = '320px'; });
  await show(page, 'half2');
  await show(page, 'broken');
  const fit = await page.evaluate(() => {
    const box = document.querySelector('.detail-damage-warning');
    const list = document.querySelector('#detail-streaks-list');
    const b = box.getBoundingClientRect();
    const inside = [...box.querySelectorAll('span, button, .detail-damage-afterroll')].every((el) => {
      const r = el.getBoundingClientRect();
      return r.left >= b.left - 1 && r.right <= b.right + 1;
    });
    return { inside, above: b.bottom <= list.getBoundingClientRect().top + 1 };
  });
  expect(fit).toEqual({ inside: true, above: true });
});

test('the clicked hint is always in its own job, even after many hints were built for the path', async ({ page }) => {
  await page.evaluate(() => window.__manyHints('broken', 9));
  await holdRepairs(page);
  const a = page.locator('#hint-a');
  const b = page.locator('#hint-b');
  await a.locator('.damaged-repair-btn').first().click();
  await expect(a.locator('.multimap-split-progress')).toHaveCount(1);
  await expect(b.locator('.multimap-split-progress')).toHaveCount(1);
  expect(await a.locator('button:enabled:visible').count()).toBe(0);
  expect(await page.evaluate(() => window.__repaired)).toEqual(['broken.dem']);
  await page.evaluate(() => window.__release());
  await expect(a.locator('.multimap-split-progress')).toHaveCount(0);
  await expect(a.locator('.damaged-repair-btn').first()).toBeEnabled();
});

test('typing in Post-roll rebuilds the pane only when it shows a damage warning', async ({ page }) => {
  await show(page, 'whole');
  await page.evaluate(() => { window.__listBefore = document.querySelector('#detail-streaks-list'); });
  await page.fill('#config-post-roll', '3');
  expect(await page.evaluate(() => window.__listBefore === document.querySelector('#detail-streaks-list'))).toBe(true);
  await show(page, 'broken');
  await page.evaluate(() => { window.__listBefore = document.querySelector('#detail-streaks-list'); });
  await page.fill('#config-post-roll', '1');
  expect(await page.evaluate(() => window.__listBefore === document.querySelector('#detail-streaks-list'))).toBe(false);
});

test('a pane redrawn mid-repair says Repairing, not "Repair may recover some of them"', async ({ page }) => {
  await show(page, 'broken');
  await holdRepairs(page);
  await repairBtn(page).click();
  await expect(warning(page)).toContainText('Repairing...');
  await show(page, 'broken');
  await expect(warning(page)).toContainText('Repairing...');
  await expect(warning(page)).not.toContainText('Repair may recover some of them');
  await expect(note(page)).not.toContainText('Repair first');
  await page.evaluate(() => window.__release());
  await expect(warning(page)).toContainText('Repair may recover some of them');
});

test('a repair handler that throws is logged, not left unhandled, and the buttons come back', async ({ page }) => {
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await show(page, 'broken');
  await page.evaluate(() => { window.__rejectRepair = true; });
  await repairBtn(page).click();
  await expect(repairBtn(page)).toBeEnabled();
  const logged = await page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'log_frontend_event').map((c) => c.args.message));
  expect(logged.some((l) => l.includes('Could not repair broken.dem') && l.includes('scan failed'))).toBe(true);
  expect(errors).toEqual([]);
});

test('after a repair that failed a check, the line says so in place of the offer (#1974)', async ({ page }) => {
  await show(page, 'broken');
  await expect(warning(page)).toContainText('Repair may recover some of them.');
  // What the queue's repair job notes for a refused repair (queue_repair.js).
  await page.evaluate(async () => {
    const { noteRepairResult } = await import('/src/repair_status.js');
    window.__gate = Promise.resolve().then(() => noteRepairResult('C:/demos/broken.dem', { verdict: 'refused', reasons: ['3 entity counts disagree'] }));
  });
  await repairBtn(page).click();
  await expect(warning(page)).toContainText("Repair couldn't fix it: the repaired copy failed a check (3 entity counts disagree), so nothing was saved.");
  await expect(warning(page)).not.toContainText('Repair may recover some of them');
  await expect(note(page)).not.toContainText('Repair first');
  // A redraw keeps it: the try is remembered for the path.
  await show(page, 'broken');
  await expect(warning(page)).toContainText("Repair couldn't fix it");
});

test('a repair of the demo that ends elsewhere changes the line in place, the list not redrawn', async ({ page }) => {
  await show(page, 'broken');
  await expect(warning(page)).toContainText('Repair may recover some of them.');
  // What the Analyzer, the game's notice and the Damaged Demos tab note, none
  // of which touches the pane, for another demo and then for this one.
  const noted = (path) => page.evaluate(async (p) => {
    const { noteRepairResult } = await import('/src/repair_status.js');
    window.__listBefore = document.querySelector('#detail-streaks-list');
    noteRepairResult(p, { verdict: 'refused', reasons: ['3 entity counts disagree'] });
  }, path);
  await noted('C:/demos/half2.dem');
  await expect(warning(page)).toContainText('Repair may recover some of them.');
  await noted('c:\\demos\\broken.dem');
  await expect(warning(page)).toContainText("Repair couldn't fix it: the repaired copy failed a check (3 entity counts disagree), so nothing was saved.");
  await expect(note(page)).not.toContainText('Repair first');
  expect(await page.evaluate(() => window.__listBefore === document.querySelector('#detail-streaks-list'))).toBe(true);
});

test('a Repair & Split of the demo that ends elsewhere takes both offers away in place, the list not redrawn', async ({ page }) => {
  await page.evaluate(() => {
    const h = window.__mockInvokeHandlers;
    window.__splitDone = false;
    h.demo_split_status = () => ({ split: window.__splitDone, files: [] });
    h.repair_demo_cmd = () => ({ verdict: 'repaired', written: 'C:/demos/multi_repaired.dem', holes: [{}], reasons: [] });
    h.split_demo_auto = () => new Promise((resolve) => {
      window.__endSplit = () => { window.__splitDone = true; resolve({ written: [], left_out: [], cancelled: false }); };
    });
  });
  await show(page, 'multi');
  const both = warning(page).locator('.damaged-repair-btn', { hasText: 'Repair & Split' });
  await expect(both).toBeVisible();
  // As the Analyzer and the Damaged Demos tab run it, neither of which
  // touches the pane; its list holds this path, spelled another way.
  await page.evaluate(async () => {
    const { repairThenSplit } = await import('/src/repair_split.js');
    window.__containerBefore = document.querySelector('.detail-damage-warning');
    window.__ran = repairThenSplit('c:\\demos\\multi.dem');
  });
  await expect(warning(page)).toContainText('Repair saved multi_repaired.dem next to it.');
  await expect(both).toBeVisible();
  await page.evaluate(async () => { window.__endSplit(); await window.__ran; });
  await expect(warning(page)).toContainText('Its repair is already split next to it.');
  await expect(warning(page).locator('.damaged-repair-hint')).toBeHidden();
  await expect(warning(page).locator('.detail-damage-line')).toHaveCount(1);
  expect(await page.evaluate(() => window.__containerBefore === document.querySelector('.detail-damage-warning'))).toBe(true);
});

test("the pane's own Repair & Split ends with the line saying it is split", async ({ page }) => {
  await page.evaluate(async () => {
    const { splitStatus } = await import('/src/split_status.js');
    window.__splitDone = false;
    window.__mockInvokeHandlers.demo_split_status = () => ({ split: window.__splitDone, files: [] });
    // The split ends, then the queue's job goes on (it scans the pieces).
    window.__splitEnds = () => { window.__splitDone = true; splitStatus.forget('C:/demos/multi.dem'); };
  });
  await show(page, 'multi');
  await holdRepairs(page);
  await warning(page).locator('.damaged-repair-btn', { hasText: 'Repair & Split' }).click();
  await expect(warning(page)).toContainText('Repairing...');
  await page.evaluate(() => window.__splitEnds());
  await expect(warning(page).locator('.multimap-split-progress')).toHaveCount(1);
  await page.evaluate(() => window.__release());
  await expect(warning(page)).toContainText('Its repair is already split next to it.');
  await expect(warning(page).locator('.damaged-repair-hint')).toBeHidden();
});

test("Add its repair in the warning puts the saved repair in the demo's place (#1735)", async ({ page }) => {
  await page.evaluate(async () => {
    const { createQueueRepair } = await import('/src/queue_repair.js');
    const { broken } = window.__demos;
    const repaired = { ...broken, name: 'broken_repaired.dem', path: 'C:/demos/broken_repaired.dem', damage: null };
    window.__mockInvokeHandlers.files_exist = ({ paths }) => paths.map((path) => path === repaired.path);
    window.__queue = [broken];
    const { rowHandlers } = createQueueRepair({
      getDemos: () => window.__queue,
      removeDemo: (gone) => { window.__queue = window.__queue.filter((d) => d !== gone); },
      scan: async (paths, opts) => {
        window.__queue.push(repaired);
        opts.onAdded(paths);
        return { ok: true, cancelled: false, added: paths };
      },
      getTakeIndex: () => ({}), refreshQueue: () => {}, renderQueue: () => {},
    });
    window.__handlers.addRepair = rowHandlers.addRepair;
  });
  await show(page, 'broken');
  await warning(page).getByRole('button', { name: 'Add its repair' }).click();
  await expect.poll(() => page.evaluate(() => window.__queue.map((d) => d.name))).toEqual(['broken_repaired.dem']);
});

test('until the repair check answers, the line says nothing of what Repair can do (#1974)', async ({ page }) => {
  await page.evaluate(() => {
    window.__answerCheck = null;
    window.__mockInvokeHandlers.demo_repairable = () => new Promise((resolve) => {
      window.__answerCheck = () => resolve({ repairable: true, maps: ['dod_anzio'] });
    });
    window.__demos.broken.path = 'C:/demos/slow.dem';
  });
  await show(page, 'broken');
  await expect(warning(page)).toContainText("Damaged at 5:00: highlights after this aren't listed.");
  await expect(warning(page)).not.toContainText('Repair may recover');
  await expect(note(page)).not.toContainText('Repair first');
  await expect.poll(() => page.evaluate(() => typeof window.__answerCheck)).toBe('function');
  await page.evaluate(() => window.__answerCheck());
  await expect(warning(page)).toContainText('Repair may recover some of them.');
  await expect(note(page)).toContainText('Repair first.');
});
