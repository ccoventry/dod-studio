// The new look's windows (pop_ups.css, pop_ups.js), each opened in the real app shell:
// they fit a big and the smallest window, share one box and one filled button, and are
// today's again with the look off.
import { test, expect } from './fixtures.js';
import { bootPopUps, fillLists, openPopUp, POP_UPS, showMessages, stretchNames } from './new-pop-ups-data.js';

const names = Object.keys(POP_UPS);
const bootFor = (page, name, more = {}) => bootPopUps(page, { ...POP_UPS[name][2], ...more });

/** What of a window sits outside the room its box leaves it, or is wider than its own
 * room with no "…" to say so, and whether the box itself sits outside Studio's window. */
const misfits = (popUp) => popUp.evaluate((modal) => {
  const content = modal.querySelector('.modal-content');
  const box = content.getBoundingClientRect();
  const { paddingLeft, paddingRight } = getComputedStyle(content);
  const left = box.left + parseFloat(paddingLeft);
  const right = box.right - parseFloat(paddingRight);
  const called = (el) => `${el.tagName} ${el.id || el.className || el.textContent.trim().slice(0, 40)}`;
  const found = [];
  if (box.left < 0 || box.top < 0 || box.right > innerWidth || box.bottom > innerHeight) found.push(`the box, ${[box.left, box.top, box.right, box.bottom].map(Math.round)}`);
  for (const el of [content, ...content.querySelectorAll('*')]) {
    if (el.matches('button, input, select, textarea, h2, p, td, li, label, span, summary')) {
      const at = el.getBoundingClientRect();
      if (at.width && (at.left < left - 1 || at.right > right + 1)) found.push(`${called(el)} sticks out`);
    }
    if (!el.matches('input, select, textarea') && el.clientWidth && el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).textOverflow !== 'ellipsis') {
      found.push(`${called(el)} is cut, ${el.scrollWidth} in ${el.clientWidth}`);
    }
  }
  return found;
});

/** What the keyboard can't use as it should in a window: a control it scrolls to that is
 * still covered or out of sight, or whose ring is cut by a part that scrolls or clips. */
const keyboardTrouble = async (popUp) => {
  // The ring shows for the keyboard only; a message in the corner may cover any window.
  await popUp.page().keyboard.press('Shift');
  return popUp.evaluate((modal) => {
    document.querySelector('#toast-container')?.remove();
    const called = (el) => `${el.tagName} ${el.id || el.className || el.textContent.trim().slice(0, 40)}`;
    const found = new Set();
    for (const el of modal.querySelectorAll('button, input, select, textarea, summary, a[href]')) {
      if (el.disabled || !el.getClientRects().length || !el.offsetWidth) continue;
      el.focus();
      if (document.activeElement !== el) continue;
      const at = el.getBoundingClientRect();
      const top = document.elementFromPoint(at.left + at.width / 2, at.top + at.height / 2);
      if (!top || !(el.contains(top) || top.contains(el))) found.add(`${called(el)} is covered${top ? ` by ${called(top)}` : ''}`);
      const style = getComputedStyle(el);
      if (style.outlineStyle !== 'solid') found.add(`${called(el)} has no ring`);
      const ring = parseFloat(style.outlineWidth) + parseFloat(style.outlineOffset);
      for (let part = el.parentElement; part && part !== modal; part = part.parentElement) {
        if (getComputedStyle(part).overflowY === 'visible') continue;
        const edge = part.getBoundingClientRect();
        const left = edge.left + part.clientLeft;
        const above = edge.top + part.clientTop;
        const cut = [
          at.left - ring < left - 0.5 && 'left', at.right + ring > left + part.clientWidth + 0.5 && 'right',
          at.top - ring < above - 0.5 && 'top', at.bottom + ring > above + part.clientHeight + 0.5 && 'bottom',
        ].filter(Boolean);
        if (cut.length) found.add(`the ring of ${called(el)} is cut at the ${cut.join(', ')} by ${called(part)}`);
      }
    }
    return [...found];
  });
};

