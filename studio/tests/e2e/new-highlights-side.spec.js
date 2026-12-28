// The new look's highlights, the right side of the Demos page (highlights_side.js): the
// open demo's whole name and what can be done with it, today's cards with every box they
// had, what is ticked in words, and the batch bar. The list beside it is
// new-demos-list.spec.js's, and what a card's boxes do highlight-cards.spec.js's.
import { test, expect } from './fixtures.js';
import { bootList } from './new-demos-list-data.js';
import { NAMES, PLAYERS, bootSide, makeDemos, makeHalf, openDemo } from './new-highlights-side-data.js';

const side = (page) => page.locator('#detail-pane');
const cards = (page) => page.locator('#detail-streaks-list .highlight-card');
const facts = (page) => side(page).locator('.highlights-facts');
const ticked = (page) => side(page).locator('.highlights-ticked');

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
  const cut = [...card.querySelectorAll('select, button')].filter((el) => el.clientWidth && needs(el) > el.clientWidth + 1);
  // Where the Tab key goes: along a line, or down. By the parts, as one in the middle of its line is lower than a tall one beside it.
  const stops = ['main', 'try', 'state', 'fields'].map((part) => card.querySelector(`.highlight-${part}`).getBoundingClientRect());
  const back = stops.filter((at, i) => i && at.bottom <= stops[i - 1].top + 1).length;
  return [...past.map((el) => `${el.className} past the edge`), ...over, ...cut.map((el) => `${el.className} cut`), ...(back ? ['Tab goes back up'] : [])].map((what) => `card ${n + 1}: ${what}`);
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
      const cut = await page.locator('.highlights-header *, #footer-capture-studio :is(button, #batch-status, #capture-summary-strip)')
        .evaluateAll((all) => all.filter((el) => el.clientWidth && (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1)).map((el) => el.outerHTML.slice(0, 80)));
      expect(cut).toEqual([]);
      const edge = await side(page).evaluate((el) => el.getBoundingClientRect().right);
      expect(edge).toBeLessThanOrEqual(width);
    }
  });
}

test('a card keeps every control it had, each with its name', async ({ page }) => {
  await bootSide(page);
  const card = cards(page).nth(1);
  await expect(cards(page)).toHaveCount(6);
  await expect(card.getByRole('checkbox', { name: 'Tick highlight 2' })).toBeChecked();
  await expect(card.getByRole('group', { name: 'Review' }).getByRole('button')).toHaveText(['Keep', 'Maybe', 'Skip']);
  await expect(card.getByRole('combobox', { name: 'Review' })).toHaveCount(0); // They stand in for it.
  await expect(card.getByRole('combobox', { name: 'Status' })).toHaveValue('Captured');
  for (const name of ['First kill', 'Last kill']) await expect(card.getByRole('spinbutton', { name })).toBeVisible();
  for (const name of ['Watch in Game', 'Test Capture']) await expect(card.getByRole('button', { name })).toBeVisible();
  await expect(card.getByRole('textbox', { name: 'Clip Name' })).toBeVisible();
  await expect(card.getByRole('textbox', { name: 'Notes' })).toHaveValue('Through the doorway, then the flag');
  // Ticked, so its edge is bright.
  const edge = (n) => cards(page).nth(n).evaluate((el) => getComputedStyle(el).borderTopColor);
  expect(await edge(1)).not.toBe(await edge(2));
  // Its takes open under the card.
  await card.locator('.capture-history-toggle').click();
  await expect(card.locator('.capture-history-list')).toContainText('take0002');
  // The tags are words along the bottom, and hide no highlight.
  await expect(card.locator('.highlight-tag')).toHaveText(['Double kill', 'Wallshot', 'Noscope', '2 HS']);
  await expect(card.locator('.highlight-tag').first()).toHaveCSS('border-top-width', '0px');
  const below = await card.evaluate((el) => el.querySelector('.highlight-tags').getBoundingClientRect().top - el.querySelector('.highlight-fields').getBoundingClientRect().bottom);
  expect(below).toBeGreaterThan(0);
});

