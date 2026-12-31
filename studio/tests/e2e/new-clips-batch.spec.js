// A batch on the new look's Clips page (clips_batch.js, clips_batch_strip.js): the strip
// over the list and each clip's place in it while it runs, and what came of it after. The
// real app shell with a project open; the backend's events are sent by hand.
import { test, expect } from './fixtures.js';
import { bootClips, job, makeDemos, makeProject, sendJobs, uid, openMenu } from './new-clips-page-data.js';
import { emit, endBatch, goTo, startBatch, status, TICKS } from './new-clips-batch-data.js';

const strip = (page) => page.locator('.clips-strip');
const press = (page, name) => strip(page).getByRole('button', { name, exact: true }).click();
const place = (page, name) => page.locator('.clip-item').filter({ hasText: name }).locator('.clip-status');
const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);
const [FIRST, SECOND, THIRD, FOURTH] = TICKS;
/** Picks `value` in one of today's settings, which are on another page. */
const choose = (page, id, value) => page.locator(id).evaluate((box, picked) => {
  box.value = picked;
  box.dispatchEvent(new Event('change', { bubbles: true }));
}, value);

test('while it runs, the strip says which clip, and each row where it is', async ({ page }) => {
  await bootClips(page);
  await expect(strip(page)).toBeHidden();
  await startBatch(page);
  await expect(strip(page)).toContainText('Getting ready to capture');
  await expect(place(page, FIRST)).toHaveText('Next');
  await expect(place(page, FOURTH)).toHaveText('Waiting, 4th of 4');
  await goTo(page, 2, { seeking: true });
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Capturing 3 of 4');
  // It is not recording until the game is there.
  await expect(place(page, THIRD)).toHaveText('Next');
  await emit(page, 'capture_clip_started', { clip: 2 });
  await expect(strip(page)).toContainText('about 4 min left');
  await expect(strip(page).locator('#capture-progress-container')).toBeVisible();
  // The bottom bar's line would say it twice.
  await expect(page.locator('#batch-status')).toBeHidden();
  // Captured before, so it still has a take.
  await expect(place(page, FIRST)).toContainText('Captured');
  await expect(place(page, SECOND)).toHaveText('RecordedChecked when the batch ends');
  await expect(place(page, THIRD)).toHaveText('Recording now');
  await expect(place(page, FOURTH)).toHaveText('Next');
  await expect(page.locator('.clip-now')).toHaveCount(1);
  // One not in the batch keeps its own words.
  await expect(place(page, 'avalanche_opening_6k')).toContainText('Rendered');
  await press(page, 'Stop now');
  await expect.poll(async () => (await calls(page, 'cancel_capture_batch')).length).toBe(1);
  // It is ending: there is no clip to wait for.
  await expect(strip(page).getByRole('button')).toHaveCount(0);
});

test('Stop after this clip asks once, and what is left is one press away', async ({ page }) => {
  await bootClips(page);
  await choose(page, '#config-finish-clips', 'finish');
  await choose(page, '#config-finish-codec-frames', 'h264_nvenc');
  const payload = await startBatch(page);
  await goTo(page, 1);
  await press(page, 'Stop after this clip');
  const stopping = strip(page).getByRole('button', { name: 'Stopping after this clip…' });
  await expect(stopping).toHaveAttribute('aria-disabled', 'true');
  await expect(stopping).toBeFocused();
  await stopping.click({ force: true });
  expect((await calls(page, 'stop_batch_after_clip')).length).toBe(1);
  await expect(place(page, SECOND)).toHaveText('Recording now');
  await expect(place(page, THIRD)).not.toContainText('Next');
  // The game names the next clip as it stops: that one is not captured.
  await emit(page, 'capture_clip_recorded', { clip: 1 });
  await emit(page, 'capture_fast_forward_to_clip', { demo_index: 3, demo_total: 4, clip_index: 1, clip_count_this_demo: 1, clips_so_far: 3, total_batch_clips: 4 });
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Capturing 2 of 4');
  await endBatch(page, payload, { results: ['ok', 'ok', 'left', 'left'], stoppedFor: 'after_clip', endedBy: 'after_clip' });
  await expect(strip(page)).toContainText('2 of 4 captured');
  await expect(strip(page)).toContainText('Stopped after a clip. 2 not reached.');
  await expect(strip(page).getByRole('button', { name: 'Capture the 2 left' })).toBeEnabled();
  // A batch that was stopped renders nothing by itself: the strip offers it, not a message.
  await expect(page.locator('#toast-container')).not.toContainText('clips were not finished');
  await expect(strip(page).getByRole('button', { name: 'Render the 2 captured' })).toBeEnabled();
  // Their own stop is no fault.
  await expect(place(page, THIRD).locator('.clip-problem')).toHaveCount(0);
  await expect(place(page, THIRD)).toContainText('Not reached: the batch was stopped after an earlier clip');
  // As the batch would have rendered them, had it run to its end.
  await page.locator('#render-max-concurrent-input').evaluate((box) => { box.value = '6'; });
  await press(page, 'Render the 2 captured');
  await expect(page.locator('#toast-container')).toContainText('NVENC');
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).length).toBeGreaterThan(0);
  const [{ payload: rendered }] = await calls(page, 'queue_render_batch');
  expect([rendered.codec, rendered.capture_fps, rendered.render_directories.length]).toEqual(['h264_nvenc', 120, 2]);
});

