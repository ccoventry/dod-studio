// Help > Report a problem's Send to DoD Studio (#2147) in the real app shell:
// the report is got ready and shown first, goes only on Send now, and one
// that doesn't arrive is kept and listed.
import { test, expect, waitForBoot } from './fixtures.js';

const MB = 1024 * 1024;
const ID = '3f2a9c1e00000000000000000000abcd';

const FILES = [
  { path: 'L/activity_20261225.md', name: 'activity_20261225.md', kind: 'activity_log', size_bytes: 4096, kept_bytes: null, modified_unix_secs: 2 },
  { path: 'D/hl.exe.5328.dmp', name: 'hl.exe.5328.dmp', kind: 'crash_dump', size_bytes: 46 * MB, kept_bytes: null, modified_unix_secs: 1 },
];

test.beforeEach(async ({ page }) => {
  await page.addInitScript(({ files, id }) => {
    window.__waiting = [];
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true }),
      report_files: () => ({ files, desktop_dir: null }),
      report_versions: () => ({ studio: '0.2.1', channel: 'stable', engine: '25th Anniversary', hlae: '2.194.0', windows: 'Windows 11' }),
      report_check_files: (args) => ({ files: files.filter((f) => args.paths.includes(f.path)), missing: [] }),
      prepare_report: (args) => ({
        id, total_bytes: 420000, zip_path: 'R\\dodstudio-report.zip',
        files: args.request.paths.map((p) => p.split('/').pop()), left_out: null,
      }),
      discard_ready_report: () => null,
      send_ready_report: () => ({ status: 'sent' }),
      waiting_reports: () => window.__waiting,
      delete_waiting_report: (args) => { window.__waiting = window.__waiting.filter((w) => w.id !== args.id); return null; },
      send_waiting_reports: () => ({ sent: [], refused: [], dropped: [] }),
    };
  }, { files: FILES, id: ID });
});

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c), cmd);

async function openDialog(page) {
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await expect(page.locator('#report-files li')).toHaveCount(2);
}

async function getReady(page, text = 'It froze on dod_anzio') {
  await page.locator('#report-description').fill(text);
  await page.locator('#report-send-btn').click();
  await expect(page.locator('#report-ready')).toBeVisible();
}

test('Send shows what would go first, and only Send now sends it', async ({ page }) => {
  await openDialog(page);
  const send = page.locator('#report-send-btn');
  await expect(send).toBeDisabled();
  await page.locator('#report-discord').fill('m00cat');
  await getReady(page);

  const [prepared] = await calls(page, 'prepare_report');
  expect(prepared.args.request).toMatchObject({ kind: 'problem', place: 'studio', paths: ['L/activity_20261225.md'] });
  expect(prepared.args.request.report_text).toContain('Discord name: m00cat');
  await expect(page.locator('#report-ready')).toContainText('Ready to send (411 KB)');
  await expect(page.locator('#report-ready')).toContainText('Changes you make to the .zip itself are not sent.');
  await expect(page.locator('#report-ready-files li')).toHaveText(['What you wrote, the versions above and your Discord name', 'activity_20261225.md']);
  await expect(send).toBeDisabled();
  expect(await calls(page, 'send_ready_report')).toEqual([]);

  // The exact rules are there, closed until asked for.
  const exact = page.locator('#report-privacy-exact');
  await expect(exact.locator('p').first()).toBeHidden();
  await exact.locator('summary').click();
  await expect(exact).toContainText('Steam account names: Studio doesn\'t write them itself');
  await expect(exact).toContainText('Passwords: Studio doesn\'t write yours');
  await expect(exact.locator('p').first()).toBeVisible();

  await page.locator('#report-ready-open-btn').click();
  expect((await calls(page, 'reveal_in_explorer'))[0].args.path).toBe('R\\dodstudio-report.zip');

  await page.locator('#report-send-now-btn').click();
  await expect(page.locator('#report-send-result')).toContainText('Sent. Report ID 3f2a9c1e.');
  await expect(page.locator('#report-ready')).toBeHidden();
  expect((await calls(page, 'send_ready_report')).map((c) => c.args.id)).toEqual([ID]);
});

