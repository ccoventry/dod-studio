// setup_card.js and setup_window.js — the Highlights page's setup checklist and
// the Setup window (#599).
//
// Pins what a new user sees: the card's count and one fix button per row, the
// card going away once the required steps are set, the window's Steam-install
// warning and build chip, folders listed with their free space, Skip and
// Finish.
import { test, expect } from './fixtures.js';

async function loadHarness(page) {
  await page.goto('/tests/e2e/setup.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const calls = (page) => page.evaluate(() => window.__calls);

test('the card counts what is done and offers a fix on each missing row', async ({ page }) => {
  await loadHarness(page);
  const card = page.locator('#setup-card');
  await expect(card).toBeVisible();
  await expect(card.locator('.setup-chip')).toHaveText('2 of 6');
  await expect(card.locator('.setup-row')).toHaveCount(6);
  await expect(card.locator('.setup-row.done')).toHaveCount(2);

  await card.locator('.setup-row[data-step="hlae"] button').click();
  expect(await calls(page)).toContainEqual(['fix', 'hlae']);

  // A done row's button opens the window on that step instead.
  await card.locator('.setup-row[data-step="captures"] button').click();
  await expect(page.locator('#setup-modal')).toBeVisible();
  await expect(page.locator('#setup-step-title')).toHaveText('4. Choose where captures go');
  await expect(page.locator('#setup-step-content')).toContainText('412 GB free on D:');
});

// A capture folder on G: that is a junction to F: (#2419): the window names
// the drive the takes land on, which the backend gives as `drive`.
test('the captures step names the drive behind a junction', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__snapshot.targetDrives = [{ path: 'G:\\Captures', drive: 'F:\\', freeBytes: 518 * 1024 ** 3 }];
    window.__draw();
  });
  await page.locator('#setup-card .setup-row[data-step="captures"] button').click();
  await expect(page.locator('#setup-step-content')).toContainText('518 GB free on F:');
  await expect(page.locator('#setup-step-content')).not.toContainText('free on G:');
});

test('the card hides once every required step is set', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__snapshot.hlaePath = 'C:\\HLAE\\HLAE.exe';
    window.__snapshot.hlaeState = 'ok';
    window.__draw();
  });
  await expect(page.locator('#setup-card')).toBeHidden();
});

test("the Half-Life step warns about Steam's own install and names the build", async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => window.__win.open(0));
  const content = page.locator('#setup-step-content');
  await expect(content).toContainText('25th Anniversary build');
  await expect(page.locator('#setup-hl-play-warning')).toBeVisible();
  await content.locator('#setup-hl-browse').click();
  expect(await calls(page)).toContainEqual(['pickHl']);
  // Done, so the footer says Next; the HLAE step is not, so it says Skip.
  await expect(page.locator('#setup-next-btn')).toHaveText('Next');
  await page.locator('#setup-next-btn').click();
  await expect(page.locator('#setup-next-btn')).toHaveText('Skip this step');
  await page.locator('#setup-hlae-get').click();
  expect(await calls(page)).toContainEqual(['openHlaePage']);
});

test('the first step opens with the line about game servers, whatever is picked', async ({ page }) => {
  await loadHarness(page);
  const note = page.locator('#setup-step-content > :first-child');
  // A fresh install: nothing picked yet.
  await page.evaluate(() => {
    Object.assign(window.__snapshot, { hlPath: '', hlState: 'empty', hlBuild: null });
    window.__win.open(0);
  });
  await expect(note).toHaveText("Don't join a game server from a game DoD Studio started: play from Steam as usual.");
  await expect(note).toBeVisible();
  // It stays with a movie copy picked, which drops the dod folder's own note.
  await page.evaluate(() => {
    Object.assign(window.__snapshot, {
      hlPath: 'C:\\Steam\\steamapps\\common\\Half-Life\\hl.exe', hlState: 'ok',
      gameFolder: 'dod_movies', gameFolders: ['dod', 'dod_movies'],
    });
    window.__win.render();
  });
  await expect(page.locator('#setup-hl-play-warning')).toHaveCount(0);
  await expect(page.locator('#setup-hl-online-play')).toBeVisible();
  await page.locator('#setup-next-btn').click();
  await expect(page.locator('#setup-hl-online-play')).toHaveCount(0);
});

test('the Half-Life step offers Make a movie copy once hl.exe has a dod beside it (#939)', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => window.__win.open(0));
  // No folders listed yet: nothing to copy.
  await expect(page.locator('#setup-hl-movie-copy')).toHaveCount(0);
  await page.evaluate(() => {
    Object.assign(window.__snapshot, { gameFolder: 'dod', gameFolders: ['dod', 'valve'] });
    window.__win.render();
  });
  await page.locator('#setup-hl-movie-copy').click();
  expect(await calls(page)).toContainEqual(['openMovieCopy']);
  await page.evaluate(() => {
    window.__snapshot.hlState = 'not_found';
    window.__win.render();
  });
  await expect(page.locator('#setup-hl-movie-copy')).toHaveCount(0);
});