test('a codec changed while a batch captures counts from the next batch', async ({ page }) => {
  await bootClips(page);
  await choose(page, '#config-finish-clips', 'finish');
  await choose(page, '#config-finish-codec-frames', 'h264');
  const payload = await startBatch(page);
  await goTo(page, 1);
  await choose(page, '#config-finish-codec-frames', 'dnxhr');
  // One rendered as it lands, and the batch's takes at its end.
  await emit(page, 'capture_clip_ready', {
    session_id: payload.session_id, block_index: 0, source_streak_indices: [0], take_key: `${payload.session_id}/take0001`,
    take_folder: `H:/captures/${payload.session_id}/take0001`, capture_fps: 120, capture_mode: payload.capture_mode,
  });
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).length).toBe(1);
  await endBatch(page, payload, { results: ['ok', 'ok', 'ok', 'ok'] });
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).length).toBe(2);
  expect((await calls(page, 'queue_render_batch')).map((call) => call.payload.codec)).toEqual(['h264', 'h264']);
});

test('while the batch waits for room, it is stopped without another clip', async ({ page }) => {
  await bootClips(page);
  const payload = await startBatch(page);
  await goTo(page, 1);
  await emit(page, 'capture_clip_recorded', { clip: 1 });
  await emit(page, 'capture_room_status', { state: 'holding', short_bytes: 43e9 });
  await expect(page.locator('#batch-status')).toBeVisible();
  await emit(page, 'capture_batch_held', { held: true });
  // What it says is still about the clip that is done.
  await expect(page.locator('#batch-status')).toBeHidden();
  await emit(page, 'capture_room_status', { state: 'held', short_bytes: 43e9, eta_seconds: 120 });
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Waiting to capture 3 of 4');
  await expect(page.locator('#batch-status')).toBeVisible();
  await expect(place(page, THIRD)).toHaveText('Next');
  await page.evaluate(() => { window.__mockInvokeHandlers.stop_batch_after_clip = () => true; });
  await press(page, 'Stop here');
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Ending the batch');
  await expect(strip(page).getByRole('button', { name: 'Stopping…' })).toHaveAttribute('aria-disabled', 'true');
  await expect(strip(page).getByRole('button', { name: 'Stop now' })).toHaveAttribute('title', 'Ends the batch at once.');
  // What it waited for no longer matters, and no clip gets a turn.
  await expect(page.locator('#batch-status')).toBeHidden();
  await expect(place(page, THIRD)).not.toContainText('Next');
  await status(page, { stage: 'checking', index: 2 });
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Checking the takes');
  await endBatch(page, payload, { results: ['ok', 'ok', 'left', 'left'], stoppedFor: 'after_clip', endedBy: 'after_clip' });
  await expect(strip(page)).toContainText('2 of 4 captured');
  await expect(strip(page)).toContainText('Stopped after a clip. 2 not reached.');
});

