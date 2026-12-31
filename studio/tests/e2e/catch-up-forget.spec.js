// Clips of capture batches that wait for a drive which isn't there (catch_up_forget.js):
// one message for all batches, whose button gives the clips up for good. The real app
// shell, in today's look and the new one; the backend's answers are sent by hand.
import { test, expect } from './fixtures.js';
import { bootList } from './new-demos-list-data.js';
import { bootClips, job } from './new-clips-page-data.js';

const SESSIONS = ['session_a', 'session_b', 'session_c'];
const waiting = (session_id, more = {}) => ({
  session_id, project_path: null, streak_uids: ['a.dem#1#10#20'], streak_sources: ['a.dem'], blocks: [], unchecked: 2,
  missing_folders: ['E:/caps'], others_checked: false, one_alone: false, capture_mode: 'obs', capture_fps: 120, ...more,
});

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);
const toasts = (page) => page.locator('#toast-container .toast');
/** How far over the element `under` finds the message ends. */
const gapTo = (message, under) => message.evaluate((el, find) => document.querySelector(find).getBoundingClientRect().top - el.getBoundingClientRect().bottom, under);
const forgetButton = (page) => page.locator('#toast-container').getByRole('button', { name: 'Forget these clips', exact: true });
/** What a start says: the three batches wait for their drive. */
const sayTheyWait = (page) => page.evaluate((batches) => window.__mockEmit('batch_catch_up', batches), SESSIONS.map((id) => waiting(id)));
/** What the backend finds when it looks for the drive again. */
const onLookingAgain = (page, batches) => page.evaluate((found) => {
  window.__mockInvokeHandlers.check_waiting_clips = () => found;
  window.__mockInvokeHandlers.forget_waiting_clips = () => 2;
}, batches);

test('the new look: on Clips the message is over the line under the list, with renders in the bar below it too', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await bootClips(page, { jobs: [job(2), job(3)] });
  await sayTheyWait(page);
  const message = toasts(page).filter({ hasText: 'could not be checked' });
  await expect(message).toHaveCount(1);
  await expect(page.locator('#pinned-action-bar')).toBeVisible();
  await expect(page.locator('.clips-capture-line')).toBeVisible();
  await expect.poll(() => gapTo(message, '.clips-foot')).toBeGreaterThanOrEqual(0);
  await expect(message).toBeInViewport({ ratio: 1 });
});

for (const [look, newUi] of [["today's look", false], ['the new look', true]]) {
  test(`${look}: one message for the clips of all batches stays, and forgets them after one question`, async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 600 });
    await bootList(page, { demos: [], settings: { new_ui: newUi } });
    await onLookingAgain(page, SESSIONS.map((id) => waiting(id)));
    await sayTheyWait(page);
    const message = toasts(page).filter({ hasText: 'could not be checked' });
    await expect(message).toHaveCount(1);
    await expect(message).toContainText('6 clips of 3 capture batches');
    await expect(message).toContainText('E:/caps');
    // Longer than a message with nothing to press stays (3 s).
    await page.waitForTimeout(3200);
    await expect(message).toBeInViewport({ ratio: 1 });
    await expect(forgetButton(page)).toBeInViewport({ ratio: 1 });
    // The bottom bar can be used and read meanwhile, also once it grows: Start Capture
    // Batch in today's look, how a batch would run under the new one's list of clips.
    if (newUi) await page.locator('.shell-item[data-page="clips"]').click();
    const bar = page.locator(newUi ? '.clips-foot' : '#pinned-action-bar');
    await expect(bar).toBeVisible();
    const gap = () => gapTo(message, newUi ? '.clips-foot' : '#pinned-action-bar');
    expect(await gap()).toBeGreaterThanOrEqual(0);
    const tall = (await bar.boundingBox()).height;
    await bar.evaluate((el) => { el.style.minHeight = `${el.offsetHeight + 60}px`; });
    expect((await bar.boundingBox()).height).toBeGreaterThan(tall);
    expect(await gap()).toBeGreaterThanOrEqual(0);
    await expect(message).toBeInViewport({ ratio: 1 });
    await bar.evaluate((el) => { el.style.minHeight = ''; });

    await forgetButton(page).click();
    const question = page.locator('#themed-confirm-modal');
    const yes = page.locator('#themed-confirm-ok-btn');
    await expect(question).toBeVisible();
    await expect(question).toContainText('Forget 6 clips?');
    await expect(question).toContainText("This can't be undone: if drive E: comes back");
    await expect(yes).toHaveText('Forget these clips');
    await expect(yes).toHaveClass(/danger-btn/);
    await page.locator('#themed-confirm-cancel-btn').click();
    await expect(question).toBeHidden();
    expect(await calls(page, 'forget_waiting_clips')).toEqual([]);

    // The next start says it again.
    await sayTheyWait(page);
    await forgetButton(page).click();
    await yes.click();
    await expect(toasts(page).filter({ hasText: 'Forgot 6 clips' })).toBeVisible();
    await expect(message).toHaveCount(0);
    expect(await calls(page, 'forget_waiting_clips')).toEqual(SESSIONS.map((sessionId) => ({ sessionId })));
    expect((await calls(page, 'check_waiting_clips'))[0]).toEqual({ sessionIds: SESSIONS });
  });

  test(`${look}: with the drive back at the press, the clips are checked instead`, async ({ page }) => {
    await bootList(page, { demos: [], settings: { new_ui: newUi } });
    const block = { demo_name: 'demo 1', take_key: 'session_a/b0', take_folder: 'E:/caps/session_a/b0', source_streak_indices: [0], bytes: 2e9, captured: true, renderable: true };
    await onLookingAgain(page, SESSIONS.map((id) => waiting(id, { unchecked: 0, missing_folders: [], blocks: [{ ...block, take_key: `${id}/b0`, take_folder: `E:/caps/${id}/b0` }] })));
    await sayTheyWait(page);
    await forgetButton(page).click();
    await expect(toasts(page).filter({ hasText: 'checked 3 clips instead of forgetting them' })).toBeVisible();
    await expect(page.locator('#themed-confirm-modal')).toBeHidden();
    await expect(forgetButton(page)).toHaveCount(0);
    expect(await calls(page, 'forget_waiting_clips')).toEqual([]);
  });
}
