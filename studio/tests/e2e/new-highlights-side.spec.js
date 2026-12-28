// The new look's highlights, the right side of the Demos page (highlights_side.js): the
// open demo's whole name and what can be done with it, today's cards with every box they
// had, what is selected in words, and the batch bar. The list beside it is
// new-demos-list.spec.js's, and what a card's boxes do highlight-cards.spec.js's.
import { test, expect } from './fixtures.js';
import { bootList } from './new-demos-list-data.js';
import { NAMES, PLAYERS, bootSide, makeDemos, openDemo } from './new-highlights-side-data.js';

const side = (page) => page.locator('#detail-pane');
const cards = (page) => page.locator('#detail-streaks-list .highlight-card');
const facts = (page) => side(page).locator('.highlights-facts');
const selected = (page) => side(page).locator('.highlights-selected');

/** What in the cards runs past its card, sits over another part, or is cut. */
const problems = (page) => cards(page).evaluateAll((all) => all.flatMap((card, n) => {
  const box = card.getBoundingClientRect();
  const past = [...card.querySelectorAll('*')].filter((el) => el.tagName !== 'OPTION' && el.getBoundingClientRect().right > box.right + 1);
  const parts = [...card.children].filter((el) => el.getBoundingClientRect().height > 0);
  const over = parts.flatMap((a, i) => parts.slice(i + 1).filter((b) => {
    const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
    return p.left < q.right - 1 && q.left < p.right - 1 && p.top < q.bottom - 1 && q.top < p.bottom - 1;
  }).map((b) => `${a.className} over ${b.className}`));
  // A select says nothing of a cut text of its own, so its word is measured.
  const pen = document.createElement('canvas').getContext('2d');
  const needs = (el) => {
    if (el.tagName !== 'SELECT') return el.scrollWidth;
    const style = getComputedStyle(el);
    pen.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    return pen.measureText(el.selectedOptions[0].textContent).width + parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
  };
  const cut = [...card.querySelectorAll('select, button')].filter((el) => needs(el) > el.clientWidth + 1);
  return [...past.map((el) => `${el.className} past the edge`), ...over, ...cut.map((el) => `${el.className} cut`)].map((what) => `card ${n + 1}: ${what}`);
}));

