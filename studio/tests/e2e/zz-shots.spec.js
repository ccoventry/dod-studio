// TEMPORARY: prints pictures of the question to the log; removed before the PR is reviewed.
import { test, expect } from './fixtures.js';
import { bootWithDemos } from './sizing-data.js';

const print = (name, png) => {
  const b64 = png.toString('base64');
  for (let i = 0; i < b64.length; i += 4000) console.log(`SHOT ${name} ${i / 4000} ${b64.slice(i, i + 4000)}`);
  console.log(`SHOTEND ${name}`);
};

test('shot shell', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await bootWithDemos(page, 12);
  await page.addStyleTag({ content: '#setup-card{display:none!important}' });
  await page.locator('#master-demo-table-body tr').nth(2).click();
  await page.evaluate(async () => {
    const MB = 1024 ** 2;
    const dir = 'G:\\My Drive\\DoD demos';
    const demos = [[`${dir}\\carp8.6draftharryaxis.dem`, 84], [`${dir}\\KTP S8\\ktps8w1-harrington-m00cat.dem`, 61.4], [`${dir}\\KTP S8\\ktps8w1-harrington-h2-m00cat.dem`, 57.9]]
      .map(([path, mb]) => ({ path, bytes: mb * MB }));
    const { askLocalCopies, showCopyProgress } = await import('/src/local_copies_dialog.js');
    window.__shot = { showCopyProgress };
    askLocalCopies({
      demos, folder: 'C:\\Games\\Half-Life\\dod', pickFolder: async () => null,
      roomOf: async () => ({ exists: true, on_google_drive: false, free_bytes: 212.4 * 1024 * MB, needed_bytes: 203.3 * MB, headroom_bytes: 1024 * MB }),
    });
  });
  await expect(page.locator('#local-copies-copy-btn')).toBeEnabled();
  print('question', await page.screenshot({ type: 'png' }));
  await page.click('#local-copies-copy-btn');
  await page.evaluate(() => {
    const MB = 1024 ** 2;
    window.__shot.showCopyProgress(3, { onCancel() {} })
      .update({ step: 'copying', file: 'ktps8w1-harrington-m00cat.dem', demo: 2, demos: 3, done_bytes: 118.2 * MB, total_bytes: 203.3 * MB });
  });
  print('progress', await page.locator('.local-copies-content').screenshot({ type: 'png' }));
});