test('while the batch waits for an unplugged capture drive, the strip says which and for how long', async ({ page }) => {
  await bootClips(page);
  const payload = await startBatch(page);
  await goTo(page, 1);
  await emit(page, 'capture_clip_recorded', { clip: 1 });
  await emit(page, 'capture_batch_held', { held: true });
  await emit(page, 'capture_room_status', { state: 'drive_gone', held: true, clip: 3, drive: 'H:', stops_in_seconds: 42 });
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Waiting to capture 3 of 4');
  await expect(page.locator('#batch-status')).toBeVisible();
  await expect(page.locator('#batch-status')).toContainText('Waiting for capture drive H: to be plugged back in (the batch stops in 42 s)');
  await expect(strip(page).getByRole('button', { name: 'Stop here' })).toBeVisible();
  await endBatch(page, payload, { results: ['ok', 'ok', 'left', 'left'], stoppedFor: 'drive_gone', endedBy: 'drive_gone' });
  await expect(strip(page)).toContainText("Stopped: the next clip's capture drive was unplugged. 2 not reached.");
  await expect(place(page, THIRD)).toContainText('Not reached: the batch stopped first because its capture drive was unplugged');
});

test('a stop asked for on the way to a clip can still leave it out while the batch waits for it', async ({ page }) => {
  await bootClips(page);
  await startBatch(page);
  await goTo(page, 2, { seeking: true });
  await press(page, 'Stop after this clip');
  await expect(strip(page).getByRole('button', { name: 'Stopping after this clip…' })).toBeVisible();
  await emit(page, 'capture_batch_held', { held: true });
  await expect(place(page, THIRD)).toHaveText('Next');
  await page.evaluate(() => { window.__mockInvokeHandlers.stop_batch_after_clip = () => true; });
  await press(page, 'Stop here');
  expect((await calls(page, 'stop_batch_after_clip')).length).toBe(2);
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Ending the batch');
});

test('a batch that ran while Studio was closed is waited for, then said like any other', async ({ page }) => {
  await bootClips(page, { gameRuns: true });
  await expect(strip(page)).toContainText('The game may still be capturing');
  await expect(strip(page).getByRole('button')).toHaveCount(0);
  await sendJobs(page, [job(2, { status: 'Rendering', progress: 40 })]);
  await expect(strip(page)).toContainText('Rendering 1 of 1');
  await expect(strip(page)).toContainText('and the game may still be capturing');
  await sendJobs(page, []);
  await emit(page, 'render_batch_finished', null);
  const [, anzio, flash, kalt] = makeDemos();
  const uids = [uid(anzio, anzio.streaks[1]), uid(flash, flash.streaks[0]), uid(kalt, kalt.streaks[0])];
  const block = (n, more) => ({ demo_name: `demo ${n}`, take_key: `session_9/take000${n}`, take_folder: `H:/captures/session_9/take000${n}`, source_streak_indices: [n - 1], bytes: 2e9, ...more });
  await emit(page, 'batch_catch_up', [{
    session_id: 'session_9', project_path: null, streak_uids: uids, capture_mode: 'obs', capture_fps: 120,
    blocks: [block(1, { captured: true, renderable: true }), block(2, { cut_short: true, cut_by: 'game_closed' }), block(3, { captured: true, renderable: true })],
  }]);
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect(strip(page)).toContainText('2 of 3 captured');
  await expect(strip(page)).toContainText('Ran while Studio was closed. 1 needs another go.');
  await expect(place(page, SECOND)).toContainText('Captured');
  await expect(place(page, THIRD).locator('.clip-problem')).toContainText('Cut short: the game closed');
  await expect(strip(page).getByRole('button', { name: 'Capture it again' })).toBeEnabled();
  // Each take's size and folder are a press away.
  await expect(page.locator('#batch-results')).toBeHidden();
  await strip(page).getByRole('button', { name: 'Takes', exact: true }).click();
  await expect(page.locator('#batch-results')).toContainText('Last batch, checked');
  await expect(page.locator('#batch-results').getByRole('button', { name: 'Open Folder' })).toHaveCount(3);
  await page.locator('.shell-item[data-page="demos"]').click();
  await expect(page.locator('#batch-results')).toBeHidden();
  // Today's look has no such panel after a restart.
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(page.locator('#batch-results')).toHaveCSS('display', 'none');
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(page.locator('.shell-item[data-page="clips"]')).toBeVisible();
  await page.locator('.shell-item[data-page="clips"]').click();
  await strip(page).getByRole('button', { name: 'Close' }).click();
  await expect(strip(page)).toBeHidden();
});