/** The buttons drawn filled: the one a window's answer is on. */
const filledButtons = (popUp) => popUp.locator('button:visible').evaluateAll((all) => all
  .filter((b) => getComputedStyle(b).backgroundColor !== 'rgba(0, 0, 0, 0)').map((b) => b.id || b.textContent));

for (const [width, height] of [[1440, 900], [800, 600]]) {
  for (const name of names) {
    test(`${name} fits a ${width} by ${height} window`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await bootFor(page, name);
      const popUp = await openPopUp(page, name);
      expect(await misfits(popUp)).toEqual([]);
      // One look for all of them, and one answer that stands out.
      const box = popUp.locator('.modal-content');
      await expect(box).toHaveCSS('border-radius', '16px');
      if (name !== 'setup') await expect(box).toHaveCSS('padding-top', '24px');
      expect((await filledButtons(popUp)).length).toBeLessThanOrEqual(1);
      // Again with its lists full, by keyboard.
      await fillLists(popUp);
      expect(await misfits(popUp)).toEqual([]);
      expect(await keyboardTrouble(popUp)).toEqual([]);
    });
  }
}

for (const name of ['question', 'answers', 'unsaved', 'removeDemos', 'recovery', 'obsRecording', 'movedDemos', 'localCopies', 'copying', 'whichDemo', 'pinnedFolders', 'rescan', 'combine', 'takePictures', 'needsAttention', 'foundByPlayer', 'report', 'reportReady']) {
  test(`${name} fits the smallest window with long names and folders`, async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 600 });
    await bootFor(page, name);
    const popUp = await openPopUp(page, name);
    expect(await stretchNames(popUp)).toBeGreaterThan(0);
    expect(await misfits(popUp)).toEqual([]);
  });
}

test('the check by keyboard sees a ring that a list cuts', async ({ page }) => {
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  await popUp.locator('#find-by-player-folders').evaluate((list) => { list.style.padding = '0'; });
  expect((await keyboardTrouble(popUp)).join()).toMatch(/ring of BUTTON find-by-player-remove is cut at the left, top/);
});

