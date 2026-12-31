// The new look's Clips page (clips_page.js): the project's clips with what comes next
// for each, the one main button, and today's render list behind it. The real app shell,
// with a project open.
import { test, expect } from './fixtures.js';
import { bootClips, job, makeDemos, makeOlderTakes, makeProject, sendJobs, openMenu } from './new-clips-page-data.js';

const rows = (page) => page.locator('.clip-item');
const row = (page, name) => rows(page).filter({ hasText: name });
const tick = (page, name) => row(page, name).locator('.clip-tick');
// The one whose note is on its row only while it is closed.
const inTheWindow = (page) => row(page, '· 13:02');
const arrow = (clip) => clip.locator('.clip-arrow');
const openFilters = (page) => page.getByRole('button', { name: /^Filters/ }).click();
const pageMenu = (page) => page.getByRole('button', { name: 'More for clips and takes' });
const run = (page) => page.locator('.clips-run-btn');
const tickWords = (page) => page.locator('.clips-tick-words');
const tab = (page, name) => page.locator('.clips-tab').filter({ hasText: name });
const menuItem = (page, name) => page.locator('.context-menu-item').filter({ hasText: name });
const toast = (page, text) => page.locator('#toast-container').getByText(text);
const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);

test('lists the project\'s clips, each with its take and what comes next', async ({ page }) => {
  await bootClips(page);
  await expect(rows(page)).toHaveCount(8);
  await expect(page.locator('.clips-total')).toHaveText('7 clips · 1 skipped, but already captured');
  await expect(page.locator('.shell-sidebar .shell-item[data-page="clips"]')).toContainText('7');
  await expect(page.locator('.clips-tab')).toHaveText(['All7', 'Pending2', 'Captured4', 'Rendered1', 'Maybe1']);
  const opening = row(page, 'avalanche_opening_6k');
  await expect(opening.locator('.clip-kills')).toHaveText('Thompson ×4 · Grenade · Colt');
  await expect(opening.locator('.clip-status')).toHaveText('Rendered');
  // Its take and the time are in the day's tooltip.
  await expect(opening.locator('.clip-day')).toContainText('Dec 20');
  await expect(opening.locator('.clip-day')).toHaveAttribute('title', /take0001/);
  await expect(opening.locator('.clip-action')).toHaveText('Show in folder');
  await expect(opening.locator('.clip-text')).toContainText('m00cat · dod_avalanche · 14:12');
  await expect(opening.locator('.clip-name')).toHaveAttribute('title', '2026-09-28_scrim_avalanche.dem');
  const window_ = row(page, 'Through the window');
  await expect(window_.locator('.clip-action')).toHaveText('Render');
  await expect(row(page, 'stealth').locator('.clip-kills')).toHaveText('Spring ×5, kills 2–6 of 6');
  // Skipped, but its take is still there: greyed, and no batch can take it.
  const skipped = row(page, '· Skip');
  await expect(skipped.locator('.clip-row')).toHaveClass(/clip-dimmed/);
  await expect(skipped.locator('.clip-tick')).toBeDisabled();
});

test('the tabs, the search and the filters narrow the list, and Clear filters brings it back', async ({ page }) => {
  await bootClips(page);
  await tab(page, 'Captured').click();
  await expect(rows(page)).toHaveCount(5);
  await expect(page.locator('.clips-total')).toHaveText('4 shown of 7 clips · 1 skipped, but already captured');
  await page.locator('.clips-search').fill('bar anzio');
  await expect(rows(page)).toHaveCount(1);
  await expect(tab(page, 'All')).toHaveText('All1');
  await page.locator('.clips-search').fill('nothing like it');
  await expect(page.locator('.clips-empty p')).toHaveText('No clip matches the search and filters.');
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(page.locator('.clips-search')).toBeFocused();
  await tab(page, 'All').click();
  const panel = page.locator('.clips-filter-panel');
  await expect(panel).toBeHidden();
  await openFilters(page);
  await panel.getByLabel('Recorded by').selectOption({ label: 'Brain' });
  await expect(rows(page)).toHaveCount(3);
  await panel.getByRole('button', { name: 'Done' }).click();
  await expect(panel).toBeHidden();
  // What is on is said in words, and one press takes it off.
  await expect(page.getByRole('button', { name: 'Filters · 1' })).toBeFocused();
  await page.getByRole('button', { name: 'Remove filter Recorded by Brain' }).click();
  await expect(rows(page)).toHaveCount(8);
  await expect(page.locator('.clips-page .demos-filters-on')).toBeHidden();
  await openFilters(page);
  await panel.getByRole('combobox', { name: 'Demo' }).fill('kalt');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(rows(page)).toHaveCount(1);
  await panel.getByRole('button', { name: 'Clear filters' }).click();
  await page.locator('.clips-find').getByLabel('Sort').selectOption({ label: 'most kills' });
  await expect(rows(page).first()).toContainText('avalanche_opening_6k');
});

test('a tick here is the highlight\'s own, and the main button starts today\'s batch on them', async ({ page }) => {
  await bootClips(page);
  await expect(tickWords(page)).toHaveText('1 ticked');
  await expect(run(page)).toHaveText('Capture1');
  await expect(run(page)).toHaveAttribute('aria-disabled', 'false');
  await tick(page, 'dod_anzio').first().check();
  await tick(page, 'dod_anzio').nth(1).check();
  await expect(tickWords(page)).toHaveText('3 ticked');
  await expect(run(page)).toHaveText('Capture1 again3');
  await expect(run(page)).toHaveAttribute('title', /1 of the 3 ticked clips was captured already/);
  await expect(page.locator('.clips-room')).toContainText(/Needs [\d.]+ GB/);
  // A filter hides ticked clips; the batch still takes them.
  await tab(page, 'Rendered').click();
  await expect(tickWords(page)).toHaveText('3 ticked, 3 hidden');
  await tab(page, 'All').click();
  await page.evaluate(() => {
    window.__starts = 0;
    document.querySelector('#start-capture-btn').addEventListener('click', (e) => { window.__starts += 1; e.stopImmediatePropagation(); }, true);
  });
  await run(page).click();
  expect(await page.evaluate(() => window.__starts)).toBe(1);
  // Demos shows the same ticks.
  await openMenu(row(page, 'Garand'));
  await menuItem(page, 'Show in Demos').click();
  await expect(page.locator('.highlights-item').first()).toBeVisible();
});

test('a menu whose button was under a message opens with no scroll after the press, which would close it', async ({ page }) => {
  await bootClips(page);
  const more = row(page, 'Garand').locator('.clip-more');
  await more.scrollIntoViewIfNeeded();
  await more.evaluate((button) => {
    const { top, left, width, height } = button.getBoundingClientRect();
    const message = document.createElement('div');
    message.style.cssText = `position: fixed; z-index: 9999; top: ${top}px; left: ${left}px; width: ${width}px; height: ${height}px;`;
    document.body.append(message);
    setTimeout(() => message.remove(), 3000);
    window.__scrollsAfterPress = 0;
    document.addEventListener('pointerdown', () => {
      document.addEventListener('scroll', () => { window.__scrollsAfterPress += 1; }, true);
    }, { capture: true, once: true });
  });
  await openMenu(row(page, 'Garand'));
  await page.waitForTimeout(200);
  expect(await page.evaluate(() => window.__scrollsAfterPress)).toBe(0);
  await expect(menuItem(page, 'Show in Demos')).toBeVisible();
});

/** Picks `name` in the ⋯ menu of the clip that holds `text`. */
async function pick(page, text, name) {
  await openMenu(row(page, text));
  await menuItem(page, name).click();
}

/** The payload of the `n`th batch sent to the backend. */
async function sentBatch(page, n = 1) {
  await expect.poll(async () => (await calls(page, 'start_capture_batch')).length).toBe(n);
  return (await calls(page, 'start_capture_batch')).at(-1).payload;
}

/** The backend's word that the batch `payload` ended with a take for its first highlight. */
const endBatch = (page, payload) => page.evaluate((id) => {
  const block = { take_key: `${id}/take0001`, take_folder: `H:/captures/${id}/take0001`, source_streak_indices: [0], captured: true, renderable: true };
  window.__mockEmit('capture_takes_verified', { session_id: id, outcome: 'complete', total_count: 1, captured_count: 1, renderable_count: 1, capture_fps: 120, blocks: [block] });
  window.__mockEmit('capture_status', { running: false, status: 'Finished' });
}, payload.session_id);

