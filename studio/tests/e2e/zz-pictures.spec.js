// Prints pictures of a batch on the new Clips page to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootClips, job, sendJobs } from './new-clips-page-data.js';
import { endBatch, goTo, startBatch } from './new-clips-batch-data.js';

const capturing = async (page) => { await startBatch(page); await goTo(page, 1); };
const stopping = async (page) => { await capturing(page); await page.getByRole('button', { name: 'Stop after this clip' }).click(); };
const ended = async (page) => { const sent = await startBatch(page); await goTo(page, 3); await endBatch(page, sent, { results: ['ok', 'no_frames', 'ok', 'short'] }); };
const RENDERS = [job(1, { status: 'Finished', progress: 100, output_path: 'E:/clips/a.mov' }), job(2, { status: 'Rendering', progress: 45, speed: '1.4x' }), job(3), job(6)];
const rendering = async (page) => {
  await sendJobs(page, RENDERS.map((one, i) => ({ ...one, status: i ? 'Queued' : 'Rendering' })));
  await sendJobs(page, RENDERS);
};
const both = async (page) => { await ended(page); await rendering(page); };

const SHOTS = {
  capturing: [1440, 900, capturing], ended: [1440, 900, ended], rendering: [1440, 900, rendering], both: [1440, 900, both],
  stopping: [1000, 700, stopping], capturing_narrow: [1000, 700, capturing], ended_narrow: [1000, 700, ended],
  capturing_small: [800, 600, capturing], ended_small: [800, 600, ended],
};
for (const [name, [width, height, act]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootClips(page);
    await act(page);
    await page.evaluate(() => { document.querySelector('#toast-container')?.replaceChildren(); });
    await page.locator('.clips-table').evaluate((node) => node.scrollTo(0, 0));
    await page.mouse.move(5, 5);
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