test('a batch bigger than the drive may start as soon as its renders make the room', async ({ page }) => {
  await bootClips(page);
  await page.evaluate(() => Object.assign(window.__mockInvokeHandlers, {
    calculate_export_pool_space: () => 1e9,
    capture_pool_room: () => ({ free_bytes: 1e9, usable_bytes: 1e9 }),
  }));
  await page.locator('.clip-item').filter({ hasText: SECOND }).locator('.clip-tick').check();
  const run = page.locator('.clips-run-btn');
  await expect(run).toHaveAttribute('aria-disabled', 'true');
  await expect(run).toHaveAttribute('title', /Insufficient disk space/);
  const menu = page.getByRole('button', { name: 'What the button does' });
  await menu.click();
  await page.locator('.clips-run-choice').filter({ hasText: 'Capture and render' }).click();
  const early = page.getByRole('checkbox', { name: 'Start rendering while the game captures' });
  // The menu goes with a press anywhere else.
  const renderEarly = async (on) => {
    if (!await early.isVisible()) await menu.click();
    await early.setChecked(on);
  };
  await renderEarly(true);
  // The renders free nothing while their takes are kept.
  await expect(run).toHaveAttribute('title', /Insufficient disk space/);
  const takes = (choice) => choose(page, '#config-take-after-finish', choice);
  await takes('delete');
  await expect(page.locator('#themed-confirm-ok-btn')).toBeVisible();
  // Nothing is deleted while that is still being asked.
  const needs = await run.getAttribute('title');
  await page.locator('#config-capture-fps').evaluate((box) => {
    box.value = '100';
    box.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await expect(run).not.toHaveAttribute('title', needs);
  await expect(run).toHaveAttribute('title', /Insufficient disk space/);
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(run).toHaveAttribute('aria-disabled', 'false');
  await renderEarly(false);
  await expect(run).toHaveAttribute('aria-disabled', 'true');
  // "Only when space is needed" makes the room before the batch.
  const whenNeeded = page.locator('#config-take-delete-when-needed');
  await whenNeeded.evaluate((box) => box.click());
  await expect(run).toHaveAttribute('aria-disabled', 'false');
  await whenNeeded.evaluate((box) => box.click());
  await expect(run).toHaveAttribute('aria-disabled', 'true');
  await renderEarly(true);
  await expect(run).toHaveAttribute('aria-disabled', 'false');
  await takes('keep');
  await expect(run).toHaveAttribute('aria-disabled', 'true');
});

test('Stop now ends a batch that was to stop after its clip', async ({ page }) => {
  await bootClips(page);
  await startBatch(page);
  await goTo(page, 1);
  await press(page, 'Stop after this clip');
  await press(page, 'Stop now');
  await expect(strip(page).getByRole('button')).toHaveCount(0);
});

test('a stop that could not be asked for is offered again', async ({ page }) => {
  await bootClips(page);
  await startBatch(page);
  await goTo(page, 0);
  await page.evaluate(() => { window.__mockInvokeHandlers.stop_batch_after_clip = () => { throw new Error('no'); }; });
  await press(page, 'Stop after this clip');
  await expect(page.locator('#toast-container')).toContainText("Studio couldn't stop it");
  await expect(strip(page).getByRole('button', { name: 'Stop after this clip' })).toBeEnabled();
});

test('when it ends, one line says what came of it, shows the failed ones and captures them again', async ({ page }) => {
  await bootClips(page);
  const payload = await startBatch(page);
  await goTo(page, 3);
  // Nothing comes after the last one.
  await expect(strip(page).getByRole('button', { name: 'Stop after this clip' })).toBeHidden();
  await endBatch(page, payload, { results: ['ok', 'no_frames', 'ok', 'short'] });
  await expect(strip(page)).toContainText('2 of 4 captured');
  await expect(strip(page)).toContainText('2 need another go. Took');
  await expect(page.locator('#batch-status')).toBeHidden();
  await expect(place(page, SECOND).locator('.clip-problem')).toContainText('Failed: the game recorded no frames');
  await expect(place(page, FOURTH).locator('.clip-problem')).toContainText('Video stops early: 3.0 s of 12.0 s');
  await expect(place(page, FIRST)).toContainText('Captured');

  await page.locator('.clips-search').fill('nothing like it');
  await press(page, 'Show just these 4');
  await expect(page.locator('.clip-item')).toHaveCount(4);
  // What is left to do comes first.
  await expect(page.locator('.clip-item').nth(0)).toContainText(SECOND);
  await expect(page.locator('.clip-item').nth(1)).toContainText(FOURTH);
  await expect(page.locator('.clips-search')).toHaveValue('');
  await press(page, 'Show all clips');
  await expect(page.locator('.clip-item')).toHaveCount(8);

  // The partial take can be looked at.
  await openMenu(page.locator('.clip-item').filter({ hasText: FOURTH }));
  await expect(page.locator('.context-menu-item').filter({ hasText: 'Open take folder' })).not.toHaveAttribute('aria-disabled', 'true');
  await page.keyboard.press('Escape');

  // A tick made since is not in it.
  await page.locator('.clip-item').filter({ hasText: 'Through the window' }).locator('.clip-tick').check();
  await press(page, 'Capture the 2 again');
  await expect.poll(async () => (await calls(page, 'start_capture_batch')).length).toBe(2);
  const next = (await calls(page, 'start_capture_batch')).at(-1).payload;
  expect(next.streak_uids).toEqual([payload.streak_uids[1], payload.streak_uids[3]]);
  expect(next.one_alone).toBe(false);
  await status(page, { stage: 'preparing' });
  await expect(strip(page)).not.toContainText('2 of 4 captured');
  await expect(place(page, SECOND).locator('.clip-problem')).toHaveCount(0);
});

test('the line stays until it is closed, and the reasons go with it', async ({ page }) => {
  await bootClips(page);
  const payload = await startBatch(page);
  await goTo(page, 3);
  await endBatch(page, payload, { results: ['ok', 'no_frames', 'ok', 'ok'] });
  await page.locator('.shell-item[data-page="demos"]').click();
  await page.locator('.shell-item[data-page="clips"]').click();
  await expect(strip(page)).toContainText('3 of 4 captured');
  await expect(strip(page).getByRole('button', { name: 'Capture it again' })).toBeEnabled();
  await strip(page).getByRole('button', { name: 'Close' }).click();
  await expect(strip(page)).toBeHidden();
  // The keyboard goes on from there.
  await expect(page.locator('.clips-search')).toBeFocused();
  await expect(place(page, SECOND).locator('.clip-problem')).toHaveCount(0);
  // Studio's take cleanup is news of the batch, but not a new one.
  await emit(page, 'takes_deleted', [{ take_folder: `H:/captures/${payload.session_id}/take0001`, block_folder: `H:/captures/${payload.session_id}/take0001`, rendered: true }]);
  await expect(strip(page)).toBeHidden();
});

test('a warning about the batch is in the strip, and one about its end can be closed', async ({ page }) => {
  await bootClips(page);
  const payload = await startBatch(page);
  await goTo(page, 2);
  await emit(page, 'capture_demo_skipped', { demo: 'kalt.dem', number: 4, why: 'the file changed' });
  await expect(strip(page)).toContainText('the file changed');
  await expect(place(page, FOURTH)).toHaveText('Skipped by the gamethe file changed');
  await endBatch(page, payload, { results: ['ok', 'ok', 'ok', 'ok'] });
  await strip(page).getByRole('button', { name: 'Close' }).click();
  await expect(strip(page)).toBeHidden();
});

test('renders have the same strip, and can stop after the one at work', async ({ page }) => {
  await bootClips(page);
  const jobs = [job(2, { status: 'Finished', output_path: 'E:/clips/a.mov' }), job(3, { status: 'Rendering', progress: 40 }), job(4), job(5)];
  await sendJobs(page, jobs.map((one) => ({ ...one, status: one.id === '2' ? 'Rendering' : 'Queued' })));
  await sendJobs(page, jobs);
  await expect(strip(page).locator('.clips-strip-title').first()).toHaveText('Rendering 2 of 4');
  await expect(strip(page)).toHaveAttribute('data-work', 'render');
  await expect(page.locator('#render-batch-progress')).toBeHidden();
  await press(page, 'Stop after this clip');
  expect((await calls(page, 'cancel_queued_render_jobs')).length).toBe(1);
  await press(page, 'Stop now');
  expect((await calls(page, 'cancel_render_jobs')).at(-1)).toEqual({ jobIds: ['2', '3', '4', '5'] });
  await sendJobs(page, jobs.map((one, i) => ({ ...one, status: ['Finished', 'Error', 'Cancelled', 'Cancelled'][i] })));
  await emit(page, 'render_batch_finished', null);
  await expect(strip(page)).toContainText('1 of 2 rendered');
  await expect(strip(page)).toContainText('1 render failed. Took');
  await press(page, 'Show just these 4');
  await expect(page.locator('.clip-item')).toHaveCount(4);
  await press(page, 'Render it again');
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).length).toBe(1);
});

