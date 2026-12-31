// The new look's highlights, the right side of the Demos page (highlights_side.js), which
// is only for choosing them: the open demo's whole name and what can be done with it, a
// line per highlight with what opens under it, and the way to the Clips page. The list
// beside it is new-demos-list.spec.js's, and what happens to a clip new-clips-page.spec.js's.
import { test, expect } from './fixtures.js';
import { openMenu } from './new-clips-page-data.js';
import { bootList } from './new-demos-list-data.js';
import { NAMES, PLAYERS, bootSide, makeCopies, makeDemos, makeHalf, openDemo } from './new-highlights-side-data.js';

const side = (page) => page.locator('#detail-pane');
const lines = (page) => page.locator('#detail-streaks-list .highlights-item');
const facts = (page) => side(page).locator('.highlights-facts');
const foot = (page) => side(page).locator('.highlights-foot');
const arrow = (line) => line.locator('.highlights-arrow');
const mark = (line, word) => line.getByRole('group', { name: 'Review' }).getByRole('button', { name: word });
const chosen = (line) => line.getByRole('group', { name: 'Review' }).locator('[aria-pressed="true"]');
const card = (page, name) => page.locator('.demo-card').filter({ hasText: name });
const toast = (page) => page.locator('.toast').last();
const onClips = (page) => expect(page.locator('.shell-item[data-page="clips"]')).toHaveAttribute('aria-current', 'page');

/** The game's word on the open demo's highlight `n` in a review: its mark, and the note typed there. */
async function answer(page, { n, verdict, note }) {
  const [demo] = makeDemos();
  const { player_index, kills } = demo.streaks[n];
  const key = `${demo.path}#${player_index}#${kills[0][0]}#${kills.at(-1)[0]}`;
  const range = { demo: demo.path, key, from: 1, to: kills.length };
  await page.evaluate(([said, edit]) => {
    if (edit) window.__mockEmit('review_event', edit);
    window.__mockEmit('review_event', said);
  }, [{ kind: 'answer', verdict, note, ...range }, note && { kind: 'edit', note, ...range }]);
}

