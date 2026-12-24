// TEMPORARY: prints pictures of the cards to the log for the review; removed before the PR is ready.
import { test } from './fixtures.js';
import { bootWithDemos } from './sizing-data.js';

const print = (name, png) => {
  const b64 = png.toString('base64');
  for (let i = 0; i < b64.length; i += 4000) console.log(`SHOT ${name} ${i / 4000} ${b64.slice(i, i + 4000)}`);
  console.log(`SHOTEND ${name}`);
};

for (const [name, width, demo] of [['pov1000', 1000, 0], ['pov700', 700, 0], ['hltv1000', 1000, 1], ['pov420', 420, 0]]) {
  test(`shot ${name}`, async ({ page }) => {
    await page.setViewportSize({ width: 1100, height: 900 });
    await page.goto('/tests/e2e/highlight-cards.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    await page.evaluate(([w, d]) => { document.querySelector('#detail-streaks-container').style.width = `${w}px`; window.__show(d); }, [width, demo]);
    print(name, await page.locator('#detail-streaks-container').screenshot({ type: 'png' }));
  });
}
for (const [w, h] of [[1920, 1080], [1280, 720]]) {
  test(`shot shell${w}`, async ({ page }) => {
    await page.setViewportSize({ width: w, height: h });
    await bootWithDemos(page, 12);
    await page.addStyleTag({ content: '#setup-card{display:none!important}' });
    await page.locator('#master-demo-table-body tr').nth(2).click();
    print(`shell${w}`, await page.screenshot({ type: 'png' }));
  });
}