// A step taller than its box, as in a low window (the harness loads no stylesheet).
test('a warning that a pick brings is scrolled into view, and one already there is not (part of #2273)', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    Object.assign(window.__snapshot, { gameFolder: 'dod_movies', gameFolders: ['dod', 'dod_movies'] });
    document.querySelector('#setup-step-content').style.cssText = 'height: 90px; overflow-y: auto;';
    window.__win.open(0);
  });
  const content = page.locator('#setup-step-content');
  const inBox = (id) => page.locator(id).evaluate((note) => {
    const box = note.closest('#setup-step-content').getBoundingClientRect();
    const own = note.getBoundingClientRect();
    return own.top < box.bottom && own.bottom <= box.bottom + 1;
  });
  // Another hl.exe picked with Browse, whose install has no dod_movies.
  await page.evaluate(() => {
    window.__snapshot.gameFolders = ['dod'];
    window.__win.render();
  });
  expect(await inBox('#setup-hl-folder-missing')).toBe(true);
  // Two at once, Steam's own hl.exe with no dod: both in view.
  await page.evaluate(() => {
    document.querySelector('#setup-step-content').style.height = '140px';
    window.__snapshot.gameFolders = ['dod', 'dod_movies'];
    window.__win.render();
  });
  await expect(page.locator('#setup-hl-folder-missing, #setup-hl-play-warning')).toHaveCount(0);
  await content.evaluate((el) => { el.scrollTop = 0; });
  await page.evaluate(() => {
    Object.assign(window.__snapshot, { gameFolder: 'dod', gameFolders: ['valve'] });
    window.__win.render();
  });
  expect(await inBox('#setup-hl-folder-missing')).toBe(true);
  expect(await inBox('#setup-hl-play-warning')).toBe(true);
  // In a box too low for both, the first is the one in view.
  await page.evaluate(() => {
    Object.assign(window.__snapshot, { gameFolder: 'dod_movies', gameFolders: ['dod', 'dod_movies'] });
    window.__win.render();
    document.querySelector('#setup-step-content').style.height = '40px';
    document.querySelector('#setup-step-content').scrollTop = 0;
    Object.assign(window.__snapshot, { gameFolder: 'dod', gameFolders: ['valve'] });
    window.__win.render();
  });
  const [top, noteTop] = await page.locator('#setup-hl-folder-missing')
    .evaluate((note) => [note.closest('#setup-step-content'), note].map((el) => el.getBoundingClientRect().top));
  expect(noteTop).toBeGreaterThanOrEqual(top - 1);
  expect(await inBox('#setup-hl-folder-missing')).toBe(true);
  // Scrolled back up, a redraw that brings nothing new leaves the step where it is.
  await content.evaluate((el) => { el.scrollTop = 0; });
  await page.evaluate(() => window.__win.render());
  expect(await content.evaluate((el) => el.scrollTop)).toBe(0);
});

test("the Half-Life step picks a copy of the dod folder, and the note goes once it's picked", async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    Object.assign(window.__snapshot, { gameFolder: 'dod', gameFolders: ['dod', 'dod_movies', 'valve'] });
    window.__win.open(0);
  });
  await expect(page.locator('#setup-hl-play-warning')).toContainText('copy the dod folder');
  await page.locator('#setup-game-folder').selectOption('dod_movies');
  expect(await calls(page)).toContainEqual(['setGameFolder', 'dod_movies']);
  await page.evaluate(() => {
    window.__snapshot.gameFolder = 'dod_movies';
    window.__win.render();
  });
  await expect(page.locator('#setup-hl-play-warning')).toHaveCount(0);
  await expect(page.locator('#setup-game-folder')).toHaveValue('dod_movies');
});

test('a saved Game Folder this install lacks is named as missing, with no language warning', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    Object.assign(window.__snapshot, { gameFolder: 'dod_movies', gameFolders: ['dod'], gameFolderLanguage: null });
    window.__win.open(0);
  });
  await expect(page.locator('#setup-hl-folder-missing')).toContainText('no "dod_movies" folder beside hl.exe');
  await expect(page.locator('#setup-game-folder')).toHaveValue('dod_movies');
  await expect(page.locator('#setup-game-folder option:checked')).toHaveText('dod_movies (not found beside hl.exe)');
  await expect(page.locator('#setup-hl-language-warning')).toHaveCount(0);
  await page.locator('#setup-game-folder').selectOption('dod');
  expect(await calls(page)).toContainEqual(['setGameFolder', 'dod']);
});