test('a report opened from the crash prompt names the crash, and shows where it was', async ({ page }) => {
  const id = 'crash_20261220_214200_42.dmp';
  await page.addInitScript((crash) => {
    const { prepare_report: prepare } = window.__mockInvokeHandlers;
    Object.assign(window.__mockInvokeHandlers, {
      crash_notices: () => ({
        prompt: 'ask',
        pending: [{ id: crash, source: 'game', at_unix_secs: Math.floor(Date.now() / 1000) - 60, detail: 'access violation (0xc0000005) at hw.dll+0x6c839', dump: null }],
      }),
      dismiss_crash_notice: () => null,
      prepare_report: (args) => ({ ...prepare(args), crash: args.request.crash_id && 'hw.dll+0x6c839' }),
    });
  }, id);
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.locator('.toast', { hasText: 'The game closed unexpectedly at' }).getByRole('button', { name: 'Review' }).click();
  await expect(page.locator('#report-files li')).toHaveCount(2);
  await page.locator('#report-send-btn').click();
  await expect(page.locator('#report-ready-files li').nth(1)).toHaveText('Where it crashed or froze: hw.dll+0x6c839');
  expect((await calls(page, 'prepare_report'))[0].args.request.crash_id).toBe(id);

  // The user writes about something else instead.
  await getReady(page, 'The Pause button does nothing');
  expect((await calls(page, 'prepare_report'))[1].args.request.crash_id).toBe(null);
  await expect(page.locator('#report-ready-files')).not.toContainText('Where it crashed');
});

test('Copy the ID copies the shown ID, and Start a new report clears the sent one', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await openDialog(page);
  await page.locator('#report-discord').fill('m00cat');
  await getReady(page);
  await expect(page.locator('#report-new-btn')).toBeHidden();
  await page.locator('#report-send-now-btn').click();
  await page.locator('#report-copy-id-btn').click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe('3f2a9c1e');

  await page.locator('#report-new-btn').click();
  await expect(page.locator('#report-description')).toHaveValue('');
  await expect(page.locator('#report-discord')).toHaveValue('');
  await expect(page.locator('#report-send-result')).toBeHidden();
  await expect(page.locator('#report-send-btn')).toBeDisabled();
});

test("Don't send and any change to the form throw the ready copy away", async ({ page }) => {
  await openDialog(page);
  await getReady(page);
  await page.locator('#report-dont-send-btn').click();
  await expect(page.locator('#report-ready')).toBeHidden();
  expect((await calls(page, 'discard_ready_report')).map((c) => c.args)).toEqual([{ id: ID }]);
  await expect(page.locator('#report-description')).toHaveValue('It froze on dod_anzio');

  for (const change of [
    () => page.locator('#report-description').fill('Something else'),
    () => page.locator('#report-discord').fill('m00cat'),
    () => page.locator('#report-files input').nth(1).check(),
    () => page.locator('input[name="report-where"][value="game"]').check(),
  ]) {
    await page.locator('#report-send-btn').click();
    await expect(page.locator('#report-ready')).toBeVisible();
    await change();
    await expect(page.locator('#report-ready')).toBeHidden();
  }
  expect(await calls(page, 'discard_ready_report')).toHaveLength(5);
  expect(await calls(page, 'send_ready_report')).toEqual([]);
});