/** The words of `line` with less than 4.5 to 1 between them and what is behind them. */
const faint = (line) => line.evaluate((item) => {
  const rgb = (text) => text.match(/[\d.]+/g).map(Number);
  const light = ([r, g, b]) => [r, g, b].map((c) => c / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
    .reduce((sum, c, i) => sum + c * [0.2126, 0.7152, 0.0722][i], 0);
  const parents = (el) => (el ? [el, ...parents(el.parentElement)] : []);
  return [...item.querySelectorAll('*')].filter((el) => el.checkVisibility() && [...el.childNodes].some((n) => n.nodeType === 3 && n.data.trim())).flatMap((el) => {
    const behind = parents(el).map((p) => rgb(getComputedStyle(p).backgroundColor)).find((c) => c.length === 3 || c[3] > 0);
    const [high, low] = [light(rgb(getComputedStyle(el).color)), light(behind)].sort((a, b) => b - a);
    const seen = parents(el).every((p) => getComputedStyle(p).opacity === '1');
    return seen && (high + 0.05) / (low + 0.05) >= 4.5 ? [] : [`${el.className}: ${el.textContent}`];
  });
});

/** What in the lines runs past its line, sits over another part, or is cut. */
const problems = (page) => lines(page).evaluateAll((all) => all.flatMap((line, n) => {
  const box = line.getBoundingClientRect();
  const past = [...line.querySelectorAll('*')].filter((el) => el.getBoundingClientRect().right > box.right + 1);
  const parts = [...line.firstElementChild.children].filter((el) => el.getBoundingClientRect().height > 0);
  const over = parts.flatMap((a, i) => parts.slice(i + 1).filter((b) => {
    const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
    return p.left < q.right - 1 && q.left < p.right - 1 && p.top < q.bottom - 1 && q.top < p.bottom - 1;
  }).map((b) => `${a.className} over ${b.className}`));
  const cut = [...line.querySelectorAll('button')].filter((el) => el.clientWidth && el.scrollWidth > el.clientWidth + 1);
  return [...past.map((el) => `${el.getAttribute('class')} past the edge`), ...over, ...cut.map((el) => `${el.className} cut`)].map((what) => `line ${n + 1}: ${what}`);
}));

for (const [width, height] of [[1440, 900], [1000, 700], [800, 600]]) {
  test(`the open demo's name is whole and nothing is cut, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootSide(page, { match: makeCopies()[1] });
    await expect(side(page).getByRole('heading', { name: NAMES.AVALANCHE })).toBeVisible();
    await expect(foot(page).getByRole('button', { name: 'Add it' })).toBeVisible();
    await expect(facts(page)).toHaveText('m00cat · dod_avalanche · 24:30 · 6 highlights');
    for (const name of [NAMES.AVALANCHE, NAMES.HLTV]) {
      await openDemo(page, name);
      await expect(side(page).locator('.highlights-title')).toHaveText(name);
      expect(await problems(page)).toEqual([]);
      // Open, too.
      for (const n of [0, 1, 2]) await arrow(lines(page).nth(n)).click();
      expect(await problems(page)).toEqual([]);
      // Both sides fit in the window, with nothing to scroll to sideways.
      const wide = await page.evaluate(() => ['#main-content-split', '#pane-details-config', '#detail-pane']
        .filter((id) => { const el = document.querySelector(id); return el.scrollWidth > el.clientWidth + 1; }));
      expect(wide).toEqual([]);
      const cut = await page.locator('.highlights-header *, .highlights-foot *')
        .evaluateAll((all) => all.filter((el) => el.clientWidth && (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)).map((el) => el.outerHTML.slice(0, 80)));
      expect(cut).toEqual([]);
      const edge = await side(page).evaluate((el) => el.getBoundingClientRect().right);
      expect(edge).toBeLessThanOrEqual(width);
    }
  });
}

test('a highlight is one line: what it is, Watch, three marks and an arrow', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  await bootSide(page);
  await expect(lines(page)).toHaveCount(6);
  // The word that isn't there is no stop for the Tab key either.
  await expect(lines(page).nth(4).locator('.highlights-state-word')).toHaveCSS('display', 'none');
  await expect(lines(page).nth(2).getByRole('group', { name: 'Review, highlight 3', exact: true })).toBeVisible();
  const first = lines(page).first();
  await expect(first.locator('.highlights-what')).toHaveText(/^3:20\s*\S+.*Thompson ×4$/);
  // What a line has to press, and nothing that is kept out of sight.
  await expect(first.locator('button, input, select, textarea')).toHaveCount(6);
  await expect(first.getByRole('button')).toHaveText(['Rendered', '▶ Watch', 'Keep', 'Maybe', 'Skip', '']);
  await expect(first.getByRole('button', { name: 'Watch highlight 1 in the game' })).toBeVisible();
  await expect(side(page).getByRole('checkbox')).toHaveCount(0);
  // Lines with nothing more to say are as low as their badge.
  expect((await lines(page).nth(4).boundingBox()).height).toBeLessThan(64);
  // Its tags and its note are words under it.
  const second = lines(page).nth(1);
  await expect(second.locator('.highlight-tag')).toHaveText(['Double kill', 'Wallshot', 'Noscope', '2 HS']);
  await expect(second.locator('.highlight-tag').first()).toHaveCSS('border-top-width', '0px');
  await expect(second.locator('.highlights-note')).toHaveText('Through the doorway, then the flag');
  // No line is taller than it has words for: the longest list is all in sight.
  await expect(lines(page).last()).toBeInViewport();
});

test('a damaged demo with a whole copy in the project says so, and Switch brings the work to it, with Undo (#1584)', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootSide(page, { demos: makeCopies(), name: NAMES.DAMAGED, scanned: true });
  await page.evaluate(() => { window.__mockInvokeHandlers.changed_demos = () => []; });
  const notice = side(page).locator('.highlights-better');
  const review = side(page).locator('.highlights-review');
  await expect(side(page).getByRole('status').filter({ hasText: 'This copy is damaged after 10:00. The good one is' })).toHaveCount(1);
  await expect(notice).toContainText('This copy is damaged after 10:00.');
  await expect(notice).toContainText('The good one is kalt_full.dem, 38:00, in E:/old league');
  // It says the damage, so today's warning isn't there twice; the card keeps its Repair.
  await expect(side(page).locator('.detail-damage-warning')).toBeHidden();
  await expect(card(page, NAMES.DAMAGED)).toContainText('Better copy in the project');
  await expect(card(page, 'kalt_full.dem')).not.toContainText('Better copy');
  expect(await notice.evaluate((el) => [el, ...el.querySelectorAll('*')].filter((n) => n.scrollWidth > n.clientWidth + 1 && n.clientWidth).length)).toBe(0);
  // A mark leaves the notice where it is, with its focus.
  await notice.getByRole('button', { name: 'Keep this one' }).focus();
  await page.evaluate(() => [...document.querySelectorAll('.highlights-item button')].find((b) => b.textContent === 'Maybe').click());
  await expect(notice.getByRole('button', { name: 'Keep this one' })).toBeFocused();

  // Refused while the other copy's file is gone, and the button is there to press again.
  await page.evaluate(() => { window.__mockInvokeHandlers.files_exist = ({ paths }) => paths.map(() => false); });
  await notice.getByRole('button', { name: 'Switch to it' }).click();
  await expect(toast(page)).toContainText('Nothing was switched: the file of kalt_full.dem is gone');
  await expect(notice.getByRole('button', { name: 'Switch to it' })).toBeFocused();
  await page.evaluate(() => { window.__mockInvokeHandlers.files_exist = ({ paths }) => paths.map(() => true); });

  await notice.getByRole('button', { name: 'Switch to it' }).click();
  await expect(side(page).locator('.highlights-title')).toHaveText('kalt_full.dem');
  await expect(review).toBeFocused();
  await expect(page.locator('.demo-card')).toHaveCount(1);
  await expect(lines(page).first().locator('.highlights-note')).toHaveText('Three on the bridge');
  await expect(chosen(lines(page).first())).toHaveText('Maybe');
  await expect(notice).toHaveCount(0);
  await expect(toast(page)).toContainText('Switched to kalt_full.dem. It has 1 more highlight. Your 1 mark and 1 note came along.');

  await toast(page).getByRole('button', { name: 'Undo' }).click();
  await expect(side(page).locator('.highlights-title')).toHaveText(NAMES.DAMAGED);
  await expect(page.locator('.demo-card')).toHaveCount(2);
  await notice.getByRole('button', { name: 'Keep this one' }).click();
  await expect(notice).toHaveCount(0);
  await expect(review).toBeFocused();
  await expect(side(page).locator('.detail-damage-warning')).toBeVisible();
  await expect(card(page, NAMES.DAMAGED)).not.toContainText('Better copy');
});

test('a better copy whose file went missing takes its notice along at Switch, and the damage warning is back', async ({ page }) => {
  await bootSide(page, { demos: makeCopies(), name: NAMES.DAMAGED, scanned: true });
  const notice = side(page).locator('.highlights-better');
  await expect(side(page).locator('.detail-damage-warning')).toBeHidden();
  await page.evaluate(() => {
    const isGone = (path) => path.includes('kalt_full');
    window.__mockInvokeHandlers.files_exist = ({ paths }) => paths.map((path) => !isGone(path));
    window.__mockInvokeHandlers.locate_missing_demos = ({ demos }) => demos.filter((d) => isGone(d.path)).map((d) => ({ path: d.path, candidate: null }));
  });
  // The files are looked at on the window's focus, at most every few seconds.
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await expect(card(page, 'kalt_full.dem')).toHaveClass(/demo-card-gone/, { timeout: 500 });
  }).toPass();
  await notice.getByRole('button', { name: 'Switch to it' }).click();
  await expect(toast(page)).toContainText("Nothing was switched: the project doesn't have a better copy of this demo any more.");
  await expect(notice).toHaveCount(0);
  await expect(side(page).locator('.detail-damage-warning')).toBeVisible();
});

test('the arrow opens its kills, which of them to clip, and the note, where they stand', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(3);
  await expect(arrow(line)).toHaveAttribute('aria-expanded', 'false');
  await arrow(line).click();
  await expect(arrow(line)).toHaveAttribute('aria-expanded', 'true');
  await expect(arrow(line)).toBeFocused();
  await expect(line.getByRole('group', { name: 'Highlight 4', exact: true })).toBeVisible();
  const kills = line.getByRole('list', { name: 'Kills' }).getByRole('listitem');
  await expect(kills).toHaveText(['11:05K98', '11:08Stick', '11:08Stick', '11:14Spade', '11:17Luger', '11:21K98', '11:21K98']);
  const [from, to] = ['First kill', 'Last kill'].map((name) => line.getByRole('spinbutton', { name }));
  await expect(from).toHaveValue('1');
  await expect(to).toHaveValue('7');
  // The reset has its place before there is something to reset.
  const reset = line.locator('.kr-reset-btn');
  await expect(reset).toBeHidden();
  const place = await line.getByRole('textbox', { name: 'Note' }).boundingBox();
  await from.fill('2');
  await from.press('Tab');
  await expect(reset).toBeVisible();
  expect((await line.getByRole('textbox', { name: 'Note' }).boundingBox()).x).toBe(place.x);
  await expect(to).toBeFocused();
  await to.fill('6');
  await to.press('Tab');
  await expect(line.locator('.highlights-kill-out')).toHaveText(['11:05K98Outside the kills to clip', '11:21K98Outside the kills to clip']);
  await expect(line.locator('.highlights-cut')).toHaveText('Kills 2–6 of 7');
  await line.getByRole('button', { name: /reset/i }).click();
  await expect(line.locator('.highlights-kill-out')).toHaveCount(0);
  await expect(line.locator('.highlights-cut')).toBeHidden();
  await expect(from).toBeFocused();
  // The note is typed there, and read on the line once it is closed.
  const note = line.getByRole('textbox', { name: 'Note' });
  await note.click();
  await page.keyboard.type('Across the bridge');
  await expect(note).toBeFocused();
  await expect(line.locator('.highlights-note')).toBeHidden();
  await arrow(line).click();
  await expect(line.locator('.highlights-open')).toHaveCount(0);
  await expect(line.locator('.highlights-note')).toHaveText('Across the bridge');
  // A press anywhere on the line opens it too, and one on the note goes to its box.
  await line.locator('.highlights-badge').click();
  await expect(line.locator('.highlights-open')).toHaveCount(1);
  await line.locator('.highlights-line').click({ position: { x: 4, y: 4 } });
  await expect(line.locator('.highlights-open')).toHaveCount(0);
  await line.locator('.highlights-note').click();
  await expect(note).toBeFocused();
  await expect(note).toHaveValue('Across the bridge');
  await line.locator('.highlights-time').click();
  await expect(line.locator('.highlights-open')).toHaveCount(0);
  // One left open is open when its demo is opened again.
  await arrow(line).click();
  await openDemo(page, NAMES.HLTV);
  await openDemo(page, NAMES.AVALANCHE);
  await expect(page.locator('.highlights-open')).toHaveCount(1);
});

test('what can be pressed on a line does not open it, nor does selecting its words', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(4);
  await mark(line, 'Keep').click();
  const words = await line.locator('.highlights-weapons').boundingBox();
  await page.mouse.move(words.x + 1, words.y + words.height / 2);
  await page.mouse.down();
  await page.mouse.move(words.x + 40, words.y + words.height / 2, { steps: 5 });
  await page.mouse.up();
  expect(await page.evaluate(() => String(window.getSelection()))).toMatch(/\w/);
  await expect(line.locator('.highlights-open')).toHaveCount(0);
  await expect(line.locator('.highlights-line')).toHaveCSS('cursor', 'pointer');
});

test('the hint over the highlights is there until the first was opened, and never again', async ({ page }) => {
  await bootSide(page);
  const hint = page.locator('.highlights-open-hint');
  await expect(hint).toHaveText('Click a highlight to see more');
  await expect(hint).toBeVisible();
  await lines(page).nth(0).locator('.highlights-time').click();
  await expect(hint).toBeHidden();
  await openDemo(page, NAMES.HLTV);
  await expect(hint).toBeHidden();
});

// The take keeps the kills it was captured with, so the line says that it isn't up to date.
test('a captured highlight whose kills are changed says so beside its status, until they are put back', async ({ page }) => {
  const demos = makeDemos();
  demos[0].streaks[1].capturedRange = { start: 0, end: 2 };
  await bootSide(page, { demos });
  const line = lines(page).nth(1);
  const since = line.locator('.highlights-changed-since');
  await expect(line.locator('.highlights-state-word')).toHaveText('Captured');
  await expect(since).toBeHidden();
  await arrow(line).click();
  const last = line.getByRole('spinbutton', { name: 'Last kill' });
  await last.fill('2');
  await last.press('Tab');
  await expect(since).toHaveText('changed since');
  await expect(since).toHaveAttribute('title', /1–3/);
  await arrow(line).click();
  await expect(since).toBeVisible();
  await expect(lines(page).nth(0).locator('.highlights-changed-since')).toBeHidden();
  await arrow(line).click();
  await line.getByRole('button', { name: /reset/i }).click();
  await expect(since).toBeHidden();
});

test('Keep, Maybe and Skip are one press each, and a press on the chosen one clears it', async ({ page }) => {
  await bootSide(page);
  const line = (n) => lines(page).nth(n);
  const counts = card(page, NAMES.AVALANCHE).locator('.demo-card-who');
  await expect(chosen(line(0))).toHaveText('Keep');
  await expect(chosen(line(0))).toHaveCSS('text-decoration-line', 'underline');
  const colour = (word) => mark(line(0), word).evaluate((el) => getComputedStyle(el).color);
  expect(await colour('Keep')).not.toBe(await colour('Skip'));
  await expect(chosen(line(4))).toHaveCount(0);
  const before = await counts.textContent();
  // The line stays where it is.
  const top = (await line(4).boundingBox()).y;
  await mark(line(4), 'Maybe').click();
  await expect(chosen(line(4))).toHaveText('Maybe');
  expect((await line(4).boundingBox()).y).toBeCloseTo(top, 0);
  await expect(counts).not.toHaveText(before);
  await mark(line(4), 'Keep').click();
  await expect(chosen(line(4))).toHaveText('Keep');
  await mark(line(4), 'Keep').click();
  await expect(chosen(line(4))).toHaveCount(0);
  await expect(counts).toHaveText(before);
  // A double click is one press.
  await mark(line(4), 'Maybe').dblclick();
  await expect(chosen(line(4))).toHaveText('Maybe');
  // By the keyboard, which keeps its place.
  await mark(line(1), 'Keep').focus();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await expect(mark(line(1), 'Skip')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(chosen(line(1))).toHaveText('Skip');
  await expect(mark(line(1), 'Skip')).toBeFocused();
  await page.keyboard.press('Space');
  await expect(chosen(line(1))).toHaveCount(0);
});

test('a Keep or a Maybe is a clip at once, and the way to it opens the Clips page on it', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(4);
  await expect(foot(page)).toContainText('4 from this demo are there.');
  await mark(line, 'Keep').click();
  await expect(foot(page)).toContainText('5 from this demo are there.');
  // Its mark says it, so there is no second word for it.
  await expect(line.locator('.highlights-state-word')).toBeHidden();
  await arrow(line).click();
  await line.getByRole('button', { name: 'Open in Clips' }).click();
  await onClips(page);
  // The Maybe with nothing done about it is under a tab of its own.
  await expect(page.locator('.clip-item')).toHaveCount(4);
  await expect(page.locator('.clip-item.clip-is-open')).toContainText('Garand ×2');
  await page.locator('.shell-item[data-page="demos"]').click();
  await arrow(lines(page).nth(2)).click();
  await lines(page).nth(2).getByRole('button', { name: 'Open in Clips' }).click();
  await onClips(page);
  await expect(page.locator('.clips-tab-maybe')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.clip-item')).toHaveCount(1);
  await expect(page.locator('.clip-item.clip-is-open')).toContainText('MP40 ×3');
  // A captured one's word goes there too.
  await page.locator('.shell-item[data-page="demos"]').click();
  await lines(page).nth(1).getByRole('button', { name: 'Captured' }).click();
  await onClips(page);
  await page.locator('.shell-item[data-page="demos"]').click();
  await foot(page).getByRole('button', { name: 'Open Clips' }).click();
  await onClips(page);
});

test('one with no mark can be ticked for the next capture, and unticked again', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(4);
  await arrow(line).click();
  await line.getByRole('button', { name: 'Tick for capture' }).click();
  await expect(line.locator('.highlights-state')).toHaveText('In Clips');
  await expect(line.locator('.highlights-clip-line')).toContainText('Ticked for the next capture, on the Clips page.');
  await expect(chosen(line)).toHaveCount(0);
  await expect(line.getByRole('button', { name: 'Open in Clips' })).toBeFocused();
  await expect(foot(page)).toContainText('5 from this demo');
  await line.getByRole('button', { name: 'Untick' }).click();
  await expect(line.locator('.highlights-state-word')).toBeHidden();
  await expect(line.getByRole('button', { name: 'Tick for capture' })).toBeFocused();
  // A note makes it a clip, and it can still be ticked here.
  await line.getByRole('textbox', { name: 'Note' }).fill('Across the bridge');
  await expect(line.getByRole('button', { name: 'Open in Clips' })).toBeVisible();
  await line.getByRole('button', { name: 'Tick for capture' }).click();
  await expect(line.locator('.highlights-clip-line')).toContainText('Ticked for the next capture');
  await line.getByRole('button', { name: 'Untick' }).click();
  await expect(line.getByRole('button', { name: 'Tick for capture' })).toBeVisible();
  // A skipped one says why it can't be.
  const skip = lines(page).nth(5);
  await arrow(skip).click();
  await expect(skip.getByRole('button', { name: 'Tick for capture' })).toBeHidden();
  await expect(skip.locator('.highlights-clip-line')).toContainText('Marked Skip, so it can\'t be captured.');
});

test('Tick all for capture is in the ⋯, says how many, and leads to them', async ({ page }) => {
  await bootSide(page);
  const tickAll = async () => {
    await side(page).locator('.highlights-more').click();
    await page.locator('.context-menu-item').filter({ hasText: 'Tick all for capture' }).click();
  };
  await tickAll();
  // All but the one marked Skip and the one ticked already.
  await expect(toast(page)).toContainText('Ticked 4 highlights for capture, on the Clips page.');
  await expect(chosen(lines(page).nth(4))).toHaveCount(0);
  await expect(lines(page).nth(4).locator('.highlights-state')).toHaveText('In Clips');
  // Undo takes back its own ticks, and not the one from before.
  await toast(page).getByRole('button', { name: 'Undo' }).click();
  await expect(lines(page).nth(4).locator('.highlights-state-word')).toBeHidden();
  await expect(foot(page)).toContainText('4 from this demo');
  await tickAll();
  await tickAll();
  await expect(toast(page)).toContainText('They were all ticked for capture already');
  await toast(page).getByRole('button', { name: 'Open Clips' }).click();
  await onClips(page);
  await expect(page.locator('.clip-item')).toHaveCount(5);
  await expect(page.locator('.clip-item input[type="checkbox"]:checked')).toHaveCount(5);
});

test('a line says what was changed about it elsewhere', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(4);
  await arrow(line).click();
  await line.getByRole('button', { name: 'Tick for capture' }).click();
  await line.getByRole('button', { name: 'Open in Clips' }).click();
  await onClips(page);
  await page.locator('.clip-item').filter({ hasText: 'Garand ×2' }).getByRole('checkbox').uncheck();
  await page.locator('.shell-item[data-page="demos"]').click();
  await expect(line.locator('.highlights-state-word')).toBeHidden();
  await expect(line.getByRole('button', { name: 'Tick for capture' })).toBeVisible();
  // A Keep answered No in the game.
  await answer(page, { n: 2, verdict: 'no' });
  await expect(chosen(lines(page).nth(2))).toHaveText('Skip');
  await expect(lines(page).nth(2).locator('.highlights-state-word')).toBeHidden();
  await expect(foot(page)).toContainText('3 from this demo');
});

test('a note being typed goes on while the game answers for others, and the arrows stay in it', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(4);
  await arrow(line).click();
  const note = line.getByRole('textbox', { name: 'Note' });
  await note.click();
  await page.keyboard.type('Across the ');
  // With a note it is a clip. The foot's words are left as they are after that: written
  // again, they would be read out again.
  await expect(foot(page)).toContainText('5 from this demo');
  const said = await foot(page).locator('p').evaluateHandle((p) => p.firstChild);
  await answer(page, { n: 0, verdict: 'maybe' });
  await expect(chosen(lines(page).nth(0))).toHaveText('Maybe');
  await expect(note).toBeFocused();
  expect(await said.evaluate((node) => node.isConnected)).toBe(true);
  await page.keyboard.type('bridge');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowUp');
  await expect(note).toBeFocused();
  await expect(note).toHaveValue('Across the bridge');
  await expect(side(page).locator('.highlights-title')).toHaveText(NAMES.AVALANCHE);
  // So does a kill number that isn't entered yet, and the focus on a mark.
  const last = line.getByRole('spinbutton', { name: 'Last kill' });
  await last.fill('1');
  await answer(page, { n: 0, verdict: 'yes' });
  await expect(chosen(lines(page).nth(0))).toHaveText('Keep');
  await expect(last).toHaveValue('1');
  await mark(line, 'Maybe').focus();
  await answer(page, { n: 0, verdict: 'maybe' });
  await expect(chosen(lines(page).nth(0))).toHaveText('Maybe');
  await expect(mark(line, 'Maybe')).toBeFocused();
  // One the game wrote for this highlight is in its box.
  await answer(page, { n: 4, verdict: 'yes', note: 'From the game' });
  await expect(note).toHaveValue('From the game');
});

test('a press right after typing does what it was on', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(1);
  const demos = () => page.locator('.shell-item[data-page="demos"]').click();
  await arrow(line).click();
  await line.getByRole('textbox', { name: 'Note' }).fill('Typed, and the box not left');
  await line.getByRole('button', { name: 'Captured' }).click();
  await onClips(page);
  await demos();
  await line.getByRole('spinbutton', { name: 'First kill' }).fill('2');
  await line.getByRole('button', { name: 'Open in Clips' }).click();
  await onClips(page);
  await demos();
  await expect(line.locator('.highlights-cut')).toHaveText('Kills 2–3 of 3');
  await expect(line.getByRole('textbox', { name: 'Note' })).toHaveValue('Typed, and the box not left');
});

test('Undo of Tick all leaves a project opened since alone', async ({ page }) => {
  await bootSide(page);
  const dot = page.locator('.shell-unsaved-dot');
  await side(page).locator('.highlights-more').click();
  await page.locator('.context-menu-item').filter({ hasText: 'Tick all for capture' }).click();
  await expect(dot).toBeVisible();
  const undo = await toast(page).getByRole('button', { name: 'Undo' }).elementHandle();
  await page.evaluate(() => document.querySelector('#load-project-btn').click());
  await page.locator('#unsaved-changes-discard-btn').click();
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect(dot).toBeHidden();
  await undo.evaluate((btn) => btn.click());
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.filter((i) => i.cmd === 'log_frontend_event').map((i) => i.args.message).join())).toContain('Tick all for capture undone, 0 ticks.');
  await expect(dot).toBeHidden();
});

test('Watch is there again after a start that ended while another demo was open', async ({ page }) => {
  await bootSide(page);
  const watch = lines(page).first().locator('.highlights-watch');
  await page.evaluate(async () => {
    const { setTryBusy } = await import('/src/watch_in_game_logic.js');
    window.__busy = (on) => {
      setTryBusy(on);
      document.querySelectorAll('.streak-try-btn').forEach((btn) => { btn.disabled = on; });
    };
    window.__busy(true);
  });
  await expect(watch).toBeDisabled();
  await openDemo(page, NAMES.NONE);
  await page.evaluate(() => window.__busy(false));
  await openDemo(page, NAMES.AVALANCHE);
  await expect(watch).toBeEnabled();
});

/** The open demo with `times` its highlights: more lines than the window holds. */
function longDemo(times, more = {}) {
  const [demo] = makeDemos();
  const later = (s, secs) => ({ ...s, ...more, kills: s.kills.map(([tick, time, weapon]) => [tick + secs * 100, time + secs, weapon]) });
  return { ...demo, streaks: Array.from({ length: times }, (_, i) => demo.streaks.map((s) => later(s, i * 1000))).flat() };
}

// An HLTV demo's Player box stays on top as the bottom line does below.
const HLTV = { is_pov: false, local_player_index: null, recorder_id: null, recorder_name: null };
for (const [width, height, kind, more] of [[1440, 700, 'a POV', {}], [800, 600, 'an HLTV', HLTV]]) {
  test(`Tab goes by where things stand in ${kind} demo, and what it reaches is in sight, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootSide(page, { demos: [{ ...longDemo(2), ...more }], match: makeCopies()[1] });
    await expect(lines(page)).toHaveCount(12);
    await expect(foot(page).getByRole('button', { name: /^Add/ })).toBeVisible();
    await arrow(lines(page).nth(1)).click();
    await side(page).locator('.highlights-more').focus();
    /** Where the focus is: its line, its place in that line, and whether what stays on top or below covers it. */
    const at = () => page.evaluate(() => {
      const el = document.activeElement;
      const box = el.getBoundingClientRect();
      const line = el.closest('.highlights-line');
      const from = line?.getBoundingClientRect() ?? { top: 0, left: 0 };
      const bar = document.querySelector('.highlight-list-bar');
      const top = bar?.checkVisibility() && !bar.contains(el) && el.closest('.highlights-item')
        ? bar.getBoundingClientRect().bottom : document.querySelector('#pane-details-config').getBoundingClientRect().top;
      return {
        what: `${el.className} ${el.closest('.highlights-item')?.querySelector('.highlights-number').textContent ?? ''}`,
        line: [...document.querySelectorAll('.highlights-line')].indexOf(line),
        left: box.left - from.left, middle: box.top + box.height / 2 - from.top, height: box.height,
        clear: box.bottom <= document.querySelector('.highlights-foot').getBoundingClientRect().top && box.top >= top,
        foot: !!el.closest('.highlights-foot'),
      };
    });
    const stops = [];
    for (let i = 0; i < 100; i += 1) {
      await page.keyboard.press('Tab');
      const stop = await at();
      if (stop.foot) break;
      stops.push(stop);
    }
    expect(stops.filter(({ line }) => line === 11).length).toBeGreaterThan(4);
    expect(stops.filter(({ clear }) => !clear).map(({ what }) => what)).toEqual([]);
    // Within a line: on along the row, or down to the next one.
    const back = stops.filter((stop, i) => {
      const before = stops[i - 1];
      if (stop.line < 0 || before?.line !== stop.line) return false;
      const sameRow = Math.abs(stop.middle - before.middle) < before.height / 2;
      return sameRow ? stop.left < before.left : stop.middle < before.middle;
    });
    expect(back.map(({ what }) => what)).toEqual([]);
    // And back up, past the top of the window.
    for (const { what } of stops.slice(-45).reverse()) {
      await page.keyboard.press('Shift+Tab');
      const stop = await at();
      expect(stop.what).toBe(what);
      expect(stop.clear, what).toBe(true);
    }
  });
}