test('the FFmpeg step lets a fresh install pick ffmpeg.exe before pointing HLAE at it', async ({ page }) => {
  await loadHarness(page);
  // A fresh install: the bare `ffmpeg` is on no PATH folder, HLAE has no ini.
  await page.evaluate(() => {
    Object.assign(window.__snapshot, {
      hlaePath: 'C:\\HLAE\\HLAE.exe', hlaeState: 'ok',
      ffmpegUsable: false, ffmpegCanLink: true, appFfmpeg: '', appFfmpegProblem: null, hlaeBundledFfmpeg: null,
    });
    window.__win.open('ffmpeg');
  });
  const content = page.locator('#setup-step-content');
  await expect(content).toContainText("Not found: it isn't on the Windows PATH");
  await expect(content).toContainText('Pick ffmpeg.exe above first');
  await expect(page.locator('#setup-ffmpeg-link')).toHaveCount(0);
  await page.locator('#setup-ffmpeg-browse').click();
  await page.locator('#setup-ffmpeg-get').click();
  expect(await calls(page)).toContainEqual(['pickFfmpeg']);
  expect(await calls(page)).toContainEqual(['openFfmpegPage']);
  await expect(page.locator('#setup-next-btn')).toHaveText('Skip this step');

  // Picked: the HLAE row now offers the link.
  await page.evaluate(() => {
    window.__snapshot.appFfmpeg = 'C:\\Programs\\FFmpeg\\ffmpeg.exe';
    window.__win.render();
  });
  await expect(content).toContainText('Found FFmpeg.');
  await expect(page.locator('#setup-ffmpeg-link')).toBeVisible();

  // Off while it works, so the keyboard waits on the window's box.
  await page.locator('#setup-ffmpeg-link').focus();
  await page.keyboard.press('Enter');
  expect(await calls(page)).toContainEqual(['linkFfmpeg']);
  await expect(page.locator('#setup-modal .modal-content')).toBeFocused();
});

test("the FFmpeg step offers HLAE's own copy when DoD Studio has none", async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    Object.assign(window.__snapshot, {
      hlaePath: 'C:\\HLAE\\HLAE.exe', hlaeState: 'ok',
      ffmpegUsable: true, ffmpegCanLink: false, appFfmpeg: '',
      hlaeBundledFfmpeg: 'C:\\HLAE\\ffmpeg\\bin\\ffmpeg.exe',
    });
    window.__win.open('ffmpeg');
  });
  await expect(page.locator('#setup-step-content')).toContainText('HLAE has its own FFmpeg (C:\\HLAE\\ffmpeg\\bin\\ffmpeg.exe)');
  // HLAE can record video, but Render can't yet, so the step is not done.
  await expect(page.locator('#setup-next-btn')).toHaveText('Skip this step');
  await page.locator('#setup-ffmpeg-use-hlae').click();
  expect(await calls(page)).toContainEqual(['useHlaeFfmpeg']);
});

test('the demo step suggests the movie copy\'s dod folder and Finish hands it over', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => window.__win.open('demos'));
  await expect(page.locator('#setup-step-content')).toContainText('C:\\Steam\\steamapps\\common\\Half-Life\\dod');
  await page.locator('#setup-demos-browse').click();
  await expect(page.locator('#setup-step-content')).toContainText('E:\\Demos');
  await expect(page.locator('#setup-next-btn')).toHaveText('Finish');
  await page.locator('#setup-next-btn').click();
  await expect(page.locator('#setup-modal')).toBeHidden();
  expect(await calls(page)).toContainEqual(['onFinish', 'E:\\Demos']);
});

test('Skip setup for now closes the window', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => window.__win.open(2));
  await page.locator('#setup-skip-btn').click();
  await expect(page.locator('#setup-modal')).toBeHidden();
  expect(await calls(page)).toContainEqual(['onSkip']);
});

test('holds the keyboard: Tab stays inside, a redraw keeps its place, and Esc skips (#2273)', async ({ page }) => {
  await loadHarness(page);
  const opener = page.locator('#setup-card .setup-row[data-step="captures"] button');
  await opener.focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('#setup-modal .modal-content')).toBeFocused();
  await page.locator('#setup-next-btn').focus();
  await page.keyboard.press('Tab');
  await expect(page.locator('#setup-step-content .setup-folder-remove')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(page.locator('#setup-next-btn')).toBeFocused();

  await page.locator('#setup-folder-add').focus();
  await page.evaluate(() => window.__win.render());
  await expect(page.locator('#setup-folder-add')).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(page.locator('#setup-modal')).toBeHidden();
  expect(await calls(page)).toContainEqual(['onSkip']);
  await expect(opener).toBeFocused();
});