test('Keep, Maybe and Skip are one press each, and a press on the chosen one clears it', async ({ page }) => {
  await bootSide(page);
  const marks = (n) => cards(page).nth(n).getByRole('group', { name: 'Review' });
  const chosen = (n) => marks(n).locator('[aria-pressed="true"]');
  const counts = page.locator('.demo-card').filter({ hasText: NAMES.AVALANCHE }).locator('.demo-card-line').filter({ hasText: 'highlights' });
  await expect(chosen(0)).toHaveText('Keep');
  await expect(chosen(0)).toHaveCSS('text-decoration-line', 'underline');
  const colour = (word) => marks(0).getByRole('button', { name: word }).evaluate((el) => getComputedStyle(el).color);
  expect(await colour('Keep')).not.toBe(await colour('Skip'));
  await expect(chosen(4)).toHaveCount(0);
  const before = await counts.textContent();
  // The card stays where it is, a long way down too.
  await marks(4).scrollIntoViewIfNeeded();
  const top = (await cards(page).nth(4).boundingBox()).y;
  await marks(4).getByRole('button', { name: 'Maybe' }).click();
  await expect(chosen(4)).toHaveText('Maybe');
  expect((await cards(page).nth(4).boundingBox()).y).toBeCloseTo(top, 0);
  await expect(counts).not.toHaveText(before);
  await marks(4).getByRole('button', { name: 'Keep' }).click();
  await expect(chosen(4)).toHaveText('Keep');
  await marks(4).getByRole('button', { name: 'Keep' }).click();
  await expect(chosen(4)).toHaveCount(0);
  await expect(counts).toHaveText(before);
  // A double click is one press.
  await marks(4).getByRole('button', { name: 'Maybe' }).dblclick();
  await expect(chosen(4)).toHaveText('Maybe');
  // By the keyboard, which keeps its place: Tab goes from word to word, and Skip unticks.
  await marks(1).getByRole('button', { name: 'Keep' }).focus();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await expect(marks(1).getByRole('button', { name: 'Skip' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(chosen(1)).toHaveText('Skip');
  await expect(cards(page).nth(1).locator('.streak-select-cb')).not.toBeChecked();
  await expect(marks(1).getByRole('button', { name: 'Skip' })).toBeFocused();
  await page.keyboard.press('Space');
  await expect(chosen(1)).toHaveCount(0);
  await expect(cards(page).nth(1).locator('.streak-select-cb')).toBeEnabled();
});

test('in a small window the marks start where the lines around them do', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootSide(page);
  const [word, weapons] = await cards(page).first().evaluate((card) => {
    const keep = card.querySelector('.highlights-mark');
    return [keep.getBoundingClientRect().left + parseFloat(getComputedStyle(keep).paddingLeft), card.querySelector('.highlight-weapons').getBoundingClientRect().left];
  });
  expect(word).toBeCloseTo(weapons, 0);
});

test('what is ticked is said in words, with the ones the Player box hides', async ({ page }) => {
  await bootSide(page);
  await expect(ticked(page)).toHaveText('1 of 6 ticked');
  await cards(page).nth(0).locator('.streak-select-cb').check();
  await expect(ticked(page)).toHaveText('2 of 6 ticked');
  await page.locator('#detail-select-all-cb').check();
  // All but the one marked Skip.
  await expect(ticked(page)).toHaveText('5 of 6 ticked');
  await page.locator('#detail-select-all-cb').uncheck();
  await expect(ticked(page)).toHaveText('None ticked');
  await cards(page).nth(0).locator('.streak-select-cb').click();
  await cards(page).nth(2).locator('.streak-select-cb').click({ modifiers: ['Shift'] });
  await expect(ticked(page)).toHaveText('3 of 6 ticked');
  await openDemo(page, NAMES.HLTV);
  await expect(page.locator('.streak-player')).toHaveText(PLAYERS);
  await expect(ticked(page)).toHaveText('1 of 3 ticked');
  await page.locator('#detail-player-filter').selectOption(PLAYERS[0]);
  await expect(ticked(page)).toHaveText('None ticked, 1 hidden');
  await expect(page.getByRole('checkbox', { name: 'Tick all' })).toBeVisible();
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

test('a half in parts has one name, says each card\'s part in plain words, and is reviewed whole', async ({ page }) => {
  await bootList(page, { demos: makeHalf(), half: true });
  await page.locator('#queue-attention-review-btn').click();
  await page.locator('#queue-attention-rows').getByRole('button', { name: 'Group', exact: true }).click();
  await page.keyboard.press('Escape');
  await openDemo(page, 'half_part_1.dem');
  await expect(side(page).locator('.highlights-title')).toContainText('half_part_1.dem');
  await expect(facts(page)).toHaveText('m00cat · dod_flash · 20:00');
  await expect(cards(page)).toHaveCount(3);
  await expect(cards(page).nth(2).locator('.group-part-chip')).toHaveText(/2\/2/);
  await expect(cards(page).nth(2).locator('.group-part-chip')).toHaveCSS('border-top-width', '0px');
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
  await expect(facts(page)).toHaveText('m00cat · dod_flash');
});

test('a preview\'s and a Watch in Game\'s steps show under the header', async ({ page }) => {
  await bootSide(page);
  for (const id of ['#preview-progress', '#watch-progress']) {
    await page.locator(id).evaluate((el) => { el.hidden = false; el.querySelector('p').textContent = 'Copying the demo…'; });
    await expect(page.locator(id)).toBeVisible();
    const [line, header, bar] = await Promise.all([id, '.highlights-header', '.highlight-list-bar'].map((s) => page.locator(s).boundingBox()));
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
  await expect(warning).toHaveText(/^No highlights ticked/);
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
  await expect(facts(page)).toHaveText('m00cat · Map not known · 20:00');
  await expect(side(page)).toContainText('No highlights detected in this demo.');
  await expect(ticked(page)).toHaveCount(0);
  await openDemo(page, NAMES.DAMAGED);
  await expect(side(page).locator('.detail-damage-warning').getByRole('button', { name: 'Repair' })).toBeVisible();
  await expect(cards(page)).toHaveCount(1);
});

test('a skipped card can still be read and changed back', async ({ page }) => {
  await bootSide(page);
  const skip = cards(page).nth(5);
  await expect(skip.locator('.streak-select-cb')).toBeDisabled();
  for (const part of ['.highlight-weapons', '.streak-time', '.highlight-fields']) await expect(skip.locator(part)).toHaveCSS('opacity', '0.65');
  // The words aren't dimmed: they are the way back.
  for (const part of ['.highlight-main', '.highlight-head', '.highlights-marks']) await expect(skip.locator(part)).toHaveCSS('opacity', '1');
  await expect(skip.locator('.streak-select-cb')).toHaveAttribute('title', /Press Skip again/);
  // Locked, and seen to be.
  await expect(skip.locator('.streak-select-cb')).toHaveCSS('cursor', 'not-allowed');
  await expect(skip.locator('.streak-select-cb')).toHaveCSS('border-top-style', 'dashed');
  await skip.getByRole('button', { name: 'Keep' }).click();
  await expect(skip.locator('.highlight-weapons')).toHaveCSS('opacity', '1');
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
  // The longest thing it says is whole (#534), beside Cancel and in a small window too.
  const long = 'Not started: the game may still be capturing a batch from before DoD Studio closed. Wait for the game to close, or close it, and start again.';
  await bar.locator('#batch-status').evaluate((el, text) => { el.textContent = text; }, long);
  for (const width of [800, 1000, 1151, 1251, 1440]) {
    await page.setViewportSize({ width, height: 700 });
    expect(await bar.locator('#batch-status').evaluate((el) => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(1);
  }
  // Tab goes from the buttons to the settings, as they are drawn.
  await bar.locator('#cancel-batch-btn').focus();
  await page.keyboard.press('Tab');
  await expect(bar.locator('.capture-summary-part').first()).toBeFocused();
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
  await expect(page.locator('.highlight-list-bar > label').first()).toHaveText('Select All');
  await expect(page.getByRole('checkbox', { name: 'Select highlight 2' })).toBeVisible();
  await expect(cards(page).nth(1).getByRole('combobox', { name: 'Review' })).toHaveValue('Keep');
  // The bar as it was: its settings first, and Cancel there with nothing to cancel.
  expect(await page.locator('#footer-capture-studio').evaluate((el) => el.firstElementChild.id)).toBe('capture-summary-strip');
  await expect(page.locator('#cancel-batch-btn')).toBeVisible();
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
      await page.evaluate(async (i) => {
        window.__show(i);
        (await import('/src/mark_words.js')).drawMarkWords(document.querySelector('#detail-streaks-container'));
      }, demo);
      expect(await problems(page)).toEqual([]);
    }
  });
}