/** What a focused box's outline takes around it (highlights_side.css). */
const RING_PX = 3;

for (const [kind, notes] of [['an empty', ''], ['a long', 'One\nTwo\nThree\nFour\nFive']]) {
  test(`Tab onto ${kind} note's box brings all of it over the bottom line`, async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 600 });
    await bootSide(page, { demos: [longDemo(2, { notes })] });
    const line = lines(page).nth(5);
    await arrow(line).click();
    const note = line.getByRole('textbox', { name: 'Note' });
    await line.getByRole('spinbutton', { name: 'Last kill' }).focus();
    const under = () => note.evaluate((box) => Math.round(box.getBoundingClientRect().bottom - document.querySelector('.highlights-foot').getBoundingClientRect().top));
    // Its first row in sight over the line, and its lower edge under it.
    await note.evaluate((box) => {
      const top = document.querySelector('.highlights-foot').getBoundingClientRect().top;
      document.querySelector('#pane-details-config').scrollTop += box.getBoundingClientRect().top + 24 - top;
    });
    expect(await under()).toBeGreaterThan(0);
    await page.keyboard.press('Tab');
    await expect(note).toBeFocused();
    expect(await under()).toBeLessThanOrEqual(-RING_PX);
  });
}

test('a note opened by its words has its whole box over the bottom line', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootSide(page, { demos: [longDemo(2, { notes: 'Through the doorway' })] });
  const line = lines(page).nth(5);
  const note = line.getByRole('textbox', { name: 'Note' });
  const under = () => note.evaluate((box) => Math.round(box.getBoundingClientRect().bottom - document.querySelector('.highlights-foot').getBoundingClientRect().top));
  // Scrolled so that the box will open with its lower half under the line.
  await arrow(line).click();
  await page.locator('#pane-details-config').evaluate((pane, by) => { pane.scrollTop += by; }, await under() - 15);
  expect(await under()).toBe(15);
  await arrow(line).click();
  await line.locator('.highlights-note').click();
  await expect(note).toBeFocused();
  expect(await under()).toBeLessThanOrEqual(-RING_PX);
});