test('Capture again takes one clip alone, whatever is ticked, and leaves the ticks', async ({ page }) => {
  await bootClips(page);
  await tick(page, 'Through the window').check();
  await expect(tickWords(page)).toHaveText('2 ticked');
  await pick(page, 'Through the window', 'Capture again');
  const payload = await sentBatch(page);
  expect(payload.streaks.map((s) => s.notes)).toEqual(['Through the window, then the flag']);
  expect(payload.one_alone).toBe(true);
  await expect(tickWords(page)).toHaveText('2 ticked');
  await expect(run(page)).toHaveAttribute('title', 'A capture batch is running. Its Stop buttons are over the list.');
  // No second one meanwhile.
  await openMenu(row(page, 'Garand'));
  await expect(menuItem(page, /^Capture$/)).toHaveAttribute('aria-disabled', 'true');
  await page.keyboard.press('Escape');
  await endBatch(page, payload);
  await expect(row(page, 'Through the window').locator('.clip-day')).toHaveAttribute('title', /take0001/);
  // Its tick is still the user's, as are the others, which the next batch takes.
  await expect(tickWords(page)).toHaveText('2 ticked');
  await expect(run(page)).toHaveAttribute('aria-disabled', 'false');
  await run(page).click();
  const next = await sentBatch(page, 2);
  expect([next.streaks.length, next.one_alone]).toEqual([2, false]);
  await endBatch(page, next);
  await expect(tickWords(page)).toHaveText('1 ticked');
});

test('after a Cancel, Capture again waits until the cancelled batch\'s takes are checked', async ({ page }) => {
  await bootClips(page);
  await run(page).click();
  const payload = await sentBatch(page);
  await page.evaluate(() => window.__mockEmit('capture_status', { running: true, status: 'Capturing' }));
  await page.getByRole('button', { name: 'Stop now' }).click();
  await openMenu(row(page, 'Through the window'));
  await expect(menuItem(page, 'Capture again')).toHaveAttribute('aria-disabled', 'true');
  await expect(menuItem(page, 'Capture again')).toHaveAttribute('title', /still ending/);
  await page.keyboard.press('Escape');
  await endBatch(page, payload);
  await expect(row(page, 'MP40 ×5').locator('.clip-status')).toContainText('Captured');
  await openMenu(row(page, 'Through the window'));
  await expect(menuItem(page, 'Capture again')).not.toHaveAttribute('aria-disabled', 'true');
});

test('a cancelled clip\'s take is its own, though the main button was pressed since', async ({ page }) => {
  await bootClips(page);
  await pick(page, 'Garand', /^Capture$/);
  const alone = await sentBatch(page);
  await page.evaluate(() => window.__mockEmit('capture_status', { running: true, status: 'Capturing' }));
  await page.getByRole('button', { name: 'Stop now' }).click();
  // A session is named by the second it started in.
  await page.waitForTimeout(1100);
  await run(page).click();
  const next = await sentBatch(page, 2);
  expect(next.session_id).not.toBe(alone.session_id);
  await endBatch(page, alone);
  await expect(row(page, 'Garand').locator('.clip-status')).toContainText('Captured');
  await expect(row(page, 'MP40 ×5').locator('.clip-status')).toContainText('Pending');
  await expect(tickWords(page)).toHaveText('1 ticked');
});

test('while Capture again is checked the menu says so, and a late answer about its room changes nothing', async ({ page }) => {
  await bootClips(page);
  await expect(page.locator('.clips-room')).toContainText(/Needs [\d.]+ GB/);
  const room = await page.locator('.clips-room').textContent();
  await page.evaluate(() => {
    // The demo check waits for its answer, as does each look at the room from then on.
    window.__late = [];
    window.__mockInvokeHandlers.changed_demos = () => new Promise((resolve) => {
      window.__changed = resolve;
      window.__mockInvokeHandlers.calculate_export_pool_space = () => new Promise((space) => { window.__late.push(() => space(512_000_000_000)); });
    });
  });
  await pick(page, 'Garand', /^Capture$/);
  await page.waitForFunction(() => window.__changed);
  await openMenu(row(page, 'Through the window'));
  await expect(menuItem(page, 'Capture again')).toHaveAttribute('title', 'Studio is checking the demos and settings first.');
  await page.keyboard.press('Escape');
  // The demo changed: asked about, and not scanned again, which ends the check.
  await page.evaluate(() => window.__changed(['D:/demos/2026-09-28_scrim_anzio.dem']));
  await page.locator('#themed-confirm-cancel-btn').click();
  await page.waitForFunction(() => window.__late.length >= 2);
  // The clip's own look at the room is answered last.
  await page.evaluate(() => window.__late.pop()());
  await expect(page.locator('.clips-room')).toHaveText(room);
  await page.evaluate(() => window.__late.forEach((answer) => answer()));
  await page.waitForTimeout(200);
  await expect(page.locator('.clips-room')).toHaveText(room);
});

test('a check that stops Capture again says why, and the ticks and their room are as before', async ({ page }) => {
  await bootClips(page);
  await tick(page, 'Through the window').check();
  await expect(page.locator('.clips-room')).toContainText(/Needs [\d.]+ GB/);
  const room = await page.locator('.clips-room').textContent();
  await page.evaluate(() => { document.querySelector('#hlae-path-input').value = ''; });
  await pick(page, 'Garand', /^Capture$/);
  await expect(toast(page, 'Set hl.exe and hlae.exe').first()).toBeVisible();
  await page.evaluate(() => { document.querySelector('#hlae-path-input').value = 'C:/HLAE/hlae.exe'; });
  await expect(page.locator('.clips-room')).toHaveText(room);
  // The clip's demo is gone.
  await page.evaluate(() => { window.__mockInvokeHandlers.locate_missing_demos = ({ demos }) => demos.map(({ path }) => ({ path, candidate: null })); });
  await pick(page, 'Garand', /^Capture$/);
  await expect(page.locator('#batch-status')).toContainText("this clip's demo is missing");
  await expect(tickWords(page)).toHaveText('2 ticked');
  expect(await calls(page, 'start_capture_batch')).toEqual([]);
});

test('Capture again with the game open asks, and then still takes the one clip', async ({ page }) => {
  await bootClips(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.check_engine_processes = () => true; });
  await pick(page, 'Garand', /^Capture$/);
  await page.locator('#process-modal-force-relaunch-btn').click();
  const payload = await sentBatch(page);
  expect([payload.streaks.length, payload.streaks[0].kill_count, payload.one_alone]).toEqual([1, 3, true]);
  await expect(tickWords(page)).toHaveText('1 ticked');
});

test('Capture again called off at the open game leaves the next batch to the ticks', async ({ page }) => {
  await bootClips(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.check_engine_processes = () => true; });
  await pick(page, 'Garand', /^Capture$/);
  await page.locator('#process-modal-cancel-btn').click();
  await run(page).click();
  await page.locator('#process-modal-force-relaunch-btn').click();
  const payload = await sentBatch(page);
  expect([payload.streaks.length, payload.streaks[0].kill_count, payload.one_alone]).toEqual([1, 5, false]);
  await endBatch(page, payload);
  await expect(tickWords(page)).toHaveText('None ticked');
});

test('a clip can be captured alone with nothing ticked, but not one marked Skip', async ({ page }) => {
  await bootClips(page);
  await page.getByRole('button', { name: 'Untick all' }).click();
  await openMenu(row(page, '· Skip'));
  await expect(menuItem(page, 'Capture again')).toHaveAttribute('aria-disabled', 'true');
  await page.keyboard.press('Escape');
  await openMenu(row(page, 'Garand'));
  await menuItem(page, /^Capture$/).click();
  await expect.poll(async () => (await calls(page, 'start_capture_batch')).length).toBe(1);
  expect((await calls(page, 'start_capture_batch'))[0].payload.streaks).toHaveLength(1);
  await expect(tickWords(page)).toHaveText('None ticked');
});

test('a finished video plays from the menu, and its button shows it in its folder', async ({ page }) => {
  await bootClips(page);
  const opening = row(page, 'avalanche_opening_6k');
  await openMenu(opening);
  await menuItem(page, 'Play').click();
  await expect.poll(() => calls(page, 'play_video')).toEqual([{ path: 'E:/clips/session_1/take0001.mov' }]);
  expect(await calls(page, 'reveal_in_explorer')).toEqual([]);
  await opening.locator('.clip-action').click();
  await expect.poll(() => calls(page, 'reveal_in_explorer')).toEqual([{ path: 'E:/clips/session_1/take0001.mov' }]);
});

test('nothing ticked: the button is greyed and says why, and Untick all can be undone', async ({ page }) => {
  await bootClips(page);
  await page.getByRole('button', { name: 'Untick all' }).click();
  await expect(tickWords(page)).toHaveText('None ticked');
  await expect(run(page)).toHaveAttribute('aria-disabled', 'true');
  await expect(run(page)).toHaveAttribute('title', 'Tick a clip first.');
  await toast(page, 'Undo').click();
  await expect(tickWords(page)).toHaveText('1 ticked');
});