test('Demos says that a batch runs and opens this page, which knows what came meanwhile', async ({ page }) => {
  await bootClips(page);
  await startBatch(page);
  await page.locator('.shell-item[data-page="demos"]').click();
  await goTo(page, 1);
  await emit(page, 'capture_demo_skipped', { demo: 'kalt.dem', number: 4, why: 'the file changed' });
  await expect(page.locator('.highlights-foot')).toContainText('A capture batch is running.');
  await page.locator('.highlights-foot').getByRole('button', { name: 'Open Clips' }).click();
  await expect(strip(page)).toContainText('Capturing 2 of 4');
  await expect(strip(page)).toContainText('the file changed');
  await expect(place(page, SECOND)).toHaveText('Recording now');
});

test('Demos says how a batch ended, until Clips was opened', async ({ page }) => {
  await bootClips(page);
  const payload = await startBatch(page);
  await page.locator('.shell-item[data-page="demos"]').click();
  await goTo(page, 3);
  const foot = page.locator('.highlights-foot');
  // While its takes are checked, when it can no longer be cancelled, it still runs.
  await status(page, { stage: 'checking', index: 4 });
  await expect(page.locator('#cancel-batch-btn')).toBeDisabled();
  await expect(foot).toContainText('A capture batch is running.');
  await endBatch(page, payload, { results: ['ok', 'no_frames', 'ok', 'ok'] });
  await expect(foot).toContainText('The batch ended. 3 of 4 captured. 1 needs another go.');
  await foot.getByRole('button', { name: 'Open Clips' }).click();
  await expect(strip(page)).toContainText('3 of 4 captured');
  await page.locator('.shell-item[data-page="demos"]').click();
  await expect(foot).not.toContainText('The batch ended.');
});