test('another demo opens at its top, from the list and from a clip', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 600 });
  const [first, name] = [longDemo(2), 'second_half_anzio.dem'];
  const second = { ...first, path: `D:/demos/${name}`, name, file_key: name, streaks: first.streaks.slice(6) };
  await bootSide(page, { demos: [{ ...first, streaks: first.streaks.slice(0, 6) }, second] });
  const pane = page.locator('#pane-details-config');
  const scrolled = () => pane.evaluate((el) => el.scrollTop);
  const scroll = async () => {
    await pane.evaluate((el) => { el.scrollTop = 60; });
    expect(await scrolled()).toBe(60);
  };
  await scroll();
  // The same demo is where it was left.
  await page.locator('.shell-item[data-page="clips"]').click();
  await page.locator('.shell-item[data-page="demos"]').click();
  await expect.poll(scrolled).toBe(60);
  await openDemo(page, name);
  await expect.poll(scrolled).toBe(0);
  await openDemo(page, NAMES.AVALANCHE);
  await scroll();
  await page.locator('.shell-item[data-page="clips"]').click();
  await openMenu(page.locator('.clip-item').filter({ has: page.locator(`.clip-name[title="${name}"]`) }).first());
  await page.locator('.context-menu-item').filter({ hasText: 'Show in Demos' }).click();
  await expect(side(page).locator('.highlights-title')).toHaveText(name);
  await expect.poll(scrolled).toBe(0);
});