test('the arrow at the tick box adds clips by status, and shift-click a run of them', async ({ page }) => {
  await bootClips(page);
  await page.getByRole('button', { name: 'Tick clips by status' }).click();
  await menuItem(page, 'Captured, not rendered').click();
  // Not the skipped one.
  await expect(tickWords(page)).toHaveText('5 ticked');
  await page.getByRole('button', { name: 'Untick all' }).click();
  await rows(page).nth(0).locator('.clip-tick').click();
  await rows(page).nth(3).locator('.clip-tick').click({ modifiers: ['Shift'] });
  await expect(tickWords(page)).toHaveText('4 ticked');
  await page.locator('.clips-tick-bar .clip-tick').check();
  await expect(tickWords(page)).toHaveText('7 ticked');
});

test('what the button does is today\'s setting, and Render renders the captured ones now', async ({ page }) => {
  await bootClips(page);
  const menu = page.getByRole('button', { name: 'What the button does' });
  await menu.click();
  await page.locator('.clips-run-choice').filter({ hasText: 'Capture and render' }).click();
  await expect(run(page)).toHaveText('Capture and render1');
  expect(await page.locator('#config-finish-clips').inputValue()).toBe('finish');
  await menu.click();
  await page.locator('.clips-run-choice').filter({ hasText: 'No game needed' }).click();
  // The one ticked isn't captured yet.
  await expect(run(page)).toHaveText('Render0');
  await expect(run(page)).toHaveAttribute('title', /captured and not rendered/);
  await tick(page, 'Through the window').check();
  await expect(run(page)).toHaveText('Render1');
  // The missing folder is asked for (new-clips-needs.spec.js).
  await page.evaluate(() => document.querySelector('#render-export-dir-list .list-editor-remove-btn').click());
  await tick(page, 'Through the window').uncheck();
  await tick(page, 'Through the window').check();
  await expect(run(page)).toHaveAttribute('title', /Studio asks for a folder for finished clips first\.$/);
});

test('a row\'s Render sends its own take and follows it to the video', async ({ page }) => {
  await bootClips(page);
  const clip = row(page, 'Through the window');
  await clip.locator('.clip-action').click();
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).map((c) => c.payload.render_directories)).toEqual([['H:/captures/session_1/take0003']]);
  await expect.poll(async () => (await calls(page, 'start_queued_render')).map((c) => c.handoff)).toEqual([true]);
  await sendJobs(page, [job(3, { status: 'Rendering', progress: 45 })]);
  await expect(clip.locator('.clip-status')).toContainText('Rendering, 45%');
  await clip.getByRole('button', { name: 'Cancel render' }).click();
  await expect.poll(() => calls(page, 'cancel_render_job')).toEqual([{ jobId: '3' }]);
  await sendJobs(page, [job(3, { status: 'Error', error_log: 'ffmpeg said no', has_no_sound: true })]);
  await expect(clip.locator('.clip-status')).toContainText('Render failed');
  await expect(clip.locator('.clip-problem')).toHaveText(['Render failed', 'no sound'], { ignoreCase: true });
  await openMenu(clip);
  await menuItem(page, 'Show render log').click();
  await expect(page.locator('#render-error-log-body')).toHaveText('ffmpeg said no');
});

test('with Separate HUD a clip turns Rendered with its picture\'s video, not the HUD\'s', async ({ page }) => {
  await bootClips(page);
  const clip = inTheWindow(page);
  const finished = (n, stream, clip_type) => page.evaluate(([started, of, type]) => window.__mockEmit('render_take_finished', {
    take_key: 'session_1/take0003', clip_type: type,
    render: { started_unix_ms: started, stream: of, codec: 'prores_422', fps: 120, output_path: `E:/clips/${type}.mov`, outcome: 'finished' },
  }), [Date.UTC(2026, 11, 21) + n, stream, clip_type]);
  await clip.locator('.clip-open').click();
  const videos = page.locator('.clip-takes-table').getByRole('button', { name: 'Show in folder' });
  await finished(1, 'hud:hudcolor', 'hud_only');
  await expect(videos).toHaveCount(1);
  await expect(clip.locator('.clip-status-word')).toHaveText('Captured');
  await expect(page.locator('.clip-takes-row:first-child')).toContainText('Not rendered');
  await expect(clip.locator('.clip-action')).toHaveText('Render');
  await finished(0, 'all', 'single');
  await expect(clip.locator('.clip-status-word')).toHaveText('Rendered');
  await expect(clip.locator('.clip-action')).toHaveText('Show in folder');
});

test('a render\'s news leaves the button under the pointer in place', async ({ page }) => {
  await bootClips(page, { jobs: [job(2, { status: 'Rendering', progress: 1 }), job(3)] });
  const rendering = rows(page).filter({ hasText: 'Rendering, 1%' });
  const buttons = [rendering.locator('.clip-action'), rendering.locator('.clip-more'), row(page, 'Through the window').locator('.clip-more')];
  const nodes = await Promise.all(buttons.map((one) => one.elementHandle()));
  await sendJobs(page, [job(2, { status: 'Rendering', progress: 60 }), job(3)]);
  await expect(page.getByText('Rendering, 60%')).toBeVisible();
  expect(await Promise.all(nodes.map((node) => node.evaluate((n) => n.isConnected)))).toEqual([true, true, true]);
});

test('after a scan, takes of other clips start only when asked for', async ({ page }) => {
  await bootClips(page, { jobs: [job(2), job(3)] });
  await page.evaluate(() => {
    window.__mockInvokeHandlers.get_render_jobs = () => [2, 3].map((n) => ({
      id: String(n), status: 'Queued', take_key: `session_1/take000${n}`, take_folder: `H:/captures/session_1/take000${n}`,
    }));
  });
  const clip = row(page, 'Through the window');
  // A scan put its take in the list, and nothing renders: it is there to render.
  await expect(clip.locator('.clip-status')).toHaveText('Captured');
  await expect(clip.locator('.clip-action')).toHaveText('Render');
  await tick(page, 'Through the window').check();
  await page.getByRole('button', { name: 'What the button does' }).click();
  const choice = page.locator('.clips-run-choice').filter({ hasText: 'No game needed' });
  await expect(choice.locator('.clips-run-count')).toHaveText('1');
  await choice.click();
  await run(page).click();
  const question = page.locator('#themed-confirm-modal');
  await expect(question).toContainText('The render list has 1 other take waiting to render.');
  expect(await calls(page, 'start_queued_render')).toEqual([]);
  await question.getByRole('button', { name: 'Only the one I picked' }).click();
  await expect.poll(() => calls(page, 'cancel_render_jobs')).toEqual([{ jobIds: ['2'] }]);
  await expect.poll(async () => (await calls(page, 'start_queued_render')).length).toBe(1);
});

/** Finishes batches with H.264, and ends one that captured Garand while an old take waits
 *  in the render list, whose rows are `window.__list` from here on. */
async function finishWaits(page) {
  await bootClips(page);
  await page.evaluate(() => {
    const pickValue = (id, value) => {
      const select = document.querySelector(id);
      select.value = value;
      select.dispatchEvent(new Event('change', { bubbles: true }));
    };
    pickValue('#config-finish-clips', 'finish');
    ['obs', 'video', 'frames'].forEach((mode) => pickValue(`#config-finish-codec-${mode}`, 'h264'));
    window.__list = [];
    window.__send = () => window.__mockEmit('render_jobs_snapshot', structuredClone(window.__list));
    window.__row = (id, folder, codec, name) => ({
      id, name, status: 'Queued', stream: 'all', take_folder: folder, take_key: folder.split('/').slice(-2).join('/'), codec_id: codec,
      settings_summary: codec, progress: 0, speed: '', output_path: '', history: [],
    });
    let next = 0;
    Object.assign(window.__mockInvokeHandlers, {
      render_ffmpeg_found: () => true,
      get_render_jobs: () => structuredClone(window.__list),
      remove_render_jobs: ({ jobIds }) => { window.__list = window.__list.filter((one) => !jobIds.includes(one.id)); window.__send(); },
      cancel_render_jobs: ({ jobIds }) => {
        window.__list.forEach((one) => { if (jobIds.includes(one.id)) one.status = 'Cancelled'; });
        window.__send();
      },
      queue_render_batch: ({ payload }) => {
        payload.render_directories.filter((folder) => !window.__list.some((one) => one.take_folder === folder)).forEach((folder) => {
          next += 1;
          window.__list.push(window.__row(`new${next}`, folder, payload.codec, payload.clip_names[folder.split('/').slice(-2).join('/')]));
        });
        window.__send();
        return { total: payload.render_directories.length, clears: 0, batches_ended: 0, cancels: 0 };
      },
      start_queued_render: () => {
        window.__list.forEach((one) => { if (one.status === 'Queued') one.status = 'Rendering'; });
        window.__send();
      },
    });
  });
  await pick(page, 'Garand', /^Capture$/);
  const payload = await sentBatch(page);
  const folder = `H:/captures/${payload.session_id}/take0001`;
  // The scan found the new take before its batch had ended.
  await page.evaluate((own) => {
    window.__list = [window.__row('old', 'H:/captures/old/take0001', 'prores_422', 'old'), window.__row('own', own, 'prores_422', 'raw_take_name')];
    window.__send();
  }, folder);
  await endBatch(page, payload);
  await expect(page.locator('#batch-status')).toContainText('waiting for the Clips page');
  return folder;
}

