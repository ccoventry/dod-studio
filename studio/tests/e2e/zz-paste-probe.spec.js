// Temporary: how the ways to insert text behave. Taken out before the review ends.
import { test } from './fixtures.js';

test('probe', async ({ page }) => {
  test.setTimeout(120000);
  await page.goto('/tests/e2e/text-box-menu.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  const out = await page.evaluate(() => {
    const box = document.querySelector('#lines');
    const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
    const ways = {
      insertText: (t) => document.execCommand('insertText', false, t),
      insertHTML: (t) => document.execCommand('insertHTML', false, esc(t)),
      insertHTMLbr: (t) => document.execCommand('insertHTML', false, esc(t) + (t.endsWith('\n') ? '<br class="Apple-interchange-newline">' : '')),
      insertHTMLpre: (t) => document.execCommand('insertHTML', false, `<div style="white-space:pre">${esc(t)}</div>`),
    };
    const rows = [];
    const run = (way, t) => {
      box.focus(); box.value = 'one'; box.select();
      let inputs = 0; const count = () => { inputs += 1; };
      box.addEventListener('input', count);
      const at = performance.now(); const took = ways[way](t); const ms = Math.round(performance.now() - at);
      box.removeEventListener('input', count);
      const value = box.value;
      document.execCommand('undo');
      return { way, took, ms, inputs, same: value === t, got: value.length < 60 ? JSON.stringify(value) : value.length, undone: box.value === 'one' };
    };
    for (const t of ['a\nb', 'a\nb\n', 'a\n', '\n', '\n\n  a\t b  \n\n\nc', '<b>&amp;</b>\n<br>']) {
      for (const way of Object.keys(ways)) rows.push({ t: JSON.stringify(t), ...run(way, t) });
    }
    for (const n of [250, 500, 1000, 2000]) rows.push({ n, ...run('insertText', Array(n).fill('x'.repeat(33)).join('\n')) });
    for (const n of [1000, 10000]) for (const way of ['insertHTML', 'insertHTMLbr', 'insertHTMLpre']) rows.push({ n, ...run(way, Array(n).fill('x'.repeat(33)).join('\n')) });
    return rows;
  });
  out.forEach((row) => console.log('PROBE ' + JSON.stringify(row)));
});