test('the page keeps room for its bottom line as the window grows', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 700 });
  await bootSide(page);
  const heights = () => page.evaluate(() => [
    document.querySelector('#pane-details-config').style.getPropertyValue('--highlights-foot'), `${document.querySelector('.highlights-foot').offsetHeight}px`,
  ]);
  const [, low] = await heights();
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect.poll(async () => (await heights())[1]).not.toBe(low);
  await expect.poll(async () => { const [kept, now] = await heights(); return kept === now; }).toBe(true);
});

test('a clip opened from Demos stands at the top of a long list, under its tick bar', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 700 });
  await bootSide(page, { demos: [longDemo(4, { curation: 'Keep' })] });
  const line = lines(page).nth(10);
  await arrow(line).click();
  await line.getByRole('button', { name: 'Open in Clips' }).click();
  await onClips(page);
  const open = page.locator('.clip-is-open');
  await expect(open.locator('.clip-arrow')).toBeFocused();
  const bar = await page.locator('.clips-tick-bar').evaluate((n) => n.getBoundingClientRect().bottom);
  const top = await open.evaluate((n) => n.getBoundingClientRect().top);
  expect(top).toBeGreaterThanOrEqual(bar - 1);
  expect(top).toBeLessThan(bar + 20);
});

test('Use on both answers for the copy that is there now, after a rescan of its demo too', async ({ page }) => {
  await page.goto('/tests/e2e/same-highlight.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(async () => {
    const { setDetailLook } = await import('/src/detail_pane.js');
    const { createHighlightLines } = await import('/src/highlight_line.js');
    const { list } = createHighlightLines({ clipOf: () => null, openInClips() {}, onChange() {} });
    window.__demos[1].streaks[1].curation = 'Skip';
    setDetailLook({ list, drawn() {} });
    window.__show(1);
  });
  await arrow(lines(page).nth(1)).click();
  await expect(page.locator('.same-highlight-use-btn')).toHaveCount(1);
  // New highlights with the same answers, so the line says the same.
  await page.evaluate(() => {
    window.__demos[0].streaks = structuredClone(window.__demos[0].streaks);
    window.__show(1);
  });
  await page.locator('.same-highlight-use-btn').click();
  expect(await page.evaluate(() => window.__demos[0].streaks[1].curation)).toBe('Skip');
  await expect(page.locator('.same-highlight-use-btn')).toHaveCount(0);
});