/** The backend is done with `folder`'s take and the batch, as it sends it. */
const renderAndEnd = (page, folder) => page.evaluate((own) => {
  const mine = window.__list.find((one) => one.take_folder === own);
  Object.assign(mine, { status: 'Finished', progress: 100, output_path: 'E:/clips/garand.mp4' });
  window.__send();
  window.__mockEmit('render_batch_finished', null);
}, folder);

/** The end messages said so far: a toast goes after a few seconds, its line in the log stays. */
const endMessages = async (page) => (await calls(page, 'log_frontend_event')).map((args) => JSON.stringify(args))
  .flatMap((line) => line.match(/clips? ready|Render batch completed/g) ?? []);

test('Render on a clip that waits for its batch to finish uses the finish codec and its name, and ends with one message', async ({ page }) => {
  const folder = await finishWaits(page);
  await row(page, 'Garand').locator('.clip-action').click();
  await page.locator('#themed-confirm-modal').getByRole('button', { name: 'Only the one I picked' }).click();
  await expect.poll(async () => (await calls(page, 'start_queued_render')).length).toBe(1);
  const own = await page.evaluate((mine) => window.__list.find((one) => one.take_folder === mine), folder);
  expect(own).toMatchObject({ status: 'Rendering', codec_id: 'h264' });
  expect(own.name).toBeTruthy();
  expect(own.name).not.toBe('raw_take_name');
  await renderAndEnd(page, folder);
  // The finish step looks again a moment later, and has only its line in the bar left to say.
  await expect(page.locator('#batch-status')).toHaveText('1 clip ready.');
  await expect.poll(() => endMessages(page)).toEqual(['Render batch completed']);
  expect(await calls(page, 'start_queued_render')).toHaveLength(1);
});

test('a finished batch ends with one message, though old takes were cancelled in the list', async ({ page }) => {
  const folder = await finishWaits(page);
  await page.evaluate(() => window.__mockInvokeHandlers.cancel_render_jobs({ jobIds: ['old'] }));
  await expect.poll(async () => (await calls(page, 'start_queued_render')).length).toBe(1);
  await renderAndEnd(page, folder);
  await expect(page.locator('#batch-status')).toHaveText('1 clip ready.');
  await expect.poll(() => endMessages(page)).toEqual(['clip ready']);
});

test('Undo after leaving the page puts the ticks back', async ({ page }) => {
  await bootClips(page);
  const open = (name) => page.locator(`.shell-sidebar .shell-item[data-page="${name}"]`).click();
  await tick(page, 'Garand').check();
  await page.getByRole('button', { name: 'Untick all' }).click();
  await open('demos');
  await toast(page, 'Undo').click();
  await open('clips');
  await expect(tick(page, 'Garand')).toBeChecked();
});

test('Use on both shows the merged note and takes its line away', async ({ page }) => {
  const demos = makeDemos();
  const [, anzio] = demos;
  const copy = { ...structuredClone(anzio), path: 'D:/copies/2026-09-28_scrim_anzio.dem', file_key: 'copy' };
  anzio.streaks[0].notes = 'mine';
  copy.streaks[0].notes = 'theirs';
  await bootClips(page, { project: makeProject([...demos, copy]) });
  await row(page, 'mine').locator('.clip-open').click();
  const details = page.locator('.clip-details');
  const note = details.locator('.streak-notes-input');
  await details.locator('.same-highlight-use-btn').click();
  await expect(note).toHaveValue(/mine[\s\S]*theirs/);
  await expect(details.locator('.same-highlight-use-btn')).toHaveCount(0);
  // Typing goes on in the merged note.
  await expect(note).toBeFocused();
  await toast(page, 'Undo').click();
  await expect(note).toHaveValue('mine');
  await expect(details.locator('.same-highlight-use-btn')).toHaveCount(1);
});

test('Use on both answers for the copy that is there now, after a rescan of its demo too', async ({ page }) => {
  const demos = makeDemos();
  const [, anzio] = demos;
  const copy = { ...structuredClone(anzio), path: 'D:/copies/2026-09-28_scrim_anzio.dem', file_key: 'copy' };
  anzio.streaks[0].notes = 'mine';
  copy.streaks[0].notes = 'theirs';
  await bootClips(page, { project: makeProject([...demos, copy]) });
  await row(page, 'mine').locator('.clip-open').click();
  const use = page.locator('.clip-details .same-highlight-use-btn');
  await expect(use).toHaveCount(1);
  // New highlights with the same answers, so the line says the same.
  const bare = { ...copy, file_key: 'scanned again', streaks: copy.streaks.map((s) => ({ ...s, notes: undefined, curation: undefined, status: undefined })) };
  await page.evaluate((demo) => {
    window.__mockInvokeHandlers.scan_directory = () => ({ demos: [demo], unchanged: 0, copies: [], cancelled: false });
    document.querySelector('#add-folder-btn').click();
  }, bare);
  await expect.poll(async () => (await calls(page, 'log_frontend_event')).some(({ message }) => /^\[scan\] finished .*: 1 demo read/.test(message))).toBe(true);
  await use.click();
  await expect(page.locator('.clip-details .streak-notes-input')).toHaveValue(/mine[\s\S]*theirs/);
  await expect(use).toHaveCount(0);
});

test('an open clip\'s tags are words, with what they mean in a tooltip', async ({ page }) => {
  await bootClips(page);
  await row(page, 'avalanche_opening_6k').locator('.clip-open').click();
  const tags = page.locator('.clip-details .highlight-tag');
  await expect(tags).toHaveText(['Grenade', 'Pistol']);
  for (const tag of await tags.all()) {
    await expect(tag).toHaveCSS('border-top-width', '0px');
    await expect(tag).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
    await expect(tag).toHaveAttribute('title', /./);
  }
});

test('an open clip stays while its note stops matching the search, and keeps the caret', async ({ page }) => {
  await bootClips(page);
  await page.locator('.clips-search').fill('window');
  await expect(rows(page)).toHaveCount(1);
  await rows(page).locator('.clip-open').click();
  const note = page.locator('.clip-details .streak-notes-input');
  await note.fill('Flag');
  // Its other words don't match either.
  await expect(tab(page, 'All')).toHaveText('All0');
  await expect(rows(page)).toHaveCount(1);
  await expect(note).toBeFocused();
  // The batch captured it meanwhile: the boxes are drawn again around the caret.
  await note.evaluate((box) => box.setSelectionRange(2, 2));
  await page.locator('.clip-details .streak-status-select').evaluate((box) => {
    box.value = 'Pending';
    box.dispatchEvent(new Event('change'));
  });
  await expect(rows(page).locator('.clip-status-word')).toContainText('Pending');
  await expect(note).toBeFocused();
  expect(await note.evaluate((box) => box.selectionStart)).toBe(2);
  // Another filter that leaves it out closes it.
  await page.locator('.clips-search').fill('avalanche');
  await expect(page.locator('.clip-details')).toHaveCount(0);
  await expect(rows(page)).toHaveCount(2);
  await page.locator('.clips-search').fill('Flag anzio');
  await expect(rows(page).locator('.clip-note')).toHaveText('Flag');
});