// 960 by 600 is a 1440 by 900 window at 150% Windows scaling.
for (const [width, height] of [[800, 600], [960, 600], [800, 420]]) {
  test(`Find by Player and Needs attention keep their buttons on screen at ${width} by ${height}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootFor(page, 'foundByPlayer');
    for (const [name, buttons] of [['foundByPlayer', 3], ['needsAttention', 1]]) {
      const popUp = await openPopUp(page, name);
      await fillLists(popUp);
      const footer = popUp.locator('.find-by-player-footer button');
      await expect(footer).toHaveCount(buttons);
      const box = await popUp.locator('.modal-content').boundingBox();
      for (const button of await footer.all()) {
        const at = await button.boundingBox();
        expect(at.y + at.height).toBeLessThanOrEqual(box.y + box.height);
        await expect(button).toBeInViewport({ ratio: 1 });
      }
      await footer.last().click();
      await expect(popUp).toBeHidden();
    }
  });
}

test('Find by Player cuts no tick, kind or length', async ({ page }) => {
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  await expect(popUp.locator('#find-by-player-body')).toContainText('2:00:08');
  // The map and the player's name may end in "…".
  const cut = await popUp.locator('#find-by-player-body td:not(:nth-child(3), :nth-child(5))').evaluateAll((cells) => cells
    .filter((td) => td.scrollWidth > td.clientWidth).map((td) => `${td.cellIndex}: ${td.textContent}`));
  expect(cut).toEqual([]);
});

test('Find by Player leaves a file’s name room in the smallest window', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootFor(page, 'foundByPlayer');
  const popUp = await openPopUp(page, 'foundByPlayer');
  expect(await popUp.locator('#find-by-player-body td:nth-child(6)').first().evaluate((td) => td.clientWidth)).toBeGreaterThanOrEqual(90);
});

test('the pinned folders are listed in the same quiet panel as other lists', async ({ page }) => {
  await bootFor(page, 'pinnedFolders');
  const popUp = await openPopUp(page, 'pinnedFolders');
  await expect(popUp.locator('.pinned-review-list')).toHaveCSS('border-radius', '10px');
});

test('Setting Values says in green that its values are the running game’s', async ({ page }) => {
  await bootFor(page, 'settingValues');
  const popUp = await openPopUp(page, 'settingValues');
  const on = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement('i'));
    probe.style.color = 'var(--on)';
    return getComputedStyle(probe).color;
  });
  await expect(popUp.locator('.setting-values-live')).toHaveCSS('color', on);
});

test('the keyboard shows which of the Update window’s switches it is on', async ({ page }) => {
  await bootFor(page, 'update');
  const popUp = await openPopUp(page, 'update');
  await page.keyboard.press('Tab');
  await page.locator('#config-auto-check-updates').focus();
  await expect(popUp.locator('#config-auto-check-updates + .setting-switch-slider')).toHaveCSS('outline-style', 'solid');
});

test('with the new look off a window is drawn and worded as today, also after switching it off', async ({ page }) => {
  await bootFor(page, 'gameOpen', { on: false });
  const popUp = await openPopUp(page, 'gameOpen');
  const title = popUp.locator('h2');
  const today = async () => {
    await expect(popUp.locator('.modal-content')).toHaveCSS('border-radius', '0px');
    await expect(title).toHaveText('Day of Defeat Is Already Running');
    await expect(popUp.locator('#process-modal-force-relaunch-btn')).toHaveText('Force Relaunch');
  };
  await today();
  const flip = () => page.evaluate(() => document.querySelector('#config-new-ui').click());
  await flip();
  await expect(title).toHaveText('The game is already open');
  await expect(popUp.locator('.modal-content')).toHaveCSS('border-radius', '16px');
  await flip();
  await today();
});

test('the window about an open game keeps its own words each time it opens', async ({ page }) => {
  await bootFor(page, 'gameOpen');
  const popUp = await openPopUp(page, 'gameOpen');
  const words = popUp.locator('#process-modal-body');
  await expect(words).toContainText("this batch can't run in it");
  await popUp.locator('#process-modal-cancel-btn').click();
  await expect(popUp).toBeHidden();
  await page.evaluate(async () => (await import('/src/detail_pane.js')).requestProcessGuardedLaunch(() => {}));
  await expect(words).toContainText('starting the game a second time');
  await expect(popUp.locator('h2')).toHaveText('The game is already open');
});

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c), cmd);
/** The questions asked in Windows' own box, as the dialog plugin gets them. */
const windowsBoxes = (page) => page.evaluate(() => window.__mockInvocations.filter((i) => i.cmd.startsWith('plugin:dialog|') && i.cmd !== 'plugin:dialog|open').map((i) => i.args));

test('OBS left recording is asked in a window of the app’s own, and its answer stops OBS', async ({ page }) => {
  await bootFor(page, 'obsRecording');
  const popUp = await openPopUp(page, 'obsRecording');
  await expect(popUp.locator('h2')).toHaveText('OBS is still recording');
  expect(await windowsBoxes(page)).toEqual([]);
  await popUp.getByRole('button', { name: 'Stop and keep' }).click();
  await expect.poll(async () => (await calls(page, 'obs_recover_orphan')).length).toBe(1);
});

for (const [way, answer] of [
  ['Leave it', (page, popUp) => popUp.getByRole('button', { name: 'Leave it' }).click()],
  ['Esc', (page) => page.keyboard.press('Escape')],
]) {
  test(`${way} leaves OBS recording`, async ({ page }) => {
    await bootFor(page, 'obsRecording');
    const popUp = await openPopUp(page, 'obsRecording');
    await answer(page, popUp);
    await expect(popUp).toBeHidden();
    expect(await calls(page, 'obs_recover_orphan')).toEqual([]);
  });
}

test('the question about OBS waits until another window closes', async ({ page }) => {
  await bootFor(page, 'obsRecording', { recovery: { source_folder: 'D:/captures', completed_count: 4, pending_count: 5 } });
  const recovery = await openPopUp(page, 'recovery');
  const question = page.locator('#themed-confirm-modal');
  await expect.poll(async () => (await calls(page, 'obs_check_orphan')).length).toBe(1);
  await page.waitForTimeout(700); // two of its looks at whether the screen is free
  await expect(question).toBeHidden();
  await recovery.locator('#render-recovery-discard-btn').click();
  await expect(question.locator('h2')).toHaveText('OBS is still recording');
});

test('a yes about OBS never stops a take started since the question was asked', async ({ page }) => {
  await bootFor(page, 'obsRecording');
  const popUp = await openPopUp(page, 'obsRecording');
  await page.evaluate(() => {
    window.__mockInvokeHandlers.obs_check_orphan = () => ({ recording: true, ours: true, directory: 'D:\\captures\\session_2\\take0000' });
  });
  await popUp.getByRole('button', { name: 'Stop and keep' }).click();
  await expect(page.locator('#toast-container')).toContainText('OBS had already stopped recording.');
  expect(await calls(page, 'obs_recover_orphan')).toEqual([]);
});

test('with the new look off OBS left recording is asked in Windows’ box, as today', async ({ page }) => {
  await bootFor(page, 'obsRecording', { on: false });
  await expect.poll(async () => (await windowsBoxes(page)).length).toBe(1);
  const [box] = await windowsBoxes(page);
  expect(box).toMatchObject({ title: 'OBS is still recording', kind: 'warning' });
  expect(box.message).toContain('Stop it and keep the clip?');
  expect(JSON.stringify(box)).toMatch(/Stop and keep.*Leave it/);
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
});

/** Points HLAE at FFmpeg where Windows wants an administrator's yes first. */
const linkInProtectedFolder = (page) => page.evaluate(async () => {
  const ini = 'C:\\Program Files\\HLAE\\ffmpeg\\ffmpeg.ini';
  window.__mockInvokeHandlers.link_hlae_ffmpeg = ({ elevated }) => (elevated ? { ini } : { ini, needs_elevation: true });
  const { linkHlaeToFfmpeg } = await import('/src/config_wiring.js');
  linkHlaeToFfmpeg();
});

test('the administrator question opens over Setup, and its yes asks Windows', async ({ page }) => {
  await bootFor(page, 'setup');
  await openPopUp(page, 'setup');
  await linkInProtectedFolder(page);
  const asked = page.locator('#themed-confirm-modal');
  await expect(asked.locator('h2')).toHaveText('Administrator rights needed');
  expect(await windowsBoxes(page)).toEqual([]);
  await asked.getByRole('button', { name: 'Ask Windows for permission' }).click();
  await expect.poll(async () => (await calls(page, 'link_hlae_ffmpeg')).map((c) => !!c.args.elevated)).toEqual([false, true]);
});

test('with the new look off the administrator question is Windows’ box', async ({ page }) => {
  await bootFor(page, 'setup', { on: false });
  await linkInProtectedFolder(page);
  await expect.poll(async () => (await windowsBoxes(page)).map((box) => box.title)).toEqual(['Administrator rights needed']);
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
});

test('a map file’s download is the same dark card as the messages', async ({ page }) => {
  await bootPopUps(page);
  await showMessages(page);
  await page.evaluate(async () => {
    const { fetchWads } = await import('/src/missing_wads.js');
    fetchWads(['dod_anzio.wad'], 'C:/Games/Half-Life/hl.exe', { get: () => new Promise(() => {}) });
  });
  const look = (locator) => locator.evaluate((el) => ['backgroundColor', 'borderRadius', 'color'].map((p) => getComputedStyle(el)[p]));
  expect(await look(page.locator('#wad-download-status'))).toEqual(await look(page.locator('.toast').first()));
  const cancel = page.locator('#wad-download-cancel');
  await cancel.hover();
  await expect(cancel).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

test('messages in the corner are dark cards, their buttons inside them', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootPopUps(page);
  await showMessages(page);
  const messages = page.locator('#toast-container .toast');
  await expect(messages).toHaveCount(4);
  const backgrounds = await messages.evaluateAll((all) => [...new Set(all.map((m) => getComputedStyle(m).backgroundColor))]);
  expect(backgrounds).toHaveLength(1);
  const outside = await messages.evaluateAll((all) => all.flatMap((m) => {
    const card = m.getBoundingClientRect();
    return [...m.querySelectorAll('button')].filter((b) => b.getBoundingClientRect().right > card.right).map((b) => b.textContent);
  }));
  expect(outside).toEqual([]);
});