test('Open Clips in a message from before the look was off changes nothing in it later', async ({ page }) => {
  await bootSide(page);
  await side(page).locator('.highlights-more').click();
  await page.locator('.context-menu-item').filter({ hasText: 'Tick all for capture' }).click();
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await toast(page).getByRole('button', { name: 'Open Clips' }).click();
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await page.locator('.shell-item[data-page="clips"]').click();
  await expect(page.locator('.clip-item')).toHaveCount(6);
});

test('an HLTV demo\'s lines name their player, and the Player box shows one\'s', async ({ page }) => {
  await bootSide(page, { name: NAMES.HLTV });
  await expect(lines(page).locator('.highlights-player')).toHaveText(PLAYERS);
  const box = page.locator('#detail-player-filter');
  await box.focus();
  // The game's word on another demo draws this one again too, and the box keeps the focus.
  await answer(page, { n: 4, verdict: 'yes' });
  await expect(page.locator('.shell-item[data-page="clips"] .shell-item-count')).toHaveText('5');
  await expect(box).toBeFocused();
  await box.selectOption(PLAYERS[0]);
  await expect(lines(page)).toHaveCount(1);
  await expect(box).toBeFocused();
  await expect(box).toHaveValue(PLAYERS[0]);
  await openDemo(page, NAMES.AVALANCHE);
  await expect(lines(page).locator('.highlights-player')).toHaveCount(0);
  await expect(page.locator('#detail-player-filter')).toBeHidden();
});

test('the header\'s buttons act on the open demo', async ({ page }) => {
  await bootSide(page);
  // Two other demos ticked in the list: this button is for the open one alone.
  await card(page, NAMES.HLTV).getByRole('checkbox').check();
  await side(page).getByRole('button', { name: 'Review this demo' }).click();
  await expect.poll(() => page.evaluate(() => window.__reviews)).toEqual([6]);
  await page.getByRole('button', { name: 'Review options' }).click();
  await page.locator('#review-covers-select').selectOption('keep');
  await side(page).getByRole('button', { name: 'Review this demo' }).click();
  await expect.poll(() => page.evaluate(() => window.__reviews)).toEqual([6, 2]);
  // Its ⋯ has the rest, by the keyboard too.
  await side(page).locator('.highlights-more').press('Enter');
  await expect(page.locator('.context-menu-item').filter({ hasText: 'Launch Preview' })).toBeFocused();
  await page.locator('.context-menu-item').filter({ hasText: 'Open in Demo Analyzer' }).click();
  await expect(page.locator('.shell-item[data-page="analyzer"]')).toHaveAttribute('aria-current', 'page');
});

test('Review this demo waits while a review is being sent, and gets the focus back', async ({ page }) => {
  await bootSide(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.start_highlight_review = ({ highlights }) => {
      window.__reviews.push(highlights.length);
      return new Promise((resolve) => { window.__sent = () => resolve({ count: highlights.length, launched: false, pid: 1 }); });
    };
  });
  const review = side(page).getByRole('button', { name: 'Review this demo' });
  await review.focus();
  await review.dblclick({ force: true });
  await expect(review).toBeDisabled();
  await expect.poll(() => page.evaluate(() => window.__reviews)).toEqual([6]);
  await page.evaluate(() => window.__sent());
  await expect(review).toBeEnabled();
  await expect(review).toBeFocused();
  // One sent from the list holds it too.
  await page.locator('#review-highlights-btn').click();
  await expect(review).toBeDisabled();
  await expect.poll(() => page.evaluate(() => window.__reviews.length)).toBe(2);
  await page.evaluate(() => window.__sent());
  await expect(review).toBeEnabled();
});

test('a review\'s end says how many Keeps are in Clips, ticked, and leads there', async ({ page }) => {
  await bootSide(page);
  await side(page).getByRole('button', { name: 'Review this demo' }).click();
  await expect.poll(() => page.evaluate(() => window.__reviews.length)).toBe(1);
  await answer(page, { n: 4, verdict: 'yes' });
  await page.evaluate(() => window.__mockEmit('review_event', { kind: 'ended', reason: 'stopped' }));
  await expect(chosen(lines(page).nth(4))).toHaveText('Keep');
  await expect(toast(page)).toContainText('1 Keep is in Clips.');
  await toast(page).getByRole('button', { name: 'Open Clips' }).click();
  await onClips(page);
  await expect(page.locator('.clip-item').filter({ hasText: 'Garand ×2' }).getByRole('checkbox')).toBeChecked();
});

