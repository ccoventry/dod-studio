// setup_window.js
// The Setup window (#599): its steps, one at a time, each with a status and a
// way past it. The new look shows it as a page (setup_page.js), with a
// question first that decides the steps (setup_question.js). It draws from the
// snapshot setup_wiring.js keeps and calls back for every action (pickers, the
// FFmpeg link, the demo scan), so it does no IPC of its own. Step 1 explains
// how to make a movie copy of the dod folder, and its Make a movie copy…
// button opens movie_copy_ui.js's dialog (#939).
import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';
import { closeOnEscape, ignoreHeldPress, returnDialogFocus, takeDialogFocus } from './dialog_focus.js';
import { redrawKeepingFocus } from './redraw_focus.js';
import { doneSummary } from './setup_card.js';
import { languageFileNote, languageFileButton, isListedFolder, gameFolderOptions } from './game_folder.js';
import { newerHlaeHtml } from './hlae_update.js';
import { questionHtml, wireQuestion, SUGGESTED_USE } from './setup_question.js';
import {
  defaultDemoFolder,
  folderDrive,
  formatBytes,
  EXE_NAMES,
  usesPlayFolder,
  sameDriveFolders,
  setupChecklist,
  stepIndex,
  wrongExeName,
} from './setup_checklist.js';

const answerNote = (use) => STRINGS.SETUP_PAGE.ANSWERS[use] ?? STRINGS.SETUP_PAGE.USE_NOT_ANSWERED;

/**
 * The Studio-FFmpeg row's dot and text. A problem comes first, so a picked
 * path that is not there names itself (#1658); with nothing found and no
 * problem the row says it isn't on the Windows PATH.
 */
export function ffmpegAppRow(snap, S) {
  if (snap.appFfmpegProblem) return { kind: 'bad', text: S.ffmpegAppProblem(snap.appFfmpegProblem) };
  if (!snap.appFfmpeg) return { kind: 'warn', text: S.FFMPEG_APP_MISSING };
  return { kind: 'ok', text: S.FFMPEG_APP_FOUND };
}

/** Sent to #setup-modal by the new look when another page takes Setup's place. */
export const SETUP_LEFT = 'setup-left';

/** What is wrong with an executable's `path`, given its state from
 *  diagnose_executable_paths, or ''. */
export function exeProblem(path, state, expected) {
  if (state === 'not_found') return STRINGS.SETUP.PATH_NOT_FOUND;
  if (state === 'not_a_file') return STRINGS.SETUP.PATH_IS_A_FOLDER;
  const wrong = wrongExeName(path, expected);
  return wrong ? STRINGS.SETUP.wrongExe(wrong, expected) : '';
}

/**
 * @param {object} deps
 *   getSnapshot(): the current state (setup_wiring.js's snapshot).
 *   pickHl(), pickHlae(), linkFfmpeg(), openHlaePage(): step actions.
 *   openNewerHlaePage(): the page of the newer HLAE the note names (#1492).
 *   pickFfmpeg(), useHlaeFfmpeg(), openFfmpegPage(): the FFmpeg step's own.
 *   setGameFolder(name): the Half-Life step's game folder pick.
 *   showLanguageFile(): opens Explorer on the language file a dod copy
 *   needs renamed (#925).
 *   openMovieCopy(): opens Make a movie copy (#939).
 *   addFolder(kind), removeFolder(kind, path): kind is 'captures' | 'renders'.
 *   pickDemoFolder(): resolves to a folder or null.
 *   answer(use, { forClips }): the new look's question was answered.
 *   onLeave(): another page took Setup's place, in the new look.
 *   onSkip(): "Skip setup for now". onFinish(demoFolder): the last step's
 *   Finish, with the folder to scan ('' for none).
 */