test('another project does not get the last one\'s batch, or a list cut down to it', async ({ page }) => {
  await bootClips(page);
  const payload = await startBatch(page);
  await goTo(page, 3);
  await endBatch(page, payload, { results: ['ok', 'no_frames', 'ok', 'ok'] });
  await press(page, 'Show just these 4');
  await expect(page.locator('.clip-item')).toHaveCount(4);
  const other = makeProject([{ ...makeDemos()[0], path: 'D:/other/another.dem', name: 'another.dem' }]);
  await page.evaluate((json) => {
    window.__mockInvokeHandlers.load_project_session = () => json;
    document.querySelector('#load-project-btn').click();
  }, other);
  await page.locator('#unsaved-changes-discard-btn').click();
  await expect(page.locator('.clip-item').first()).toContainText('another.dem');
  await expect(strip(page)).toBeHidden();
  await expect(page.locator('.clip-item')).toHaveCount(2);
});

test('in the smallest window the strip and its buttons are in view', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootClips(page);
  const payload = await startBatch(page);
  await goTo(page, 1);
  for (const name of ['Stop after this clip', 'Stop now']) {
    await expect(strip(page).getByRole('button', { name })).toBeInViewport({ ratio: 1 });
  }
  await endBatch(page, payload, { results: ['ok', 'no_frames', 'ok', 'short'] });
  for (const name of ['Show just these 4', 'Capture the 2 again', 'Close']) {
    await expect(strip(page).getByRole('button', { name })).toBeInViewport({ ratio: 1 });
  }
  expect(await page.locator('#pane-details-config').evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(0);
});