test('a report that does not arrive is kept, listed, and goes on Try now', async ({ page }) => {
  await page.addInitScript((id) => {
    window.__mockInvokeHandlers.send_ready_report = () => {
      window.__waiting = [{ id, title: 'It froze on dod_anzio', written_unix_secs: 1798189200 }];
      return { status: 'not_yet', reason: 'too_many', wait_secs: 420, detail: 'x' };
    };
    window.__mockInvokeHandlers.send_waiting_report = () => { window.__waiting = []; return { status: 'sent' }; };
  }, ID);
  await openDialog(page);
  await expect(page.locator('#report-waiting')).toBeHidden();
  await getReady(page);
  await page.locator('#report-send-now-btn').click();
  await expect(page.locator('#report-send-result')).toContainText('You can try again in 7 minutes. The report is kept on this PC');
  await expect(page.locator('#report-copy-id-btn')).toBeHidden();
  await expect(page.locator('#report-waiting-list li')).toHaveCount(1);
  // The same report can't be sent a second time beside the waiting one.
  await expect(page.locator('#report-send-btn')).toBeDisabled();

  await page.locator('#report-waiting-list').getByRole('button', { name: 'Try now' }).click();
  await expect(page.locator('#report-send-result')).toContainText('Report ID 3f2a9c1e');
  await expect(page.locator('#report-waiting')).toBeHidden();
  await expect(page.locator('#report-new-btn')).toBeVisible();
});

test('a waiting report can be deleted, which frees Send for the same text', async ({ page }) => {
  await page.addInitScript((id) => {
    window.__mockInvokeHandlers.send_ready_report = () => {
      window.__waiting = [{ id, title: 'It froze', written_unix_secs: 1798189200 }];
      return { status: 'not_yet', reason: 'no_connection', wait_secs: null, detail: 'x' };
    };
  }, ID);
  await openDialog(page);
  await getReady(page);
  await page.locator('#report-send-now-btn').click();
  await page.locator('#report-waiting-list').getByRole('button', { name: 'Delete' }).click();
  await expect(page.locator('#report-waiting')).toBeHidden();
  await expect(page.locator('#report-send-btn')).toBeEnabled();
});

test('a refused report says to save it, and an error leaves it ready', async ({ page }) => {
  await openDialog(page);
  await getReady(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.send_ready_report = () => Promise.reject('disk full'); });
  await page.locator('#report-send-now-btn').click();
  await expect(page.locator('#report-progress-text')).toHaveText('The report was not sent: disk full');
  await expect(page.locator('#report-ready')).toBeVisible();

  await page.evaluate(() => { window.__mockInvokeHandlers.send_ready_report = () => ({ status: 'refused', detail: 'x' }); });
  await page.locator('#report-send-now-btn').click();
  await expect(page.locator('#report-send-result')).toContainText('Use Save report… instead');
  await expect(page.locator('#report-send-btn')).toBeEnabled();
  await expect(page.locator('#report-save-btn')).toBeEnabled();
});

test('a refused report from an earlier session is said to be gone', async ({ page }) => {
  await page.addInitScript((id) => {
    window.__waiting = [{ id, title: 'It froze', written_unix_secs: 1798189200 }];
    window.__mockInvokeHandlers.send_waiting_report = () => { window.__waiting = []; return { status: 'refused', detail: 'x' }; };
  }, ID);
  await openDialog(page);
  await page.locator('#report-waiting-list button').first().click();
  await expect(page.locator('#report-send-result')).toContainText('was not accepted and has been removed. Please report it again.');
  await expect(page.locator('#report-send-result')).not.toContainText('Save report');
  await expect(page.locator('#report-waiting')).toBeHidden();
});

test('a report that was kept before sending failed is listed and no longer ready', async ({ page }) => {
  await openDialog(page);
  await getReady(page);
  await page.evaluate((id) => {
    window.__mockInvokeHandlers.send_ready_report = () => {
      window.__waiting = [{ id, title: 'It froze', written_unix_secs: 1798189200 }];
      throw new Error('disk full');
    };
  }, ID);
  await page.locator('#report-send-now-btn').click();
  await expect(page.locator('#report-waiting-list li')).toHaveCount(1);
  await expect(page.locator('#report-ready')).toBeHidden();
  await expect(page.locator('#report-send-btn')).toBeDisabled();
});