for (const [width, height] of [[1440, 900], [1000, 700], [800, 600]]) {
  test(`the open demo's name is whole and nothing is cut, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootSide(page);
    await expect(side(page).getByRole('heading', { name: NAMES.AVALANCHE })).toBeVisible();
    await expect(facts(page)).toHaveText('m00cat · dod_avalanche · 24:30');
    for (const name of [NAMES.AVALANCHE, NAMES.HLTV]) {
      await openDemo(page, name);
      await expect(side(page).locator('.highlights-title')).toHaveText(name);
      expect(await problems(page)).toEqual([]);
      // Both sides fit in the window, with nothing to scroll to sideways.
      const wide = await page.evaluate(() => ['#main-content-split', '#pane-details-config', '#detail-pane', '#pinned-action-bar']
        .filter((id) => { const el = document.querySelector(id); return el.scrollWidth > el.clientWidth + 1; }));
      expect(wide).toEqual([]);
      const edge = await side(page).evaluate((el) => el.getBoundingClientRect().right);
      expect(edge).toBeLessThanOrEqual(width);
    }
  });
}

test('a card keeps every control it had, each with its name', async ({ page }) => {
  await bootSide(page);
  const card = cards(page).nth(1);
  await expect(cards(page)).toHaveCount(6);
  await expect(card.getByRole('checkbox', { name: 'Select highlight 2' })).toBeChecked();
  await expect(card.getByRole('combobox', { name: 'Review' })).toHaveValue('Keep');
  await expect(card.getByRole('combobox', { name: 'Status' })).toHaveValue('Captured');
  for (const name of ['First kill', 'Last kill']) await expect(card.getByRole('spinbutton', { name })).toBeVisible();
  for (const name of ['Watch in Game', 'Test Capture']) await expect(card.getByRole('button', { name })).toBeVisible();
  await expect(card.getByRole('textbox', { name: 'Clip Name' })).toBeVisible();
  await expect(card.getByRole('textbox', { name: 'Notes' })).toHaveValue('Through the doorway, then the flag');
  // Its takes open under the card.
  await card.locator('.capture-history-toggle').click();
  await expect(card.locator('.capture-history-list')).toContainText('take0002');
  // The tags are words along the bottom, and hide no highlight.
  await expect(card.locator('.highlight-tag')).toHaveText(['Double kill', 'Wallshot', 'Noscope', '2 HS']);
  await expect(card.locator('.highlight-tag').first()).toHaveCSS('border-top-width', '0px');
  const below = await card.evaluate((el) => el.querySelector('.highlight-tags').getBoundingClientRect().top - el.querySelector('.highlight-fields').getBoundingClientRect().bottom);
  expect(below).toBeGreaterThan(0);
});

test('what is selected is said in words, with the ones the Player box hides', async ({ page }) => {
  await bootSide(page);
  await expect(selected(page)).toHaveText('1 of 6 selected');
  await cards(page).nth(0).locator('.streak-select-cb').check();
  await expect(selected(page)).toHaveText('2 of 6 selected');
  await page.locator('#detail-select-all-cb').check();
  // All but the one marked Skip.
  await expect(selected(page)).toHaveText('5 of 6 selected');
  await page.locator('#detail-select-all-cb').uncheck();
  await expect(selected(page)).toHaveText('None selected');
  await cards(page).nth(0).locator('.streak-select-cb').click();
  await cards(page).nth(2).locator('.streak-select-cb').click({ modifiers: ['Shift'] });
  await expect(selected(page)).toHaveText('3 of 6 selected');
  await openDemo(page, NAMES.HLTV);
  await expect(page.locator('.streak-player')).toHaveText(PLAYERS);
  await expect(selected(page)).toHaveText('1 of 3 selected');
  await page.locator('#detail-player-filter').selectOption(PLAYERS[0]);
  await expect(selected(page)).toHaveText('None selected, 1 hidden');
  // The list's card counts the same ones.
  await expect(page.locator('.demo-card').filter({ hasText: NAMES.HLTV }).locator('.demo-card-selected')).toHaveText('1 selected');
});

test('the header\'s buttons act on the open demo', async ({ page }) => {
  await bootSide(page);
  // Two other demos ticked in the list: this button is for the open one alone.
  await page.locator('.demo-card').filter({ hasText: NAMES.HLTV }).getByRole('checkbox').check();
  await side(page).getByRole('button', { name: 'Review this demo' }).click();
  await expect.poll(() => page.evaluate(() => window.__reviews)).toEqual([6]);
  await page.getByRole('button', { name: 'Review options' }).click();
  await page.locator('#review-covers-select').selectOption('keep');
  await side(page).getByRole('button', { name: 'Review this demo' }).click();
  await expect.poll(() => page.evaluate(() => window.__reviews)).toEqual([6, 2]);
  await expect(side(page).getByRole('button', { name: 'Launch Preview' })).toBeEnabled();
  await side(page).getByRole('button', { name: 'Open in Demo Analyzer' }).click();
  await expect(page.locator('.shell-item[data-page="analyzer"]')).toHaveAttribute('aria-current', 'page');
});

test('with no demo open it says what to do, and has no header', async ({ page }) => {
  await bootList(page, { demos: [] });
  await expect(side(page)).toContainText('Open a demo in the list to see its highlights here.');
  await expect(side(page).locator('.highlights-header')).toBeHidden();
  await expect(side(page).getByRole('button')).toHaveCount(0);
});

test('a demo with no highlights and a damaged one each say so', async ({ page }) => {
  await bootSide(page, { name: NAMES.NONE });
  await expect(facts(page)).toHaveText('m00cat · Map not known · 20:00');
  await expect(side(page)).toContainText('No highlights detected in this demo.');
  await expect(selected(page)).toHaveCount(0);
  await openDemo(page, NAMES.DAMAGED);
  await expect(side(page).locator('.detail-damage-warning')).toBeVisible();
  await expect(cards(page)).toHaveCount(1);
});

test('a skipped card can still be read and changed back', async ({ page }) => {
  await bootSide(page);
  const skip = cards(page).nth(5);
  await expect(skip.locator('.streak-select-cb')).toBeDisabled();
  await expect(skip.locator('.highlight-main')).toHaveCSS('opacity', '0.65');
  await skip.getByRole('combobox', { name: 'Review' }).selectOption('Keep');
  await expect(skip.locator('.highlight-main')).toHaveCSS('opacity', '1');
  await expect(skip.locator('.streak-select-cb')).toBeEnabled();
});

test('the batch bar keeps its buttons and words, and Cancel comes with a batch', async ({ page }) => {
  await bootSide(page);
  const bar = page.locator('#footer-capture-studio');
  await expect(bar.getByRole('button', { name: 'Start Capture Batch' })).toBeVisible();
  await expect(bar.locator('#cancel-batch-btn')).toBeHidden();
  for (const id of ['#batch-status', '#capture-summary-strip', '#export-pool-free-indicator', '#footer-required-space']) await expect(bar.locator(id)).toBeVisible();
  await bar.locator('#cancel-batch-btn').evaluate((btn) => { btn.disabled = false; });
  await expect(bar.locator('#cancel-batch-btn')).toBeVisible();
  // Not on a page with a bar of its own.
  await page.locator('.shell-item[data-page="analyzer"]').click();
  await expect(bar).toBeHidden();
});

test('switched off, today\'s header, buttons and cards are back', async ({ page }) => {
  await bootSide(page);
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(page.locator('#detail-demo-title')).toBeVisible();
  await expect(side(page).locator('.panel-header').getByRole('button')).toHaveText(['Launch Preview', 'Launch Game', 'View Match Telemetry']);
  await expect(side(page).locator('[class^="highlights-"]')).toHaveCount(0);
  await expect(cards(page)).toHaveCount(makeDemos()[0].streaks.length);
  await expect(cards(page).nth(1).locator('.highlight-tag').first()).toHaveCSS('border-top-width', '1px');
});

for (const width of [300, 480, 600, 760, 1200]) {
  test(`a card with everything on it at once fits ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width: 1400, height: 900 });
    await page.goto('/tests/e2e/highlight-cards.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    for (const sheet of ['tokens', 'demos_page', 'highlights_side']) await page.addStyleTag({ url: `/src/${sheet}.css` });
    await page.evaluate((w) => {
      document.documentElement.classList.add('new-ui');
      const list = document.querySelector('#detail-streaks-container');
      const pane = document.createElement('div');
      pane.id = 'detail-pane';
      list.replaceWith(pane);
      pane.append(list);
      list.style.width = `${w}px`;
    }, width);
    for (const demo of [0, 1, 2]) {
      await page.evaluate((i) => window.__show(i), demo);
      expect(await problems(page)).toEqual([]);
    }
  });
}