test('an open clip changes what Highlight Details does, and shows every take', async ({ page }) => {
  await bootClips(page);
  const clip = inTheWindow(page);
  await clip.locator('.clip-open').click();
  const details = page.locator('.clip-details');
  await expect(details.locator('.clip-takes-take')).toHaveCount(1);
  await details.locator('.streak-clip-name-input').fill('anzio_window');
  await details.locator('.streak-clip-name-input').press('Enter');
  const named = row(page, 'anzio_window');
  await expect(named.locator('.clip-name')).toHaveText('anzio_window');
  // A plain press right after typing one counts too.
  await details.locator('.streak-clip-name-input').fill('anzio_window_2');
  await arrow(named).click();
  await expect(details).toHaveCount(0);
  await expect(named.locator('.clip-name')).toHaveText('anzio_window_2');
  await arrow(named).click();
  await named.locator('.streak-status-select').focus();
  await named.locator('.streak-status-select').selectOption('Pending');
  await expect(named.locator('.clip-status-word')).toContainText('Pending');
  // The box it was changed in keeps the focus.
  await expect(named.locator('.streak-status-select')).toBeFocused();
  await named.locator('.kr-start-input').fill('2');
  await named.locator('.kr-start-input').press('Tab');
  await expect(named.locator('.clip-kills')).toHaveText('BAR ×3 · Colt, kills 2–5 of 5');
  // Tab goes on from there, though the change draws the details again.
  await expect(named.locator('.kr-end-input')).toBeFocused();
  await named.locator('.kr-end-input').fill('4');
  await named.locator('.kr-end-input').press('Shift+Tab');
  await expect(named.locator('.clip-kills')).toHaveText('BAR ×3, kills 2–4 of 5');
  await expect(named.locator('.kr-start-input')).toBeFocused();
  // Enter keeps the box, and typing goes on behind the number.
  await named.locator('.kr-start-input').fill('1');
  await named.locator('.kr-start-input').press('Enter');
  await expect(named.locator('.clip-kills')).toHaveText('BAR ×4, kills 1–4 of 5');
  await named.locator('.kr-start-input').pressSequentially('0');
  await expect(named.locator('.kr-start-input')).toHaveValue('10');
  // The whole range again: its reset goes, so the next box is the note's.
  await named.locator('.kr-start-input').fill('1');
  await named.locator('.kr-start-input').press('Tab');
  await expect(named.locator('.clip-kills')).toHaveText('BAR ×4, kills 1–4 of 5');
  await named.locator('.kr-end-input').fill('5');
  await named.locator('.kr-end-input').press('Tab');
  await expect(named.locator('.clip-kills')).toHaveText('BAR ×4 · Colt');
  await expect(named.locator('.streak-notes-input')).toBeFocused();
  // A press on a button right after typing still counts: a plain click, with nothing done before it.
  await named.locator('.kr-start-input').fill('2');
  await named.locator('.clip-more').click();
  await expect(named.locator('.clip-kills')).toHaveText('BAR ×3 · Colt, kills 2–5 of 5');
  await expect(menuItem(page, 'Show in Demos')).toBeVisible();
  await page.keyboard.press('Escape');
  // Skipped here, it stays until the page is left.
  await details.getByRole('button', { name: 'Skip', exact: true }).click();
  await expect(details.getByRole('button', { name: 'Skip', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(named.locator('.clip-row')).toHaveClass(/clip-dimmed/);
  await expect(named.locator('.clip-tick')).toBeDisabled();
  await named.locator('.clip-open').click();
  await expect(details).toHaveCount(0);
});

test('a clip says that its demo is missing, open or closed, as soon as the window finds it gone, and until it is back', async ({ page }) => {
  await bootClips(page);
  const clip = row(page, 'avalanche_opening_6k');
  const other = row(page, 'dod_anzio').first();
  await arrow(clip).click();
  const words = clip.locator('.highlights-clip-line .clip-problem');
  await expect(words).toBeHidden();
  // The window gets the focus back; two looks right after each other are one.
  const lookUntil = (there, check) => expect(async () => {
    await page.evaluate((found) => {
      window.__mockInvokeHandlers.files_exist = ({ paths }) => paths.map((path) => found || !path.includes('avalanche'));
      window.__mockInvokeHandlers.locate_missing_demos = ({ demos }) => demos.map(({ path }) => ({ path, candidate: null }));
      window.dispatchEvent(new Event('focus'));
    }, there);
    await check({ timeout: 500 });
  }).toPass({ timeout: 10_000 });
  await lookUntil(false, (soon) => expect(words).toBeVisible(soon));
  await expect(words).toHaveText('Demo missing');
  await expect(clip.locator('.clip-row')).toContainText('Demo missing');
  await expect(other.locator('.clip-row')).not.toContainText('Demo missing');
  await lookUntil(true, (soon) => expect(words).toBeHidden(soon));
  await expect(clip.locator('.clip-row')).not.toContainText('Demo missing');
});

test('a captured clip whose kills are changed says so on its row and beside its status, until they are put back', async ({ page }) => {
  const demos = makeDemos();
  demos[1].streaks[0].capturedRange = { start: 0, end: 4 };
  await bootClips(page, { project: makeProject(demos) });
  const clip = inTheWindow(page);
  await arrow(clip).click();
  const inRow = clip.locator('.clip-row').getByText('changed since');
  const byStatus = clip.locator('.clip-status-field').getByText('changed since');
  await expect(clip.locator('.clip-status-word')).toHaveText('Captured');
  await expect(inRow).toHaveCount(0);
  const last = clip.getByRole('spinbutton', { name: 'Last kill' });
  await last.fill('4');
  await last.press('Tab');
  await expect(inRow).toBeVisible();
  await expect(byStatus).toBeVisible();
  await clip.getByRole('button', { name: /reset/i }).click();
  await expect(inRow).toHaveCount(0);
  await expect(byStatus).toHaveCount(0);
});

test('typing a note keeps the caret, and the row says it once it is closed', async ({ page }) => {
  await bootClips(page);
  const clip = row(page, 'avalanche_opening_6k');
  await clip.locator('.clip-open').click();
  const note = page.locator('.clip-details .streak-notes-input');
  await note.pressSequentially('good ', { delay: 60 });
  await page.waitForTimeout(500);
  await note.pressSequentially('one');
  await expect(note).toBeFocused();
  await expect(note).toHaveValue('good one');
  await expect(clip.locator('.clip-note')).toHaveCount(0);
  await arrow(clip).click();
  await expect(clip.locator('.clip-note')).toHaveText('good one');
  // A press on it opens the clip with its box ready to type in.
  await clip.locator('.clip-note').click();
  await expect(note).toBeFocused();
});

/** The line the other takes of the open clip fold into. */
const foldedLine = (page) => page.locator('.clip-takes-toggle');

test('an open clip shows its newest take, and the others in one line that opens', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootClips(page, {
    project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_0/take0001', 'E:/clips/anzio_5k_lost.mov'],
  });
  const clip = inTheWindow(page);
  await expect(clip.locator('.clip-status-word')).toHaveText('Captured');
  // Nothing is measured for a clip that isn't open.
  expect(await calls(page, 'take_folder_sizes')).toEqual([]);
  await clip.locator('.clip-open').click();
  const table = page.getByRole('table', { name: 'Takes and renders' });
  const takes = table.locator('.clip-takes-take');
  const names = takes.locator('.clip-takes-row:first-child > .clip-takes-name');
  await expect(names.filter({ visible: true })).toHaveText(['take0003']);
  // The one that is on the disk still, of the two.
  await expect(foldedLine(page)).toHaveText('2 older takes, 7.5 GB');
  expect(await calls(page, 'take_folder_sizes')).toEqual([{ takeFolders: ['H:/captures/session_0/take0007'] }]);
  await foldedLine(page).click();
  await expect(foldedLine(page)).toHaveAttribute('aria-expanded', 'true');
  await expect(names.filter({ visible: true })).toHaveText(['take0003', 'take0007', 'take0001']);
  await expect(takes.locator('.clip-takes-row:first-child > td:nth-child(4)')).toHaveText(['Not rendered', 'Rendered', 'Moved or deleted']);
  const videos = takes.nth(1).locator('.clip-takes-video');
  await expect(videos.locator('.clip-takes-name')).toHaveText(['anzio_5k_v2.mov', 'anzio_5k_lost.mov']);
  await expect(videos.nth(0)).toContainText('ProRes 422, 120 fps');
  await expect(videos.nth(0)).toContainText('1.42 GB');
  await expect(videos.nth(1)).toContainText('Moved or deleted');
  // A way to what is there, and none to what isn't.
  await expect(table.getByRole('button', { name: 'Show in folder' })).toHaveCount(1);
  await expect(table.getByRole('button', { name: 'Open take folder' })).toHaveCount(2);
  await expect(takes.nth(1).locator('.clip-takes-made')).toHaveText('OBS, 1920×1080, 120 fps');
  await expect(takes.nth(0).locator('.clip-takes-made')).toHaveText('OBS, 120 fps');
  // Everything fits, buttons and all.
  expect(await table.evaluate((node) => [node, ...node.querySelectorAll('th, td, button')].filter((one) => one.scrollWidth > one.clientWidth + 1).length)).toBe(0);
});

test('Delete on the older takes\' line asks, and leaves the newest take', async ({ page }) => {
  await bootClips(page, { project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_0/take0001'] });
  await inTheWindow(page).locator('.clip-open').click();
  const remove = page.locator('.clip-takes-folded').getByRole('button', { name: 'Delete…' });
  // Studio deletes only what the render list has.
  await expect(remove).toHaveAttribute('aria-disabled', 'true');
  await expect(remove).toHaveAttribute('title', /Scan for Takes first/);
  const older = (more) => job(7, { take_key: 'session_0/take0007', take_folder: 'H:/captures/session_0/take0007', ...more });
  await sendJobs(page, [job(3), older({ status: 'Rendering' })]);
  await expect(remove).toHaveAttribute('title', 'This take is rendering.');
  await sendJobs(page, [job(3), older({ status: 'Finished' })]);
  await expect(remove).toHaveAttribute('aria-disabled', 'false');
  await page.evaluate(() => {
    const sized = ({ takeFolders }) => takeFolders.map((f) => ({ take_folder: f, take_key: 'k', size_bytes: 1024 }));
    Object.assign(window.__mockInvokeHandlers, { measure_take_folders: sized, delete_take_folders: (args) => ({ deleted: sized(args), failed: [] }) });
  });
  await remove.click();
  const question = page.locator('#themed-confirm-modal');
  await expect(question).toContainText('H:/captures/session_0/take0007');
  await question.getByRole('button', { name: 'Recycle Bin' }).click();
  await expect.poll(() => calls(page, 'delete_take_folders')).toEqual([{ takeFolders: ['H:/captures/session_0/take0007'] }]);
  // The rows go first, and the folder is there until Studio says the take is deleted.
  await sendJobs(page, [job(3)]);
  await expect(foldedLine(page)).toHaveText('2 older takes, 7.5 GB');
  await page.evaluate(() => {
    window.__mockInvokeHandlers.take_capture_states = ({ takeFolders }) => takeFolders.map((folder) => ({ exists: folder.includes('session_1'), renders: [] }));
    window.__mockEmit('takes_deleted', [{ take_folder: 'H:/captures/session_0/take0007', take_key: 'session_0/take0007', rendered: true }]);
  });
  await expect(foldedLine(page)).toHaveText('2 older takes, all moved or deleted');
  await expect(remove).toBeHidden();
});

test('a clip whose newest take is gone shows the newest one that is there', async ({ page }) => {
  await bootClips(page, { project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_1/take0003', 'H:/captures/session_0/take0001'] });
  await inTheWindow(page).locator('.clip-open').click();
  await expect(foldedLine(page)).toHaveText('2 other takes, all moved or deleted');
  await expect(page.locator('.clip-takes-take').first().locator('.clip-takes-name').first()).toHaveText('take0007');
  await expect(page.locator('.clip-takes-folded').getByRole('button', { name: 'Delete…' })).toBeHidden();
});

test('Delete on the older takes\' line says which of them stays while the render list has not all', async ({ page }) => {
  await bootClips(page, { project: makeProject(makeDemos(), makeOlderTakes()) });
  await inTheWindow(page).locator('.clip-open').click();
  await expect(foldedLine(page)).toHaveText('2 older takes, 15 GB');
  await page.evaluate(() => {
    window.__mockInvokeHandlers.measure_take_folders = ({ takeFolders }) => takeFolders.map((f) => ({ take_folder: f, take_key: 'k', size_bytes: 1024 }));
  });
  const remove = page.locator('.clip-takes-folded').getByRole('button', { name: 'Delete…' });
  const question = page.locator('#themed-confirm-modal');
  const older = (n) => job(n, { status: 'Finished', take_key: `session_0/take000${n}`, take_folder: `H:/captures/session_0/take000${n}` });
  // As after a render of one of them, with no scan.
  await sendJobs(page, [older(7)]);
  await remove.click();
  await expect(question).toContainText('H:/captures/session_0/take0007');
  await expect(question).toContainText("1 more take on the disk stays, as it isn't in the render list.");
  await question.locator('#themed-confirm-cancel-btn').click();
  await sendJobs(page, [older(7), older(1)]);
  await remove.click();
  await expect(question).toContainText('H:/captures/session_0/take0001');
  await expect(question).not.toContainText('more take');
});

test('a clip looks for its takes again each time it is opened', async ({ page }) => {
  await bootClips(page, { project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_0/take0001'] });
  const clip = inTheWindow(page);
  const first = page.locator('.clip-takes-take').first().locator('.clip-takes-name').first();
  await arrow(clip).click();
  await expect(first).toHaveText('take0003');
  await arrow(clip).click();
  await expect(page.locator('.clip-details')).toHaveCount(0);
  // Moved in Explorer meanwhile, which nothing tells Studio.
  await page.evaluate(() => {
    window.__mockInvokeHandlers.take_capture_states = ({ takeFolders }) => takeFolders.map((folder) => ({ exists: folder.endsWith('take0007'), renders: [] }));
  });
  await arrow(clip).click();
  await expect(first).toHaveText('take0007');
  await expect(foldedLine(page)).toHaveText('2 other takes, all moved or deleted');
});

test('a clip that a filter took away while it was open looks for its takes again when Demos opens it', async ({ page }) => {
  await bootClips(page, { project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_0/take0001'] });
  const clip = inTheWindow(page);
  const first = page.locator('.clip-takes-take').first().locator('.clip-takes-name').first();
  const toPage = (name) => page.locator(`.shell-item[data-page="${name}"]`).click();
  // Its demo is the open one on Demos from here on.
  await arrow(clip).click();
  await clip.getByRole('button', { name: 'Show in Demos' }).click();
  await toPage('clips');
  await arrow(clip).click();
  await expect(first).toHaveText('take0003');
  await page.locator('.clips-search').fill('avalanche_opening');
  await expect(rows(page)).toHaveCount(1);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.take_capture_states = ({ takeFolders }) => takeFolders.map((folder) => ({ exists: folder.endsWith('take0007'), renders: [] }));
  });
  await toPage('demos');
  const line = page.locator('#detail-streaks-list .highlights-item').filter({ hasText: '13:02' });
  await line.locator('.highlights-arrow').click();
  await line.getByRole('button', { name: 'Open in Clips' }).click();
  await expect(page.locator('.clip-is-open')).toBeVisible();
  await expect(first).toHaveText('take0007');
});

test('each take has its own Render, which says what it does', async ({ page }) => {
  await bootClips(page, { project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_0/take0001'] });
  const clip = inTheWindow(page);
  await expect(clip.locator('.clip-action')).toHaveAttribute('title', /newest take, take0003/);
  await clip.locator('.clip-open').click();
  await foldedLine(page).click();
  const takes = page.locator('.clip-takes-take');
  const press = takes.locator('.clip-takes-row:first-child .clips-control');
  await expect(press.nth(0)).toHaveText('Render');
  await expect(press.nth(1)).toHaveText('Render again');
  await expect(press.nth(1)).toHaveAttribute('title', 'Makes a new video beside any old one.');
  await expect(press.nth(2)).toBeHidden();
  await press.nth(1).click();
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).map((c) => c.payload.render_directories)).toEqual([['H:/captures/session_0/take0007']]);
  await expect(press.nth(1)).toBeFocused();
  // Its progress is written where it stands, and it can be stopped there.
  const older = (more) => job(7, { take_key: 'session_0/take0007', take_folder: 'H:/captures/session_0/take0007', ...more });
  await sendJobs(page, [older({ status: 'Rendering', progress: 30 })]);
  const status = takes.nth(1).locator('.clip-takes-row:first-child > td:nth-child(4)');
  await expect(status).toHaveText('Rendering, 30%');
  await expect(takes.nth(0)).toContainText('Not rendered');
  await expect(press.nth(1)).toHaveText('Cancel render');
  await press.nth(1).click();
  await expect.poll(async () => (await calls(page, 'cancel_render_job')).length).toBe(1);
  // Deleted while the clip is open, it has none any more. The focus stays with the take.
  await page.evaluate(() => { window.__mockInvokeHandlers.take_capture_states = ({ takeFolders }) => takeFolders.map((folder) => ({ exists: !/take000[17]$/.test(folder), renders: [] })); });
  await sendJobs(page, []);
  await expect(status).toHaveText('Moved or deleted');
  await expect(press.nth(1)).toBeHidden();
  await expect(takes.nth(1).locator('.clip-takes-made')).toBeFocused();
});

test('an open clip captures again from beside its takes, with the settings it says', async ({ page }) => {
  await bootClips(page);
  await inTheWindow(page).locator('.clip-open').click();
  const beside = page.locator('.clip-takes-capture');
  await expect(beside.locator('.clip-takes-with')).toHaveText(/^\d+×\d+ .*at \d+ fps$/);
  const again = beside.getByRole('button', { name: 'Capture again' });
  await again.click();
  const payload = await sentBatch(page);
  expect(payload.one_alone).toBe(true);
  await page.evaluate(() => window.__mockEmit('capture_status', { running: true, status: 'Capturing' }));
  await expect(again).toHaveAttribute('aria-disabled', 'true');
  await expect(again).toHaveAttribute('title', /batch is running/);
  await endBatch(page, payload);
  await expect(page.locator('.clip-takes-take')).toHaveCount(2);
  await expect(again).toHaveAttribute('aria-disabled', 'false');
  await beside.getByRole('button', { name: 'Change' }).click();
  await expect(page.locator('.settings-page')).toBeVisible();
});

test('what a take was captured with shows on its row, and under it with a press or a key', async ({ page }) => {
  await bootClips(page);
  await inTheWindow(page).locator('.clip-open').click();
  const take = page.locator('.clip-takes-take');
  await expect(take.locator('.clip-takes-row').first()).toHaveAttribute('title', /^Captured with: settings not saved/);
  const made = take.getByRole('button', { name: 'OBS, 120 fps' });
  const settings = take.locator('.clip-takes-settings');
  await expect(settings).toBeHidden();
  await made.click();
  await expect(settings).toContainText('Captured with: settings not saved');
  await expect(made).toHaveAttribute('aria-expanded', 'true');
  await page.keyboard.press('Enter');
  await expect(settings).toBeHidden();
});

test('a render that runs says so in the open clip\'s takes, and one that was cut off says that', async ({ page }) => {
  await bootClips(page);
  const started = (at) => ({ started_unix_ms: at, stream: 'all', codec: 'prores_422', fps: 120, outcome: 'started', output_path: '' });
  await page.evaluate((renders) => {
    window.__mockInvokeHandlers.take_capture_states = ({ takeFolders }) => takeFolders.map(() => ({ exists: true, renders }));
  }, [started(1_700_000_000_000), started(1_700_000_100_000)]);
  await sendJobs(page, [job(3, { status: 'Rendering', progress: 5, current_attempt: 1_700_000_100_000 })]);
  await inTheWindow(page).locator('.clip-open').click();
  const states = page.locator('.clip-takes-video > td:nth-child(4)');
  await expect(states).toHaveText(['Rendering…', 'Interrupted']);
  // Its end draws the takes again.
  await sendJobs(page, [job(3, { status: 'Cancelled' })]);
  await expect(states).toHaveText(['Interrupted', 'Interrupted']);
});

test('a finished render shows in the open clip\'s takes, and leaves the focus on its button', async ({ page }) => {
  await bootClips(page);
  await row(page, 'avalanche_opening_6k').locator('.clip-open').click();
  const videos = page.locator('.clip-takes-table').getByRole('button', { name: 'Show in folder' });
  await expect(videos).toHaveCount(1);
  await videos.focus();
  await page.evaluate(() => window.__mockEmit('render_take_finished', {
    take_key: 'session_1/take0001',
    render: { started_unix_ms: Date.UTC(2026, 11, 21), stream: 'all', codec: 'prores_422', fps: 120, output_path: 'E:/clips/opening_again.mov', outcome: 'finished' },
  }));
  await expect(videos).toHaveCount(2);
  // The new one is over it.
  await expect(videos.nth(1)).toBeFocused();
});

test('the caret stays when the clip moves in the list', async ({ page }) => {
  await bootClips(page);
  await page.locator('.clips-find').getByLabel('Sort').selectOption({ label: 'status' });
  const clip = inTheWindow(page);
  await clip.locator('.clip-open').click();
  const note = page.locator('.clip-details .streak-notes-input');
  await note.click();
  await note.evaluate((box) => box.setSelectionRange(3, 3));
  // Pending sorts first, so its row goes to the top.
  await page.locator('.clip-details .streak-status-select').evaluate((box) => {
    box.value = 'Pending';
    box.dispatchEvent(new Event('change'));
  });
  await expect(rows(page).first()).toContainText('· 13:02');
  await expect(note).toBeFocused();
  expect(await note.evaluate((box) => box.selectionStart)).toBe(3);
});

test('while a Start is on its way, what waits is taken care of', async ({ page }) => {
  await bootClips(page, { jobs: [job(2), job(3)] });
  const clip = row(page, 'Through the window');
  await expect(clip.locator('.clip-action')).toHaveText('Render');
  await page.evaluate(() => {
    window.__mockInvokeHandlers.start_queued_render = () => new Promise(() => {});
    window.__mockInvokeHandlers.get_render_jobs = () => [2, 3].map((n) => ({ id: String(n), status: 'Queued', take_key: `session_1/take000${n}`, take_folder: `t${n}` }));
    // Render While Capturing's, for a clip of a batch.
    window.__mockEmit('capture_clip_ready', { take_folder: 'H:/captures/session_1/take0003', capture_fps: 120, capture_mode: 'obs' });
  });
  await expect(clip.locator('.clip-status')).toContainText('Waiting to render');
  await expect(clip.locator('.clip-action')).toHaveText('Cancel render');
});

test('a row a search hid comes back as it was, with what changed meanwhile', async ({ page }) => {
  await bootClips(page);
  const clip = inTheWindow(page);
  const search = page.locator('.clips-search');
  await clip.evaluate((node) => { node.dataset.before = 'yes'; });
  await clip.locator('.clip-open').click();
  await search.fill('avalanche_opening');
  await expect(rows(page)).toHaveCount(1);
  await page.evaluate(() => window.__mockEmit('render_take_finished', {
    take_key: 'session_1/take0003', clip_type: 'single',
    render: { started_unix_ms: Date.UTC(2026, 11, 21), stream: 'all', codec: 'prores_422', fps: 120, output_path: 'E:/clips/window.mov', outcome: 'finished' },
  }));
  await search.fill('');
  await expect(clip).toHaveAttribute('data-before', 'yes');
  await expect(clip.locator('.clip-status-word')).toHaveText('Rendered');
  await expect(clip.locator('.clip-action')).toHaveText('Show in folder');
});

test('the arrow keys stay on the page, and do not open another demo behind it', async ({ page }) => {
  await bootClips(page);
  const selected = () => page.evaluate(() => [...document.querySelectorAll('#master-demo-table-body tr')].findIndex((tr) => tr.classList.contains('table-row-selected')));
  const before = await selected();
  await page.keyboard.press('ArrowDown');
  await arrow(row(page, 'Through the window')).press('ArrowDown');
  expect(await selected()).toBe(before);
});

test('Delete takes asks first, for the ticked clips the render list has', async ({ page }) => {
  await bootClips(page);
  const remove = page.getByRole('button', { name: 'Delete takes…' });
  await expect(remove).toBeDisabled();
  await tick(page, 'Through the window').check();
  await expect(remove).toHaveAttribute('title', /Scan for Takes first/);
  await sendJobs(page, [job(3), job(2)]);
  await expect(remove).toBeEnabled();
  await page.evaluate(() => {
    window.__mockInvokeHandlers.measure_take_folders = ({ takeFolders }) => takeFolders.map((f) => ({ take_folder: f, take_key: 'k', size_bytes: 1024 }));
  });
  await remove.click();
  await expect(page.locator('#themed-confirm-modal')).toContainText('This take has no finished video.');
  // The one ticked clip's take, not the other one listed.
  expect(await calls(page, 'measure_take_folders')).toEqual([{ takeFolders: ['H:/captures/session_1/take0003'] }]);
});

test('the render list is in the ⋯, whole, with Scan for Takes under it', async ({ page }) => {
  await bootClips(page, { jobs: [job(2), job(3)] });
  await expect(page.locator('#render-jobs-wrap')).toBeHidden();
  await expect(page.locator('#scan-render-btn')).toBeHidden();
  await pageMenu(page).click();
  await menuItem(page, 'Render list · 2').click();
  await expect(page.locator('#scan-render-btn')).toBeVisible();
  await expect(page.locator('#render-jobs-tbody tr[data-job-id]')).toHaveCount(2);
  await expect(page.locator('#start-render-btn')).toBeVisible();
  await expect(page.locator('.clips-table')).toBeHidden();
  // The list's bigger picture of a take shows here too.
  await page.locator('#take-preview-hover').evaluate((box) => { box.hidden = false; });
  await expect(page.locator('#take-preview-hover')).toBeVisible();
  await page.locator('#take-preview-hover').evaluate((box) => { box.hidden = true; });
  await expect(page.locator('#take-preview-hover')).toBeHidden();
  await page.getByRole('button', { name: 'Back to the clips' }).click();
  await expect(pageMenu(page)).toBeFocused();
  await expect(page.locator('.clips-table')).toBeVisible();
});

test('Export and ⋯ press today\'s buttons', async ({ page }) => {
  await bootClips(page);
  await page.getByRole('button', { name: 'Export', exact: true }).click();
  await expect(page.locator('.context-menu-heading')).toHaveText(['Into VEGAS', 'After files moved', 'Other']);
  await expect(page.locator('.context-menu-item')).toHaveText([
    'Export Project to VEGAS…', 'Export VEGAS EDL…', 'Add Scripts to VEGAS', 'Export VEGAS Relink List…', 'From a Project Backup…', 'Combine Clips…', 'Export Marker List…',
  ]);
  await page.keyboard.press('Escape');
  await pageMenu(page).click();
  await expect(page.locator('.context-menu-item')).toHaveText(['Render list', 'Scan for Takes', 'Find Moved Videos', 'Tidy Take Folders…']);
});

test('a click anywhere on a clip opens it, but not one on what does something else', async ({ page }) => {
  await bootClips(page);
  const clip = row(page, 'avalanche_opening_6k');
  const details = page.locator('.clip-details');
  await expect(arrow(clip)).toHaveAttribute('aria-expanded', 'false');
  for (const part of ['.clip-kills', '.clip-status', '.clip-day', '.clip-badge']) {
    await clip.locator(part).click();
    await expect(details).toHaveCount(1);
    await expect(arrow(clip)).toHaveAttribute('aria-expanded', 'true');
    await clip.locator(part).click();
    await expect(details).toHaveCount(0);
  }
  // So does the room between its words.
  const { height } = await clip.locator('.clip-row').boundingBox();
  await clip.locator('.clip-row').click({ position: { x: 4, y: height / 2 } });
  await expect(details).toHaveCount(1);
  await arrow(clip).click();
  await expect(details).toHaveCount(0);
  await clip.locator('.clip-tick').click();
  await clip.locator('.clip-action').click();
  await clip.locator('.clip-row').click({ button: 'right' });
  await expect(menuItem(page, 'Show in Demos')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(details).toHaveCount(0);
  await expect(clip.locator('.clip-row')).toHaveCSS('cursor', 'pointer');
});

test('dragging over a clip\'s words selects them and does not open it', async ({ page }) => {
  await bootClips(page);
  const name = await row(page, 'avalanche_opening_6k').locator('.clip-name').boundingBox();
  await page.mouse.move(name.x + 2, name.y + name.height / 2);
  await page.mouse.down();
  await page.mouse.move(name.x + 70, name.y + name.height / 2, { steps: 5 });
  await page.mouse.up();
  expect(await page.evaluate(() => String(window.getSelection()))).toMatch(/\w/);
  await expect(page.locator('.clip-details')).toHaveCount(0);
});

test('the keyboard opens a clip from its arrow, which is its one button for it', async ({ page }) => {
  await bootClips(page);
  const clip = row(page, 'avalanche_opening_6k');
  await arrow(clip).focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('.clip-details')).toHaveCount(1);
  await expect(arrow(clip)).toBeFocused();
  await expect(clip.locator('.clip-row').locator('[aria-expanded]')).toHaveCount(1);
  await page.keyboard.press('Tab');
  await expect(page.locator('.clip-details .streak-clip-name-input')).toBeFocused();
  await arrow(clip).focus();
  await page.keyboard.press('Space');
  await expect(page.locator('.clip-details')).toHaveCount(0);
});

test('the ⋯ of a clip shows while the clip is pointed at, has the focus, is open, or its menu is', async ({ page }) => {
  await bootClips(page);
  const clip = row(page, 'avalanche_opening_6k');
  const more = clip.locator('.clip-more');
  await page.locator('.clips-title').hover();
  await expect(more).toHaveCSS('opacity', '0');
  await clip.locator('.clip-kills').hover();
  await expect(more).toHaveCSS('opacity', '1');
  await page.locator('.clips-title').hover();
  await expect(more).toHaveCSS('opacity', '0');
  await arrow(clip).focus();
  await expect(more).toHaveCSS('opacity', '1');
  await arrow(clip).blur();
  await openMenu(clip);
  await more.blur();
  await page.locator('.context-menu-item').first().hover();
  await expect(more).toHaveCSS('opacity', '1');
  await page.keyboard.press('Escape');
  await page.evaluate(() => document.activeElement.blur());
  await page.locator('.clips-title').hover();
  await expect(more).toHaveCSS('opacity', '0');
  await clip.locator('.clip-kills').click();
  await page.locator('.clips-title').hover();
  await expect(more).toHaveCSS('opacity', '1');
});

test('the hint over the list is there until the first clip was opened, and never again', async ({ page }) => {
  await bootClips(page);
  const hint = page.locator('.clips-open-hint');
  await expect(hint).toHaveText('Click a clip to see more');
  await expect(hint).toBeVisible();
  await row(page, 'Garand').locator('.clip-kills').click();
  await expect(hint).toBeHidden();
  await arrow(row(page, 'Garand')).click();
  await expect(hint).toBeHidden();
  await bootClips(page);
  await expect(rows(page)).toHaveCount(8);
  await expect(hint).toBeHidden();
});

test('a Maybe with nothing done about it is under Maybe alone, until it is ticked or answered', async ({ page }) => {
  const demos = makeDemos();
  Object.assign(demos[0].streaks[2], { curation: 'Maybe', notes: 'perhaps' });
  await bootClips(page, { project: makeProject(demos) });
  await expect(tab(page, 'Maybe')).toHaveText('Maybe2');
  await expect(rows(page)).toHaveCount(8);
  await expect(page.locator('.clips-total')).toHaveText('7 clips · 1 skipped, but already captured · 1 more under Maybe');
  await expect(page.locator('.shell-sidebar .shell-item[data-page="clips"]')).toContainText('7');
  await page.locator('.clips-search').fill('perhaps');
  await expect(page.locator('.clips-empty p')).toHaveText('What matches is all under Maybe.');
  await page.locator('.clips-search').fill('');
  await tab(page, 'Maybe').click();
  await expect(rows(page)).toHaveCount(2);
  await expect(page.locator('.clips-total')).toHaveText('2 clips marked Maybe');
  const undecided = rows(page).filter({ hasText: 'K98 ×2' });
  await undecided.locator('.clip-kills').click();
  await page.locator('.clip-details').getByRole('button', { name: 'Keep', exact: true }).click();
  await expect(page.locator('.clips-total')).toHaveText('1 clip marked Maybe');
  await tab(page, 'All').click();
  await expect(rows(page)).toHaveCount(9);
  await expect(tab(page, 'All')).toHaveText('All8');
});

test('no clips yet says where they come from', async ({ page }) => {
  const demos = makeDemos();
  demos.forEach((d) => { d.streaks = d.streaks.map(({ curation: _c, status: _s, selected: _t, clipName: _n, notes: _o, start_index: _a, end_index: _e, ...plain }) => plain); });
  await bootClips(page, { project: makeProject(demos) });
  await expect(page.locator('.clips-empty')).toContainText('In Demos, mark a highlight Keep');
  await page.getByRole('button', { name: '+ Add clips from Demos' }).click();
  await expect(page.locator('#master-pane')).toBeVisible();
});

test('hundreds of clips open and filter without a wait', async ({ page }) => {
  const [like] = makeDemos();
  const demos = Array.from({ length: 60 }, (_, d) => ({
    ...like, path: `D:/demos/many_${d}.dem`, name: `many_${d}.dem`, file_key: `m${d}`,
    streaks: Array.from({ length: 80 }, (__, i) => ({
      ...like.streaks[2], kills: like.streaks[2].kills.map(([t, s, w]) => [t + i * 900, s + i * 9, w]), ...(i < 10 ? { curation: 'Keep' } : {}),
    })),
  }));
  await bootClips(page, { project: makeProject(demos) });
  await expect(rows(page)).toHaveCount(600);
  const ms = await page.evaluate(async () => {
    const box = document.querySelector('.clips-search');
    const started = performance.now();
    box.value = 'many_59';
    box.dispatchEvent(new Event('input'));
    const took = performance.now() - started;
    await new Promise(requestAnimationFrame);
    return took;
  });
  await expect(rows(page)).toHaveCount(10);
  expect(ms).toBeLessThan(400);
});

test('a batch\'s words are over the list only once it has some', async ({ page }) => {
  await bootClips(page);
  // How the clips are captured is said once, under the list.
  await expect(page.locator('#capture-summary-strip')).toBeHidden();
  await expect(page.locator('.clips-capture-line')).toContainText(/^Captures \d+×\d+ .*at \d+ fps/);
  await expect(page.locator('#pinned-action-bar')).toBeHidden();
  await expect(page.locator('#start-capture-btn')).toBeHidden();
  await expect(page.locator('#batch-status')).toBeHidden();
  await expect(page.locator('#footer-render-studio')).toBeHidden();
  await page.evaluate(() => { document.querySelector('#batch-status').textContent = 'Status: Capturing'; });
  await expect(page.locator('#batch-status')).toBeVisible();
  await sendJobs(page, [job(3)]);
  await expect(page.locator('#footer-render-studio')).toBeVisible();
});

test('at the smallest window every part of a clip is in view', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootClips(page);
  for (const part of ['.clip-tick', '.clip-name', '.clip-kills', '.clip-status', '.clip-day', '.clip-more', '.clip-arrow']) {
    await expect(rows(page).first().locator(part)).toBeInViewport({ ratio: 0.9 });
  }
  await expect(run(page)).toBeInViewport({ ratio: 1 });
  expect(await page.locator('#pane-details-config').evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(0);
});
