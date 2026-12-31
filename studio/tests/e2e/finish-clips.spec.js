// Finish clips after a capture batch (#440), driven against
// tests/e2e/finish-clips.html — see that file and tests/e2e/README.md.
import { test, expect } from './fixtures.js';

const BLOCK_A = 'D:\\cap\\s1\\demo1_b0';
const BLOCK_B = 'D:\\cap\\s1\\demo1_b1';

/** A `capture_takes_verified` payload: two renderable takes, one that isn't. */
function verified(overrides = {}) {
  return {
    session_id: 's1',
    outcome: 'complete',
    capture_fps: 240,
    blocks: [
      { take_folder: BLOCK_A, captured: true, renderable: true },
      { take_folder: BLOCK_B, captured: true, renderable: true },
      { take_folder: 'D:\\cap\\s1\\demo1_b2', captured: false, renderable: false },
    ],
    ...overrides,
  };
}

function job(id, block, status, extra = {}) {
  return {
    id, name: `clip-${id}`, stream: 'all', frames: 100, date: '', status,
    speed: '', progress: status === 'Finished' ? 100 : 0, error_log: null,
    settings_summary: 'ProRes @ 240fps', output_path: '', output_size_bytes: null,
    take_folder: `${block}\\take0000`, codec_id: 'prores', custom_codec_args: '',
    skip_available: false, ...extra,
  };
}

async function gotoHarness(page) {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      queue_render_batch: (args) => ({ total: args.payload.render_directories.length, added: args.payload.render_directories.length, clears: 4, batches_ended: 2, cancels: 1 }),
      get_export_pool_free_gb: () => 100,
      get_render_required_estimate_gb: () => 0,
    };
  });
  await page.goto('/tests/e2e/finish-clips.html');
  await page.waitForFunction(() => window.__finishReady === true);
}

const emit = (page, name, payload) => page.evaluate(([n, p]) => window.__mockEmit(n, p), [name, payload]);
const invocations = (page, cmd) => page.evaluate(
  (c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args),
  cmd,
);

test('does nothing while "When a batch finishes" is left on the Render tab', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await page.waitForTimeout(100);
  expect(await invocations(page, 'queue_render_batch')).toEqual([]);
  await expect(page.locator('#batch-status')).toHaveText('Status: Waiting...');
});

test('queues and starts the batch\'s own takes, then reports progress and the end', async ({ page }) => {
  await gotoHarness(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());

  await expect.poll(() => invocations(page, 'start_queued_render')).toHaveLength(1);
  // #2023: the Start carries the queue's Clear Queue count, so a Clear Queue in between is a warning.
  const [started] = await invocations(page, 'start_queued_render');
  expect(started).toEqual({ handoff: true, clearsSeen: 4, endsSeen: 2, cancelsSeen: 1 });
  const [queued] = await invocations(page, 'queue_render_batch');
  expect(queued.payload).toMatchObject({
    render_directories: [BLOCK_A, BLOCK_B],
    codec: 'prores',
    custom_codec_args: '',
    fps: 240, // the batch's capture rate, not the Render tab's 300
    export_directories: ['E:\\exports'],
    max_concurrent_renders: 2,
  });
  await expect(page.locator('#toast-container')).toContainText('Finishing 2 clips.');

  await emit(page, 'render_jobs_snapshot', [job('0', BLOCK_A, 'Finished'), job('1', BLOCK_B, 'Rendering')]);
  await expect(page.locator('#batch-status')).toHaveText('Finishing clips: 1 of 2, 1 in progress');
  await expect(page.locator('#capture-progress-bar')).toHaveAttribute('style', /width:\s*50%/);

  const final = [
    job('0', BLOCK_A, 'Finished', { output_path: 'E:\\exports\\clip-0.mov' }),
    job('1', BLOCK_B, 'Finished'),
  ];
  await emit(page, 'render_jobs_snapshot', final);
  await emit(page, 'render_batch_finished', {});
  await expect(page.locator('#batch-status')).toHaveText('2 clips ready.');
  await expect(page.locator('#batch-status')).toHaveAttribute('title', '2 clips ready.');
  await expect(page.locator('#toast-container')).toContainText('2 clips ready.');
  // The Render tab's own end-of-batch toast would say the same thing twice.
  await expect(page.locator('#toast-container')).not.toContainText('Render batch completed');

  await page.locator('#toast-container button', { hasText: 'Open export folder' }).click();
  expect(await invocations(page, 'reveal_in_explorer')).toEqual([{ path: 'E:\\exports\\clip-0.mov' }]);
});