export function createSetupWindow(deps) {
  const modal = document.querySelector('#setup-modal');
  const stepsEl = document.querySelector('#setup-steps');
  const titleEl = document.querySelector('#setup-step-title');
  const contentEl = document.querySelector('#setup-step-content');
  const backBtn = document.querySelector('#setup-back-btn');
  const nextBtn = document.querySelector('#setup-next-btn');
  const skipBtn = document.querySelector('#setup-skip-btn');
  // On the new look's page it is out of the window (setup_page.js).
  const box = modal?.querySelector('.modal-content');
  const S = STRINGS.SETUP;

  let index = 0;
  // The step drawn last: another one starts at its top, a redraw stays put.
  let drawnIndex = null;
  // The demo folder Finish scans. Starts as the movie copy's dod folder.
  let demoFolder = null;
  // Whether that one was picked rather than suggested: a picked one waits for Finish,
  // through a visit to another page of the new look too (setup_page.js).
  let folderPicked = false;

  /** Puts the keyboard on the box, where no key presses anything. */
  function focusBox() {
    box.tabIndex = -1;
    box.focus({ preventScroll: true });
  }

  function isOpen() {
    return !!modal && modal.style.display !== 'none';
  }

  function open(step = 0) {
    if (!modal) return;
    index = typeof step === 'number' ? step : stepIndex(stepsNow(), step);
    if (!folderPicked) demoFolder = null;
    drawnIndex = null;
    modal.style.display = 'flex';
    render();
    // Nothing in the new look, where its box is on a page. The checklist's buttons are
    // drawn again behind it, so the one that opened it can be gone as it closes.
    takeDialogFocus(modal, null, { returnTo: () => document.querySelector('.nav-tab-btn.active') });
  }

  function close() {
    demoFolder = null;
    folderPicked = false;
    if (!modal) return;
    modal.style.display = 'none';
    returnDialogFocus(modal);
  }

  modal?.addEventListener(SETUP_LEFT, () => {
    modal.style.display = 'none';
    deps.onLeave();
  });

  const stepsNow = () => setupChecklist(deps.getSnapshot()).steps;

  /** Goes to another step. Leaving the question takes the answer that is ticked, which
   *  draws the steps again. */
  function goTo(next) {
    const leavesQuestion = stepsNow()[index].key === 'use' && next !== index;
    index = next;
    if (leavesQuestion && deps.getSnapshot().use === '') deps.answer(SUGGESTED_USE, { forClips: false });
    else render();
  }

  function status(kind, text) {
    return `<span class="setup-status"><span class="setup-dot ${kind}"></span>${escapeHtml(text)}</span>`;
  }

  // A path that may wrap: a break opportunity after each folder separator,
  // so a long one breaks between folders rather than mid-name.
  function pathHtml(path) {
    return escapeHtml(path).replace(/([\\/])/g, '$1<wbr>');
  }

  function pathRow(path, buttonId, buttonLabel) {
    const shown = path
      ? `<span class="setup-path">${pathHtml(path)}</span>`
      : `<span class="setup-path empty">${escapeHtml(S.NOT_SET)}</span>`;
    return `<div class="setup-path-row">${shown}<button type="button" id="${buttonId}">${escapeHtml(buttonLabel)}</button></div>`;
  }

  function exeStatus(path, state, foundText, expected) {
    if (!path) return '';
    const problem = exeProblem(path, state, expected);
    if (problem) return status('bad', problem);
    return status('ok', foundText);
  }

  function hlStep(snap) {
    const build = snap.hlBuild && !wrongExeName(snap.hlPath, EXE_NAMES.hl) ?`<span class="setup-chip ${snap.hlBuild === 'anniversary' ? 'ok' : 'info'}">${escapeHtml(S.HL_BUILD[snap.hlBuild])}</span>` : '';
    const playWarn = usesPlayFolder(snap.hlPath, snap.gameFolder)
      ? `<div class="setup-note warn" id="setup-hl-play-warning">${escapeHtml(S.HL_DOD_FOLDER)}</div>` : '';
    const languageNote = languageFileNote(snap.gameFolderLanguage);
    const languageButton = languageFileButton(snap.gameFolderLanguage);
    const languageWarn = languageNote
      ? `<div class="setup-note warn" id="setup-hl-language-warning">${escapeHtml(languageNote)}${languageButton
        ? `<div class="setup-btn-row setup-note-actions"><button type="button" id="setup-hl-language-show">${escapeHtml(languageButton)}</button></div>` : ''}</div>`
      : '';
    // The saved Game Folder isn't beside this hl.exe (an install switched
    // by Browse): Configuration's own line for it, not a language warning.
    const folders = snap.gameFolders || [];
    const folderWarn = folders.length && !isListedFolder(folders, snap.gameFolder)
      ? `<div class="setup-note warn" id="setup-hl-folder-missing">${escapeHtml(STRINGS.CAPTURE_CONFIG.gameFolderMissing(snap.gameFolder || 'dod'))}</div>`
      : '';
    return `<div class="setup-note warn" id="setup-hl-online-play">${escapeHtml(S.HL_ONLINE_PLAY)}</div>
      <p>${escapeHtml(S.HL_INTRO)}</p>${movieCopyButton(snap)}
      <div class="setup-note info">${escapeHtml(S.HL_RECOMMEND)}</div>
      <div class="setup-field">
        <div class="setup-field-label">${escapeHtml(S.HL_FIELD)} ${exeStatus(snap.hlPath, snap.hlState, S.HL_FOUND, EXE_NAMES.hl)} ${build}</div>
        ${pathRow(snap.hlPath, 'setup-hl-browse', S.BROWSE)}
      </div>
      ${gameFolderField(snap)}${folderWarn}${playWarn}${languageWarn}`;
  }

  // Make a movie copy (#939): once hl.exe is found with a dod beside it.
  function movieCopyButton(snap) {
    const hasDod = (snap.gameFolders || []).some((f) => f.toLowerCase() === 'dod');
    if (snap.hlState !== 'ok' || !hasDod) return '';
    return `<div class="setup-btn-row"><button type="button" id="setup-hl-movie-copy" title="${escapeHtml(S.MOVIE_COPY.OPEN_TITLE)}">${escapeHtml(S.MOVIE_COPY.OPEN)}</button></div>`;
  }

  // The same setting as Configuration > Paths > Game Folder: the folders
  // beside hl.exe that hold a game, so a dod_movies copy is one pick away.
  function gameFolderField(snap) {
    const current = snap.gameFolder || 'dod';
    const folders = snap.gameFolders || [];
    const select = folders.length
      // A saved folder that isn't there shows as such, as in Configuration.
      ? `<select id="setup-game-folder">${gameFolderOptions(folders, current).map((o) =>
          `<option value="${escapeHtml(o.value)}"${o.selected ? ' selected' : ''}>${escapeHtml(o.missing
            ? STRINGS.CAPTURE_CONFIG.gameFolderNotFoundOption(o.value) : o.value)}</option>`).join('')}</select>`
      : `<span class="setup-path empty">${escapeHtml(S.GAME_FOLDER_NONE)}</span>`;
    return `<div class="setup-field">
        <div class="setup-field-label">${escapeHtml(S.GAME_FOLDER_FIELD)}</div>
        <div class="setup-path-row">${select}</div>
      </div>`;
  }

  function hlaeStep(snap) {
    return `<p>${escapeHtml(S.HLAE_INTRO)}</p>
      <div class="setup-btn-row"><button type="button" id="setup-hlae-get">${escapeHtml(S.HLAE_GET)}</button></div>
      <div class="setup-field">
        <div class="setup-field-label">${escapeHtml(S.HLAE_FIELD)} ${exeStatus(snap.hlaePath, snap.hlaeState, S.HLAE_FOUND, EXE_NAMES.hlae)}</div>
        ${pathRow(snap.hlaePath, 'setup-hlae-browse', S.BROWSE)}
      </div>${newerHlaeHtml(snap.newerHlae)}`;
  }

  function ffmpegStep(snap) {
    const intro = `<p>${escapeHtml(S.FFMPEG_INTRO)}</p>`;
    if (!snap.hlaePath) return `${intro}<div class="setup-note info">${escapeHtml(S.FFMPEG_NEEDS_HLAE)}</div>`;
    if (snap.ffmpegUsable == null) return `${intro}${status('', S.FFMPEG_CHECKING)}`;

    // DoD Studio's own FFmpeg first: Render and Finish clips use it, and the
    // link below writes it into HLAE's ini. A fresh install has only the bare
    // name `ffmpeg`, which most unzipped copies are not on PATH for.
    const app = ffmpegAppRow(snap, S);
    const appStatus = status(app.kind, app.text);
    let body = `<div class="setup-btn-row"><button type="button" id="setup-ffmpeg-get">${escapeHtml(S.FFMPEG_GET)}</button></div>
      <div class="setup-field">
        <div class="setup-field-label">${escapeHtml(S.FFMPEG_FIELD)} ${appStatus}</div>
        ${pathRow(snap.appFfmpeg || '', 'setup-ffmpeg-browse', S.BROWSE)}
      </div>`;
    if (!snap.appFfmpeg && snap.hlaeBundledFfmpeg) {
      body += `<div class="setup-note info">${escapeHtml(S.ffmpegHlaeHasOne(snap.hlaeBundledFfmpeg))}</div>
        <div class="setup-btn-row"><button type="button" id="setup-ffmpeg-use-hlae">${escapeHtml(S.FFMPEG_USE_HLAE)}</button></div>`;
    }

    let hlae;
    if (snap.ffmpegUsable) hlae = status('ok', S.FFMPEG_FOUND);
    else {
      // An ini HLAE reads first, pointing at a file that isn't there: name it,
      // since HLAE may well have an FFmpeg of its own that it is not using.
      hlae = status('warn', snap.hlaeStaleIni
        ? S.ffmpegStaleIni(snap.hlaeStaleIni.ini, snap.hlaeStaleIni.target)
        : S.FFMPEG_MISSING);
      if (snap.ffmpegCanLink && snap.appFfmpeg && !snap.appFfmpegProblem) {
        hlae += `<div class="setup-btn-row"><button type="button" id="setup-ffmpeg-link">${escapeHtml(STRINGS.CAPTURE_CONFIG.HLAE_FFMPEG_LINK_BUTTON)}</button></div>
          <p class="setup-muted">${escapeHtml(S.FFMPEG_LINK_NOTE)}</p>`;
      } else if (snap.ffmpegCanLink) {
        hlae += `<p class="setup-muted">${escapeHtml(S.FFMPEG_PICK_FIRST)}</p>`;
      }
    }
    body += `<div class="setup-field"><div class="setup-field-label">${escapeHtml(S.FFMPEG_HLAE_LABEL)}</div>${hlae}</div>`;
    return `${intro}${body}`;
  }

  function folderStep(kind, snap) {
    const list = (kind === 'captures' ? snap.targetDrives : snap.renderExportDirs) || [];
    const rows = list.map((f) => {
      let free = '';
      if (typeof f.freeBytes === 'number') {
        free = f.freeBytes > 0 ? S.freeOn(formatBytes(f.freeBytes), folderDrive(f)) : S.NO_SPACE_FOUND;
      }
      return `<div class="setup-path-row"><span class="setup-path">${pathHtml(f.path)}<span class="setup-free">${escapeHtml(free)}</span></span>
        <button type="button" class="setup-folder-remove" data-path="${escapeHtml(f.path)}">${escapeHtml(S.REMOVE)}</button></div>`;
    }).join('') || `<div class="setup-path-row"><span class="setup-path empty">${escapeHtml(S.NO_FOLDERS_YET)}</span></div>`;
    const intro = kind === 'captures' ? S.CAPTURES_INTRO : S.RENDERS_INTRO;
    const field = kind === 'captures' ? S.CAPTURES_FIELD : S.RENDERS_FIELD;
    const sameDrive = sameDriveFolders(list)
      .map((r) => `<div class="setup-note warn setup-same-drive">${escapeHtml(S.sameDrive(r.path, r.drive, r.first))}</div>`)
      .join('');
    return `<p>${escapeHtml(intro)}</p>
      <div class="setup-field"><div class="setup-field-label">${escapeHtml(field)}</div>${rows}</div>${sameDrive}
      <div class="setup-btn-row"><button type="button" id="setup-folder-add">${escapeHtml(list.length ? S.ADD_ANOTHER_DRIVE : S.ADD_FOLDER)}</button></div>`;
  }

  function demosStep(snap, done) {
    // Suggested only while no demos are set up: someone who already has a
    // queue should not get a whole dod folder scanned into it by Finish.
    if (demoFolder == null) demoFolder = done ? '' : defaultDemoFolder(snap.hlPath);
    const shown = demoFolder
      ? `<span class="setup-path">${pathHtml(demoFolder)}</span>`
      : `<span class="setup-path empty">${escapeHtml(S.DEMOS_NONE)}</span>`;
    return `<p>${escapeHtml(S.DEMOS_INTRO)}</p>
      <div class="setup-field"><div class="setup-field-label">${escapeHtml(S.DEMOS_FIELD)}</div>
        <div class="setup-path-row">${shown}<button type="button" id="setup-demos-browse">${escapeHtml(S.BROWSE)}</button></div>
      </div>
      ${demoFolder ? `<p class="setup-muted">${escapeHtml(S.DEMOS_FINISH_NOTE)}</p>` : ''}`;
  }

  /** The question, drawn again at a pick: the keyboard stays on the radio it was on. */
  function drawQuestion(use) {
    const on = contentEl.contains(document.activeElement) && document.activeElement.id;
    contentEl.innerHTML = questionHtml(use);
    wireQuestion(contentEl, deps.answer);
    if (on) contentEl.querySelector(`#${on}`)?.focus();
  }

  const STEP_TITLES = {
    use: STRINGS.SETUP_PAGE.USE_TITLE,
    hl: S.HL_TITLE, hlae: S.HLAE_TITLE, ffmpeg: S.FFMPEG_TITLE,
    captures: S.CAPTURES_TITLE, renders: S.RENDERS_TITLE, demos: S.DEMOS_TITLE,
  };

  function render() {
    if (!isOpen()) return;
    const snap = deps.getSnapshot();
    const checklist = setupChecklist(snap);
    const { key } = checklist.steps[index];

    // `data-name` and `data-note`: a step's name and the line under it on the new
    // look's page (setup_page.js).
    stepsEl.innerHTML = checklist.steps.map((s, i) => {
      const cls = [s.done ? 'done' : '', i === index ? 'now' : ''].filter(Boolean).join(' ');
      const tick = s.done ? '✓ ' : '';
      const note = s.key === 'use' ? answerNote(snap.use) : s.done ? doneSummary(s.key, snap) : S.CARD_TODO[s.key];
      return `<li class="${cls}" data-index="${i}" data-name="${escapeHtml(S.STEP_TABS[s.key])}" data-note="${escapeHtml(note)}" title="${escapeHtml(s.required ? S.REQUIRED : S.OPTIONAL)}">${tick}${escapeHtml(S.STEP_TABS[s.key])}</li>`;
    }).join('');
    stepsEl.querySelectorAll('li').forEach((li) => {
      li.addEventListener('click', () => goTo(Number(li.dataset.index)));
    });

    titleEl.textContent = `${index + 1}. ${STEP_TITLES[key]}`;
    const hadFocus = contentEl.contains(document.activeElement);
    redrawKeepingFocus(contentEl, '.setup-path-row', () => drawStep(key, snap, checklist));
    if (hadFocus && !contentEl.contains(document.activeElement)) focusBox();

    const last = index === checklist.steps.length - 1;
    const onBack = document.activeElement === backBtn;
    backBtn.disabled = index === 0;
    if (backBtn.disabled && onBack) focusBox();
    // The question always has an answer ticked, so there is nothing to skip.
    nextBtn.textContent = last ? S.FINISH : (key === 'use' || checklist.steps[index].done ? S.NEXT : S.SKIP_STEP);
  }

  /** Draws the content of the step `key`. */
  function drawStep(key, snap, checklist) {
    const warnings = () => [...contentEl.querySelectorAll('.setup-note.warn')];
    const warned = warnings().map((note) => note.textContent);
    if (key === 'use') drawQuestion(snap.use);
    else if (key === 'hl') contentEl.innerHTML = hlStep(snap);
    else if (key === 'hlae') contentEl.innerHTML = hlaeStep(snap);
    else if (key === 'ffmpeg') contentEl.innerHTML = ffmpegStep(snap);
    else if (key === 'captures' || key === 'renders') contentEl.innerHTML = folderStep(key, snap);
    else contentEl.innerHTML = demosStep(snap, checklist.steps[index].done);
    if (drawnIndex !== index) contentEl.scrollTop = 0;
    // A redraw can bring warnings that land below the step's visible part. The first of
    // them last: it is the one to see where they don't all fit.
    else warnings().filter((note) => !warned.includes(note.textContent)).reverse().forEach((note) => note.scrollIntoView({ block: 'nearest' }));
    drawnIndex = index;

    const on = (id, fn) => contentEl.querySelector(`#${id}`)?.addEventListener('click', fn);
    on('setup-hl-browse', () => deps.pickHl());
    contentEl.querySelector('#setup-game-folder')
      ?.addEventListener('change', async (e) => {
        await deps.setGameFolder(e.target.value);
        // A warning about the folder is the step's last line, below this list.
        contentEl.querySelector('.setup-note.warn:last-child')?.scrollIntoView({ block: 'nearest' });
      });
    on('setup-hl-language-show', () => deps.showLanguageFile());
    on('setup-hl-movie-copy', () => deps.openMovieCopy());
    on('setup-hlae-browse', () => deps.pickHlae());
    on('setup-hlae-get', () => deps.openHlaePage());
    on('setup-hlae-newer-open', () => deps.openNewerHlaePage());
    on('setup-ffmpeg-get', () => deps.openFfmpegPage());
    on('setup-ffmpeg-browse', () => deps.pickFfmpeg());
    on('setup-ffmpeg-use-hlae', () => deps.useHlaeFfmpeg());
    on('setup-ffmpeg-link', async (e) => {
      e.currentTarget.disabled = true;
      focusBox();
      await deps.linkFfmpeg();
    });
    on('setup-folder-add', () => deps.addFolder(key));
    contentEl.querySelectorAll('.setup-folder-remove').forEach((btn) => {
      btn.addEventListener('click', () => {
        // Held down, Enter would go on to the folder that takes this one's place.
        ignoreHeldPress();
        deps.removeFolder(key, btn.dataset.path);
      });
    });
    on('setup-demos-browse', async () => {
      const picked = await deps.pickDemoFolder();
      if (picked) { demoFolder = picked; folderPicked = true; render(); }
    });
  }

  backBtn?.addEventListener('click', () => {
    if (index > 0) goTo(index - 1);
  });
  nextBtn?.addEventListener('click', () => {
    const steps = stepsNow();
    if (index < steps.length - 1) { goTo(index + 1); return; }
    // An answer without the Demos step scans nothing, whatever was suggested before it.
    const folder = (steps[index].key === 'demos' && demoFolder) || '';
    close();
    deps.onFinish(folder);
  });
  const skip = () => {
    close();
    deps.onSkip();
  };
  skipBtn?.addEventListener('click', skip);
  if (modal) closeOnEscape(modal, skip);

  return { open, close, isOpen, render };
}
