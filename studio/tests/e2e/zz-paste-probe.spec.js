// Temporary: how long the browser's ways to insert text take. Taken out once read.
import { test } from './fixtures.js';

test('probe', async ({ page }) => {
  test.setTimeout(120000);
  await page.goto('/tests/e2e/text-box-menu.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  for (const [way, n] of [['insertHTML', 1000], ['insertHTML', 10000], ['insertText', 250], ['insertText', 500], ['insertText', 1000], ['insertText', 2000]]) {
    const row = await page.evaluate(([command, count]) => {
      const box = document.querySelector('#lines');
      box.focus(); box.value = 'one'; box.select();
      let inputs = 0; const heard = () => { inputs += 1; };
      box.addEventListener('input', heard);
      const at = performance.now();
      const took = document.execCommand(command, false, Array(count).fill('x'.repeat(33)).join('\n'));
      const ms = Math.round(performance.now() - at);
      box.removeEventListener('input', heard);
      return { command, count, took, ms, inputs, length: box.value.length };
    }, [way, n]);
    console.log('PROBE ' + JSON.stringify(row));
  }
});