test('an OBS batch is kept as captured by default', async ({ page }) => {
  await gotoHarness(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'obs'), verified());
  await expect.poll(() => invocations(page, 'queue_render_batch')).toHaveLength(1);
  const [queued] = await invocations(page, 'queue_render_batch');
  expect(queued.payload.codec).toBe('source_copy');
});

test('waits for a busy Render tab instead of replacing its batch', async ({ page }) => {
  await gotoHarness(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await emit(page, 'render_jobs_snapshot', [job('0', 'D:\\older', 'Rendering')]);
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());

  await expect(page.locator('#batch-status')).toContainText('waiting for the Render tab');
  // The wait has no count to show, so the bar slides a block (#954).
  await expect(page.locator('#capture-progress-container')).toHaveClass(/indeterminate/);
  await expect(page.locator('#capture-progress-container')).toHaveCSS('display', 'block');
  expect(await invocations(page, 'queue_render_batch')).toEqual([]);

  await emit(page, 'render_jobs_snapshot', [job('0', 'D:\\older', 'Finished')]);
  await expect.poll(() => invocations(page, 'queue_render_batch')).toHaveLength(1);
});

test('a batch take that a Scan for Takes queued is taken out and queued as the finish step wants it', async ({ page }) => {
  await gotoHarness(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await emit(page, 'render_jobs_snapshot', [job('0', 'D:\\older', 'Queued'), job('1', BLOCK_A, 'Queued')]);
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(page.locator('#batch-status')).toContainText('waiting for the Render tab');

  await emit(page, 'render_jobs_snapshot', [job('0', 'D:\\older', 'Cancelled'), job('1', BLOCK_A, 'Queued')]);
  await expect.poll(() => invocations(page, 'start_queued_render')).toHaveLength(1);
  expect(await invocations(page, 'remove_render_jobs')).toEqual([{ jobIds: ['1'] }]);
  expect((await invocations(page, 'queue_render_batch'))[0].payload.render_directories).toEqual([BLOCK_A, BLOCK_B]);
});

test('a cancelled batch is not finished', async ({ page }) => {
  await gotoHarness(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified({ outcome: 'cancelled' }));
  await expect(page.locator('#toast-container')).toContainText('was cancelled');
  expect(await invocations(page, 'queue_render_batch')).toEqual([]);
});

const missingFfmpeg = (page) => page.evaluate(() => { window.__mockInvokeHandlers.render_ffmpeg_found = () => false; });
const warnings = (page) => page.locator('#toast-container .toast-warning');

test('a first batch with no FFmpeg or export folder says so, and the message stays up', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.evaluate(() => { window.__testExportDirs = []; });
  await page.selectOption('#config-finish-clips', 'finish');
  await page.fill('#ffmpeg-override-path-input', 'Z:\\gone\\ffmpeg.exe');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());

  await expect(warnings(page)).toContainText('2 clips were captured, but not made into finished videos yet: Studio needs FFmpeg and an export folder.');
  await expect(warnings(page).locator('.toast-close')).toBeVisible(); // sticky: a batch often ends with nobody there
  await expect(page.locator('#batch-status')).toHaveText(
    'Clips not finished yet: Studio needs FFmpeg and an export folder. Set it up, then use the Render tab.',
  );
  await expect(page.locator('#capture-progress-container')).toHaveCSS('display', 'none');
  expect(await invocations(page, 'render_ffmpeg_found')).toEqual([{ ffmpegPath: 'Z:\\gone\\ffmpeg.exe' }]);
  expect(await invocations(page, 'queue_render_batch')).toEqual([]);

  // The folder is set, FFmpeg still isn't: one message, with what is left.
  // Its button goes to that setting's field.
  await page.evaluate(() => { window.__testExportDirs = ['E:\\exports']; });
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(warnings(page)).toContainText('Studio needs FFmpeg. Pick your ffmpeg.exe');
  await expect(warnings(page)).toHaveCount(1);
  await warnings(page).getByRole('button', { name: 'Set it up' }).click();
  await expect(warnings(page)).toHaveCount(0);
  await expect(page.locator('#ffmpeg-override-path-input')).toBeFocused();
});

test('the footer shows the look for FFmpeg while it runs', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.render_ffmpeg_found = () => new Promise((resolve) => { window.__answerLook = resolve; });
  });
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => { window.__requestFinish(v, 'frame_sequence'); }, verified());
  await expect(page.locator('#batch-status')).toHaveText('Finishing clips: looking for FFmpeg');
  await expect(page.locator('#capture-progress-container')).toHaveClass(/indeterminate/);
  await page.evaluate(() => window.__answerLook(true));
  await expect.poll(() => invocations(page, 'queue_render_batch')).toHaveLength(1);
});