test('a crash dump too large to send says so on its row and when the report is ready', async ({ page }) => {
  await page.addInitScript(() => {
    const prepare = window.__mockInvokeHandlers.prepare_report;
    window.__mockInvokeHandlers.prepare_report = (args) => ({ ...prepare(args), left_out: { name: 'hl.exe.5328.dmp', size_bytes: 46 * 1024 * 1024 } });
  });
  await openDialog(page);
  await expect(page.locator('#report-files li').nth(1)).toContainText('too large for Send to DoD Studio');
  await getReady(page);
  await expect(page.locator('#report-ready-left-out')).toContainText('hl.exe.5328.dmp (46.0 MB) stays on this PC');
});

test('everything is off while a report is sent', async ({ page }) => {
  await openDialog(page);
  await getReady(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.send_ready_report = () => new Promise(() => {}); });
  await page.locator('#report-send-now-btn').click();
  await expect(page.locator('#report-progress-text')).toHaveText('Sending the report…');
  for (const id of ['#report-send-now-btn', '#report-dont-send-btn', '#report-send-btn', '#report-save-btn', '#report-description', '#report-discord']) {
    await expect(page.locator(id)).toBeDisabled();
  }
});

test("Studio's start says which waiting report was sent", async ({ page }) => {
  await page.addInitScript((id) => {
    window.__mockInvokeHandlers.send_waiting_reports = () => ({ sent: [{ id, title: 'It froze', written_unix_secs: 1798189200 }], refused: [], dropped: [] });
  }, ID);
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('.toast', { hasText: /^Your report from [\d :-]+ has been sent\. Report ID 3f2a9c1e\./ })).toBeVisible();
  // The message is logged, so the user's words must not be in it.
  expect(await page.evaluate(() => JSON.stringify(window.__mockInvocations))).not.toContain('It froze');
});

test("a waiting report can't be deleted or sent again while the start is sending it", async ({ page }) => {
  await page.addInitScript((id) => {
    window.__waiting = [{ id, title: 'It froze', written_unix_secs: 1798189200 }];
    window.__mockInvokeHandlers.send_waiting_reports = () => new Promise((resolve) => {
      window.__endStart = () => { resolve({ sent: [], refused: [], dropped: [] }); };
    });
  }, ID);
  await openDialog(page);
  const buttons = page.locator('#report-waiting-list button');
  await expect(buttons).toHaveCount(2);
  for (const button of await buttons.all()) await expect(button).toBeDisabled();
  await page.evaluate(() => window.__endStart());
  for (const button of await buttons.all()) await expect(button).toBeEnabled();
});

test('Send pressed before the logs are listed still sends the ticked ones and knows its own form', async ({ page }) => {
  await page.addInitScript(() => {
    const first = window.__mockInvokeHandlers.report_files;
    window.__mockInvokeHandlers.report_files = () => new Promise((resolve) => { window.__releaseListing = () => resolve(first()); });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#report-menu-btn').click());
  await page.locator('#report-description').fill('It froze');
  await page.locator('#report-send-btn').click();
  await page.evaluate(() => window.__releaseListing());
  await expect(page.locator('#report-ready')).toBeVisible();
  expect((await calls(page, 'prepare_report'))[0].args.request.paths).toEqual(['L/activity_20261225.md']);
  await page.locator('#report-send-now-btn').click();
  await expect(page.locator('#report-send-result')).toContainText('Sent.');
  await expect(page.locator('#report-new-btn')).toBeVisible();
});

test("another report's progress is not shown as this one's", async ({ page }) => {
  await openDialog(page);
  await getReady(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.send_ready_report = () => new Promise(() => {}); });
  await page.locator('#report-send-now-btn').click();
  const line = page.locator('#report-progress-text');
  await expect(line).toHaveText('Sending the report…');
  const progress = (id) => page.evaluate((which) => window.__mockEmit('report_send_progress', { id: which, sent_bytes: 40, total_bytes: 100 }), id);
  await progress('another');
  await expect(line).toHaveText('Sending the report…');
  await progress(ID);
  await expect(line).toHaveText('Sending the report… 40%');
});