test('a half in parts has one name, says each card\'s part in plain words, and is reviewed whole', async ({ page }) => {
  await bootList(page, { demos: makeHalf(), half: true });
  // More than damage alone: today's words, without their sign.
  await expect(page.locator('#queue-attention-text')).toHaveText(/^\d demos? needs? attention: \d to group$/);
  await page.locator('#queue-attention-review-btn').click();
  await page.locator('#queue-attention-rows').getByRole('button', { name: 'Group', exact: true }).click();
  await page.keyboard.press('Escape');
  await openDemo(page, 'half_part_1.dem');
  await expect(side(page).locator('.highlights-title')).toContainText('half_part_1.dem');
  await expect(facts(page)).toHaveText('m00cat · dod_flash · 20:00 · 3 highlights');
  await expect(lines(page)).toHaveCount(3);
  await expect(lines(page).nth(2).locator('.group-part-chip')).toHaveText(/2\/2/);
  await expect(lines(page).nth(2).locator('.group-part-chip')).toHaveCSS('border-top-width', '0px');
  await page.evaluate(() => {
    window.__reviews = [];
    Object.assign(window.__mockInvokeHandlers, {
      files_exist: ({ paths }) => paths.map(() => true), check_running_game: () => ({ state: 'match', pid: 1 }), check_engine_processes: () => true,
      start_highlight_review: ({ highlights }) => { window.__reviews.push(highlights.map((h) => h.demo)); return { count: highlights.length, launched: false, pid: 1 }; },
    });
  });
  await side(page).getByRole('button', { name: 'Review this demo' }).click();
  await expect.poll(() => page.evaluate(() => window.__reviews.map((r) => new Set(r).size))).toEqual([2]);
  // Without its second part in the list the half's length isn't known.
  await page.evaluate(async () => {
    const [demo] = (await import('/src/master_pane.js')).getVisibleDemos();
    const { setDetailGroupParts, renderDetailView } = await import('/src/detail_pane.js');
    setDetailGroupParts(() => ({ parts: [demo], numbers: [1], count: 2 }));
    renderDetailView(demo, 0);
  });
  await expect(facts(page)).toHaveText('m00cat · dod_flash · 2 highlights');
});

test('a preview\'s and a Watch in Game\'s steps show under the header', async ({ page }) => {
  await bootSide(page);
  for (const id of ['#preview-progress', '#watch-progress']) {
    await page.locator(id).evaluate((el) => { el.hidden = false; el.querySelector('p').textContent = 'Copying the demo…'; });
    await expect(page.locator(id)).toBeVisible();
    const [line, header, bar] = await Promise.all([id, '.highlights-header', '#detail-streaks-list .highlights-item >> nth=0'].map((s) => page.locator(s).boundingBox()));
    expect(line.y).toBeGreaterThanOrEqual(header.y + header.height);
    expect(line.y + line.height).toBeLessThanOrEqual(bar.y);
    await page.locator(id).evaluate((el) => { el.hidden = true; });
    await expect(page.locator(id)).toBeHidden();
  }
});

test('with no demo open it says what to do, and has no header', async ({ page }) => {
  await bootList(page, { demos: [] });
  await expect(side(page)).toContainText('Open a demo in the list to see its highlights here.');
  await expect(side(page).locator('.highlights-header')).toBeHidden();
  await expect(side(page).getByRole('button')).toHaveCount(0);
  const warning = page.locator('#disk-space-warning-banner');
  await page.evaluate(() => { for (const id of ['#hl-path-input', '#hlae-path-input']) document.querySelector(id).value = 'D:/game/hl.exe'; });
  const hint = page.locator('#analyzer-tab-content > .analyzer-empty');
  await expect(hint).toContainText('Open in Demo Analyzer');
  // Its tabs say it too, with no demo open.
  await page.evaluate(() => document.querySelector('.analyzer-subtab-btn[data-subtab="scoreboard"]').click());
  await expect(hint).toHaveText(/^Browse for a demo file, .*Open in Demo Analyzer/);
  // Off again, with today's words.
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(warning).toContainText('in Highlight Details on the Highlights tab');
  await expect(hint).toHaveText(/^Browse for a demo file, .*View Match Telemetry/);
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(warning).toHaveText(/^No clips ticked/);
  await expect(hint).toHaveText(/^Browse for a demo file, .*Open in Demo Analyzer/);
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(side(page)).toContainText('Select a demo in the Master List to view its highlights.');
});

test('the header goes with the last demo', async ({ page }) => {
  await bootSide(page, { demos: makeDemos().slice(0, 1) });
  await expect(side(page).locator('.highlights-header')).toBeVisible();
  await page.locator('.demo-card-menu').click();
  await page.locator('.context-menu-item').filter({ hasText: 'Remove from Queue' }).click();
  await page.locator('#clear-all-confirm-btn').click();
  await expect(side(page)).toContainText('Open a demo in the list to see its highlights here.');
  await expect(side(page).locator('.highlights-header')).toBeHidden();
});

test('a demo with no highlights and a damaged one each say so', async ({ page }) => {
  await bootSide(page, { name: NAMES.NONE });
  await expect(facts(page)).toHaveText('m00cat · Map not known · 20:00 · 0 highlights');
  await expect(side(page)).toContainText('No highlights detected in this demo.');
  await expect(foot(page)).toBeHidden();
  await openDemo(page, NAMES.DAMAGED);
  await expect(side(page).locator('.detail-damage-warning').getByRole('button', { name: 'Repair' })).toBeVisible();
  await expect(lines(page)).toHaveCount(1);
});

test('a skipped line can still be read and changed back', async ({ page }) => {
  await bootSide(page);
  const skip = lines(page).nth(5);
  const colour = (line, part) => line.locator(part).evaluate((el) => getComputedStyle(el).color);
  const weapons = await colour(lines(page).nth(4), '.highlights-weapons');
  expect(await colour(skip, '.highlights-weapons')).not.toBe(weapons);
  await mark(lines(page).nth(1), 'Skip').click();
  for (const line of [skip, lines(page).nth(1)]) expect(await faint(line)).toEqual([]);
  await mark(skip, 'Keep').click();
  expect(await colour(skip, '.highlights-weapons')).toBe(weapons);
});

test('the page has no batch bar or last batch: a running one is said, with the way to it', async ({ page }) => {
  await bootSide(page);
  await expect(page.locator('#footer-capture-studio')).toBeHidden();
  await expect(page.locator('#start-capture-btn')).toBeHidden();
  await expect(page.locator('#batch-results')).toBeHidden();
  await page.evaluate(() => window.__mockEmit('capture_status', { running: true }));
  await expect(foot(page)).toContainText('A capture batch is running. Clips shows how far it is.');
  await foot(page).getByRole('button', { name: 'Open Clips' }).click();
  await onClips(page);
  // The batch's clips can be of any demo.
  await expect(page.locator('.clip-item')).toHaveCount(4);
});

test('a running batch is said with no demo open too', async ({ page }) => {
  await bootList(page, { demos: [] });
  await expect(foot(page)).toBeHidden();
  await page.evaluate(() => window.__mockEmit('capture_status', { running: true }));
  await expect(foot(page)).toContainText('A capture batch is running.');
});