test('two batches that end during one slow look leave one message', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__answerLooks = [];
    window.__mockInvokeHandlers.render_ffmpeg_found = () => new Promise((resolve) => { window.__answerLooks.push(resolve); });
  });
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate(async (v) => {
    const batches = [window.__requestFinish(v, 'frame_sequence'), window.__requestFinish(v, 'frame_sequence')];
    window.__answerLooks.forEach((answer) => answer(false));
    await Promise.all(batches);
  }, verified());
  await expect(warnings(page)).toHaveCount(1);
});

test('a look for FFmpeg that fails is logged, and the clips are rendered', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.render_ffmpeg_found = () => Promise.reject('no answer'); });
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect.poll(() => invocations(page, 'queue_render_batch')).toHaveLength(1);
  expect(JSON.stringify(await invocations(page, 'log_frontend_event'))).toContain('could not look for FFmpeg');
});

test('Render While Capturing with no export folder says so once the batch ends, and queues nothing', async ({ page }) => {
  await gotoHarness(page);
  await page.selectOption('#config-finish-clips', 'finish');
  const batch = verified({ rendered_while_capturing: true });
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), batch);
  await expect(warnings(page)).toHaveCount(0);
  await page.evaluate(() => { window.__testExportDirs = []; });
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), batch);
  await expect(warnings(page)).toContainText('Studio needs an export folder.');
  await expect(warnings(page)).toContainText('press Scan for Takes');
  // With the folder but no FFmpeg, its clips are failed rows: they need Retry.
  await page.evaluate(() => { window.__testExportDirs = ['E:\\exports']; });
  await missingFfmpeg(page);
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), batch);
  await expect(warnings(page)).toHaveCount(1);
  await expect(warnings(page)).toContainText('press Retry');
  expect(await invocations(page, 'queue_render_batch')).toEqual([]);
});

test('the message goes once its clips are rendered in the Render tab, and the footer says they are ready', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  const batch = verified({ rendered_while_capturing: true });
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), batch);
  await expect(warnings(page)).toContainText('press Retry');

  // Failed rows, then one clip rendered: the other still needs the message.
  await emit(page, 'render_jobs_snapshot', [job('0', BLOCK_A, 'Error'), job('1', BLOCK_B, 'Error')]);
  await emit(page, 'render_jobs_snapshot', [job('0', BLOCK_A, 'Finished'), job('1', BLOCK_B, 'Rendering')]);
  await expect(warnings(page)).toContainText('press Retry');
  await expect(page.locator('#batch-status')).toContainText('Clips not finished yet');
  // The first row is removed before the second one ends: it still counts.
  await emit(page, 'render_jobs_snapshot', [job('1', BLOCK_B, 'Finished')]);
  await expect(warnings(page)).toHaveCount(0);
  await expect(page.locator('#batch-status')).toHaveText('2 clips ready.');
});

test('the footer says the clips are ready after Set it up closed the message', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await warnings(page).getByRole('button', { name: 'Set it up' }).click();
  await expect(page.locator('#batch-status')).toContainText('Clips not finished yet');
  await emit(page, 'render_jobs_snapshot', [job('0', BLOCK_A, 'Finished'), job('1', BLOCK_B, 'Finished')]);
  await expect(page.locator('#batch-status')).toHaveText('2 clips ready.');
});

const newLook = (page) => page.evaluate(() => document.documentElement.classList.add('new-ui'));

test('in the new look the button to the renders names the Clips page', async ({ page }) => {
  await gotoHarness(page);
  await newLook(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(page.locator('#toast-container').getByRole('button', { name: 'View in Clips', exact: true })).toBeVisible();
});

test('in the new look the message names the Clips page, and still goes once the clips are rendered', async ({ page }) => {
  await gotoHarness(page);
  await newLook(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(warnings(page)).toContainText('Start Render Batch in the Clips page\'s Render list.');
  await expect(page.locator('#batch-status')).toContainText('then use the Clips page.');
  await emit(page, 'render_jobs_snapshot', [job('0', BLOCK_A, 'Finished'), job('1', BLOCK_B, 'Finished')]);
  await expect(warnings(page)).toHaveCount(0);
  await expect(page.locator('#batch-status')).toHaveText('2 clips ready.');
});

test('a take deleted instead of rendered no longer holds the message up', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(warnings(page)).toHaveCount(1);
  // Another take of the clip is still on disk: nothing changes.
  await emit(page, 'takes_deleted', [{ take_folder: `${BLOCK_A}\\take0000`, take_key: 'a', rendered: false }]);
  await emit(page, 'render_jobs_snapshot', [job('1', BLOCK_B, 'Finished')]);
  await expect(warnings(page)).toHaveCount(1);
  await emit(page, 'takes_deleted', [{ take_folder: `${BLOCK_A}\\take0001`, block_folder: BLOCK_A.replaceAll('\\', '/'), take_key: 'b', rendered: false }]);
  await expect(warnings(page)).toHaveCount(0);
  await expect(page.locator('#batch-status')).toHaveText('1 clip ready.');

  // Every take deleted: nothing is ready, and nothing is left to say.
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(page.locator('#batch-status')).toContainText('Clips not finished yet');
  await emit(page, 'takes_deleted', [BLOCK_A, BLOCK_B].map((b) => ({ take_folder: b, block_folder: b, take_key: b, rendered: false })));
  await expect(warnings(page)).toHaveCount(0);
  await expect(page.locator('#batch-status')).toHaveText('Status: Waiting...');
});

test('rendering the clips later leaves a footer line that has moved on alone', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(warnings(page)).toHaveCount(1);
  await page.evaluate(() => { document.querySelector('#batch-status').textContent = 'Batch cancelled'; });
  await emit(page, 'render_jobs_snapshot', [job('0', BLOCK_A, 'Finished'), job('1', BLOCK_B, 'Finished')]);
  await expect(warnings(page)).toHaveCount(0);
  await expect(page.locator('#batch-status')).toHaveText('Batch cancelled');
});

test('a Custom codec with no arguments is said before anything else that is missing', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  // The last batch's message goes, whatever this one stops at.
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(warnings(page)).toContainText('Studio needs FFmpeg.');
  await page.selectOption('#render-codec-select', 'custom');
  // A batch keeps the codec it started with, so this is the next one.
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified({ session_id: 's2' }));
  await expect(warnings(page)).toContainText('the Custom codec has no FFmpeg arguments');
  await expect(warnings(page)).toHaveCount(1);
});

test('once FFmpeg and the export folder are set, the next batch finishes and the warning goes', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect(warnings(page)).toHaveCount(1);

  await page.evaluate(() => { window.__mockInvokeHandlers.render_ffmpeg_found = () => true; });
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());
  await expect.poll(() => invocations(page, 'start_queued_render')).toHaveLength(1);
  await expect(warnings(page)).toHaveCount(0);
});

test('an OBS batch kept as captured finishes without FFmpeg, which it doesn\'t use', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'obs'), verified());
  await expect.poll(() => invocations(page, 'queue_render_batch')).toHaveLength(1);
  expect(await invocations(page, 'render_ffmpeg_found')).toEqual([]);
});

test('an OBS batch with no export folder is told its recordings weren\'t copied, not that they aren\'t videos', async ({ page }) => {
  await gotoHarness(page);
  await missingFfmpeg(page);
  await page.evaluate(() => { window.__testExportDirs = []; });
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'obs'), verified());
  await expect(warnings(page)).toContainText('2 clips were captured, but not copied to an export folder yet: Studio needs an export folder.');
  await expect(warnings(page)).toContainText('tick Skip');
});

test('changing a finish setting saves settings', async ({ page }) => {
  await gotoHarness(page);
  await page.selectOption('#config-finish-codec-frames', 'prores');
  expect(await page.evaluate(() => window.__testSettingsChangeCount)).toBe(1);
});

test('the scan for the new takes slides a block, then the bar counts the renders (#954)', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.queue_render_batch = () => new Promise((resolve) => { window.__resolveScan = () => resolve({ total: 2, added: 2 }); });
  });
  await page.selectOption('#config-finish-clips', 'finish');
  await page.evaluate((v) => window.__requestFinish(v, 'frame_sequence'), verified());

  await expect(page.locator('#batch-status')).toHaveText('Finishing clips: looking for the new takes');
  await expect(page.locator('#capture-progress-container')).toHaveClass(/indeterminate/);

  await page.evaluate(() => window.__resolveScan());
  await expect(page.locator('#batch-status')).toHaveText('Finishing clips: 0 of 2');
  await expect(page.locator('#capture-progress-container')).not.toHaveClass(/indeterminate/);
});