test('switched off, today\'s header, buttons and cards are back', async ({ page }) => {
  await bootSide(page);
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(page.locator('#detail-demo-title')).toBeVisible();
  await expect(side(page).locator('.panel-header').getByRole('button')).toHaveText(['Launch Preview', 'Launch Game', 'View Match Telemetry']);
  await expect(side(page).locator('[class^="highlights-"]')).toHaveCount(0);
  const cards = page.locator('#detail-streaks-list .highlight-card');
  await expect(cards).toHaveCount(makeDemos()[0].streaks.length);
  await expect(page.locator('#footer-capture-studio').getByRole('button', { name: 'Start Capture Batch' })).toBeVisible();
  await expect(cards.nth(1).locator('.highlight-tag').first()).toHaveCSS('border-top-width', '1px');
  await expect(page.locator('.highlight-list-bar > label').first()).toHaveText('Select All');
  await expect(page.getByRole('checkbox', { name: 'Select highlight 2' })).toBeVisible();
  await expect(cards.nth(1).getByRole('combobox', { name: 'Review' })).toHaveValue('Keep');
  // The bar as it was: its settings first, and Cancel there with nothing to cancel.
  expect(await page.locator('#footer-capture-studio').evaluate((el) => el.firstElementChild.id)).toBe('capture-summary-strip');
  await expect(page.locator('#cancel-batch-btn')).toBeVisible();
});

for (const width of [300, 440, 560, 700, 1100]) {
  test(`lines with everything on them fit ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width: 1500, height: 900 });
    const demos = makeDemos();
    demos[0].streaks[1].capturedRange = { start: 0, end: 1 };
    await bootSide(page, { demos });
    await expect(lines(page).nth(1).locator('.highlights-changed-since')).toBeVisible();
    await page.locator('#detail-streaks-container').evaluate((el, w) => { el.style.width = `${w}px`; }, width);
    for (const name of [NAMES.AVALANCHE, NAMES.HLTV]) {
      await openDemo(page, name);
      expect(await problems(page)).toEqual([]);
      for (const line of await lines(page).all()) await arrow(line).click();
      expect(await problems(page)).toEqual([]);
    }
  });
}

test('a damaged demo says which better copy is on this PC, and Switch scans it and brings it in', async ({ page }) => {
  const [damaged, whole] = makeCopies();
  await bootSide(page, { demos: [damaged], name: NAMES.DAMAGED, scanned: true, outside: whole });
  const notice = side(page).locator('.highlights-better');
  await expect(notice).toContainText('This copy is damaged after 10:00.');
  await expect(notice).toContainText("Another copy is kalt_full.dem, 38:00, in E:/old league. It isn't in the project and hasn't been scanned yet, so Switch scans it first.");
  await expect(card(page, NAMES.DAMAGED)).toContainText('Another copy on this PC');
  await expect(side(page).locator('.detail-damage-warning')).toBeHidden();
  expect(await notice.evaluate((el) => [el, ...el.querySelectorAll('*')].filter((n) => n.scrollWidth > n.clientWidth + 1 && n.clientWidth).length)).toBe(0);

  await notice.getByRole('button', { name: 'Switch to it' }).click();
  await expect(side(page).locator('.highlights-title')).toHaveText('kalt_full.dem');
  await expect(page.locator('.demo-card')).toHaveCount(1);
  await expect(lines(page).first().locator('.highlights-note')).toHaveText('Three on the bridge');
  await expect(chosen(lines(page).first())).toHaveText('Keep');
  const switched = page.locator('.toast').filter({ hasText: 'Switched to kalt_full.dem.' });
  await switched.getByRole('button', { name: 'Undo' }).click();
  await expect(side(page).locator('.highlights-title')).toHaveText(NAMES.DAMAGED);
  await expect(page.locator('.demo-card')).toHaveCount(1);
});

test('a copy that its scan shows to be damaged too is not brought in, and not said again', async ({ page }) => {
  const [damaged, whole] = makeCopies();
  await bootSide(page, { demos: [damaged], name: NAMES.DAMAGED, scanned: true, outside: { ...whole, damage: damaged.damage } });
  const notice = side(page).locator('.highlights-better');
  await notice.getByRole('button', { name: 'Switch to it' }).click();
  await expect(toast(page)).toContainText("Nothing was switched: kalt_full.dem turned out to be damaged too, so it wasn't added.");
  await expect(side(page).locator('.highlights-title')).toHaveText(NAMES.DAMAGED);
  await expect(page.locator('.demo-card')).toHaveCount(1);
  await expect(notice).toHaveCount(0);
  await expect(side(page).locator('.detail-damage-warning')).toBeVisible();
});

test('a better copy on a drive that is not connected is named, and Switch waits for it', async ({ page }) => {
  const [damaged, whole] = makeCopies();
  await bootSide(page, { demos: [damaged], name: NAMES.DAMAGED, scanned: true, outside: whole, driveGone: true });
  const notice = side(page).locator('.highlights-better');
  await expect(notice).toContainText("Its drive isn't connected now.");
  const swap = notice.getByRole('button', { name: 'Switch to it' });
  await expect(swap).toHaveAttribute('aria-disabled', 'true');
  await expect(swap).toHaveAttribute('title', 'Connect its drive first');
  await notice.getByRole('button', { name: 'Keep this one' }).click();
  await expect(notice).toHaveCount(0);
});

test('the HLTV demo of the match on this PC is one quiet line, and Add it brings it in', async ({ page }) => {
  const [first, second] = makeCopies();
  const hltv = { ...second, path: 'E:/hltv/kalt_hltv.dem', name: 'kalt_hltv.dem', is_pov: false, file_key: '300000000-9', recorder_id: null, recorder_name: null };
  await bootSide(page, { demos: [first], name: NAMES.DAMAGED, scanned: true, match: hltv });
  const line = foot(page).locator('.highlights-match');
  await expect(line).toHaveText('The HLTV demo of this match is on this PC too.Add it');
  await line.getByRole('button', { name: 'Add it' }).click();
  await expect(page.locator('.demo-card')).toHaveCount(2);
  await expect(side(page).locator('.highlights-title')).toHaveText(NAMES.DAMAGED);
  await expect(line).toBeHidden();
  await expect(foot(page).getByRole('button', { name: 'Open Clips' })).toBeFocused();
});

test('a demo with no highlights has the match\'s line at its foot, and nothing else there', async ({ page }) => {
  const [damaged, whole] = makeCopies();
  await bootSide(page, { demos: [{ ...damaged, damage: null, streaks: [] }], name: NAMES.DAMAGED, scanned: true, match: { ...whole, is_pov: false, file_key: '300000000-9' } });
  await expect(foot(page).getByRole('button', { name: 'Add it' })).toBeVisible();
  await expect(foot(page).getByRole('button', { name: 'Open Clips' })).toBeHidden();
  await expect(foot(page).locator('p')).toBeHidden();
  // Once it is added, the focus goes to what is there.
  await foot(page).getByRole('button', { name: 'Add it' }).click();
  await expect(foot(page)).toBeHidden();
  await expect(side(page).locator('.highlights-review')).toBeFocused();
});
