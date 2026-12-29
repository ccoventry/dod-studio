// hd_pane.js — the HD Textures page (#372): what is built under
// <game>/dod_addon/dodstudio_hd (dod/ from before #415), the movie.cfg lines to use it, downloading the
// upscaler (and a Python when the PC has none), running the build, the
// style comparison sheet, which maps to build (hd_maps.txt), the user's own
// styles (my_styles.txt), and the
// textures the game last reported as kept original (the misses view).
// The build is goldsrc-hooks/tools/hd's own scripts, so this page and the
// command line always make the same files.

import { listen } from '@tauri-apps/api/event';
import { pickPath } from './pick_path.js';
import {
  hdStatus, hdSetupTools, hdBuild, hdCancel, hdSetPython, hdSetUpscaler, hdMisses, hdSaveStyle, hdRemoveStyle,
  hdPreview, hdSaveMapList, hdWorldCoverage,
} from './ipc_bridge.js';
import { showToast } from './toast.js';
import { watchWork } from './running_work.js';
import { STRINGS } from './strings.js';
import { placesNow } from './place_names.js';
import { durationText } from './time_format.js';
import {
  mostPerType, styleGaps, gapsSentence, mapCoverage, coverageSentence, uncoveredChosen, mapListWarning,
} from './hd_coverage.js';
import { glMaxSizeLine } from './hd_gl_max_size.js';
import { renderOutdated } from './hd_outdated.js';
import {
  formatSize, setupStartView, setupView, buildStartView, buildView, coverageView,
} from './hd_progress.js';
import { drawBar } from './step_bar.js';
import { downloadJobId } from './download_progress.js';

// The order the build runs types in (quickest first), as build_all.py's TYPES.
const BUILD_TYPES = ['sky', 'decals', 'sprites', 'models', 'detail', 'world'];

export function initHdPane() {
  const statusText = document.querySelector('#hd-status-text');
  const statusHead = document.querySelector('#hd-status-head');
  const statusBody = document.querySelector('#hd-status-body');
  const refreshBtn = document.querySelector('#hd-refresh-btn');
  const styleSelect = document.querySelector('#hd-style-select');
  const cfgLines = document.querySelector('#hd-cfg-lines');
  const glMaxSize = document.querySelector('#hd-gl-max-size');
  const outdatedBox = document.querySelector('#hd-outdated');
  const copyBtn = document.querySelector('#hd-copy-cfg-btn');
  const toolsText = document.querySelector('#hd-tools-text');
  const upscalerPickBtn = document.querySelector('#hd-upscaler-pick-btn');
  const upscalerResetBtn = document.querySelector('#hd-upscaler-reset-btn');
  const pythonText = document.querySelector('#hd-python-text');
  const pythonPickBtn = document.querySelector('#hd-python-pick-btn');
  const pythonResetBtn = document.querySelector('#hd-python-reset-btn');
  const setupBtn = document.querySelector('#hd-setup-btn');
  const cancelBtn = document.querySelector('#hd-setup-cancel-btn');
  const progressText = document.querySelector('#hd-setup-progress');
  const setupBar = document.querySelector('#hd-setup-bar');
  const buildStyles = document.querySelector('#hd-build-styles');
  const buildTypes = document.querySelector('#hd-build-types');
  const buildCap = document.querySelector('#hd-build-cap');
  const buildCapHint = document.querySelector('#hd-build-cap-hint');
  const buildBtn = document.querySelector('#hd-build-btn');
  const buildCancelBtn = document.querySelector('#hd-build-cancel-btn');
  const buildProgress = document.querySelector('#hd-build-progress');
  const buildBar = document.querySelector('#hd-build-bar');
  const buildLine = document.querySelector('#hd-build-line');
  const realesrganLine = document.querySelector('#hd-realesrgan-line');
  const footerSummary = document.querySelector('#footer-hd-summary');
  const styleCoverage = document.querySelector('#hd-style-coverage');
  const styleMaps = document.querySelector('#hd-style-maps');
  const styleMapsSummary = document.querySelector('#hd-style-maps-summary');
  const styleMapsGroups = document.querySelector('#hd-style-maps-groups');
  const styleMapWarning = document.querySelector('#hd-style-map-warning');
  const styleMapsProgress = document.querySelector('#hd-style-maps-progress');
  const previewMap = document.querySelector('#hd-preview-map');
  const previewStyles = document.querySelector('#hd-preview-styles');
  const previewBtn = document.querySelector('#hd-preview-btn');
  const previewText = document.querySelector('#hd-preview-text');
  const previewWrap = document.querySelector('#hd-preview-wrap');
  const previewImg = document.querySelector('#hd-preview-img');
  const myStylesText = document.querySelector('#hd-my-styles-text');
  const myStylesList = document.querySelector('#hd-my-styles-list');
  const styleName = document.querySelector('#hd-style-name');
  const styleKind = document.querySelector('#hd-style-kind');
  const styleSharpening = document.querySelector('#hd-style-sharpening');
  const styleModel = document.querySelector('#hd-style-model');
  const styleModelHint = document.querySelector('#hd-style-model-hint');
  const stylePercent = document.querySelector('#hd-style-percent');
  const styleA = document.querySelector('#hd-style-a');
  const styleB = document.querySelector('#hd-style-b');
  const styleLine = document.querySelector('#hd-style-line');
  const styleSaveBtn = document.querySelector('#hd-style-save-btn');
  const styleMessage = document.querySelector('#hd-style-message');
  const mapsFile = document.querySelector('#hd-maps-file');
  const mapsEvery = document.querySelector('#hd-maps-every');
  const mapsEveryLabel = document.querySelector('#hd-maps-every-label');
  const mapsSome = document.querySelector('#hd-maps-some');
  const mapsEditor = document.querySelector('#hd-maps-editor');
  const mapsPatterns = document.querySelector('#hd-maps-patterns');
  const mapsAddBtn = document.querySelector('#hd-maps-add-btn');
  const mapsPatternHint = document.querySelector('#hd-maps-pattern-hint');
  const mapsSearch = document.querySelector('#hd-maps-search');
  const mapsPickedOnly = document.querySelector('#hd-maps-picked-only');
  const mapsLegend = document.querySelector('#hd-maps-legend');
  const mapsAvailable = document.querySelector('#hd-maps-available');
  const mapsSummary = document.querySelector('#hd-maps-summary');
  const mapsSaveBtn = document.querySelector('#hd-maps-save-btn');
  const mapsUndoBtn = document.querySelector('#hd-maps-undo-btn');
  const mapsMessage = document.querySelector('#hd-maps-message');
  const missesBtn = document.querySelector('#hd-misses-btn');
  const missesCommand = document.querySelector('#hd-misses-command');
  const missesCopyBtn = document.querySelector('#hd-misses-copy-btn');
  const missesText = document.querySelector('#hd-misses-text');
  const missesOnPurpose = document.querySelector('#hd-misses-on-purpose');
  const missesMaps = document.querySelector('#hd-misses-maps');
  if (!statusBody || !statusHead) return;

  // The cvar names come from the backend (native::hd), not from here.
  let cvars = null;
  // The last status report, for the selected style's coverage (#426).
  let lastStatus = null;
  // Which maps each style has map textures for (#426): a separate, slower
  // report, fetched after each status refresh. `null` while it is on its way.
  let worldCoverage = null;
  let worldCoverageError = '';
  let worldCoverageLoading = false;
  let worldCoverageProgress = null; // { done, total } from hd_coverage_progress
  let coverageEveryMap = false; // the lists show every map, not only the map list's
  // A download or a build is running: the backend allows one at a time.
  let busy = false;
  // Whether the build can run at all: scripts shipped, and a Python found.
  let canBuild = false;
  // Whether Download has anything to fetch: no complete upscaler folder, or
  // no Python the build can use.
  let nothingMissing = false;

  function gamePath() {
    return document.querySelector('#hl-path-input')?.value?.trim() || '';
  }

  function setBusy(value) {
    busy = value;
    setupBtn.disabled = busy || nothingMissing;
    setupBtn.textContent = nothingMissing ? STRINGS.HD.NOTHING_MISSING_BUTTON : STRINGS.HD.SETUP_BUTTON;
    buildBtn.disabled = busy || !canBuild || !ticked(buildStyles).length || !ticked(buildTypes).length;
    pythonPickBtn.disabled = busy;
    pythonResetBtn.disabled = busy;
    upscalerPickBtn.disabled = busy;
    upscalerResetBtn.disabled = busy;
  }

  const ticked = (container) => [...container.querySelectorAll('input:checked')].map((i) => i.value);

  // The largest side a build makes (native::hd::build::CAPS). Remembered
  // per viewer, and echoed as the gl_max_size line: the game shows textures
  // at that size, whatever was built.
  const STORE_CAP = 'dodstudio.hd.cap';
  function cap() {
    return parseInt(buildCap?.value, 10) || 1024;
  }
  function renderCap() {
    if (buildCapHint) buildCapHint.textContent = STRINGS.HD.CAP_HINTS[cap()] || '';
    renderCfgLines();
  }
  try {
    const saved = localStorage.getItem(STORE_CAP);
    if (saved && buildCap && [...buildCap.options].some((o) => o.value === saved)) buildCap.value = saved;
  } catch { /* storage unavailable */ }
  buildCap?.addEventListener('change', () => {
    try { localStorage.setItem(STORE_CAP, buildCap.value); } catch { /* storage unavailable */ }
    renderCap();
  });
  renderCap();

  function renderCfgLines() {
    if (!cvars || !cfgLines) return;
    // #426: a partial style says so, here and in the lines copied to movie.cfg,
    // and so does a map being built that the style has no textures for.
    const style = styleSelect.value;
    const gaps = gapsSentence(style, styleGaps(lastStatus, style));
    const warning = renderStyleMaps(style);
    cfgLines.textContent = `${cvars.enabled} 1\n${cvars.style} ${style}\ngl_max_size ${cap()}`
      + (gaps ? `\n${STRINGS.HD.cfgGapsComment(gaps)}` : '')
      + (warning ? `\n${STRINGS.HD.cfgGapsComment(warning)}` : '');
    if (styleCoverage) {
      styleCoverage.textContent = gaps;
      styleCoverage.hidden = !gaps;
    }
    // #680: what the install's own configs leave gl_max_size at, against the
    // size the build makes.
    const gl = glMaxSizeLine(lastStatus?.gl_max_size, cap());
    if (glMaxSize) {
      glMaxSize.textContent = gl?.text || '';
      glMaxSize.hidden = !gl;
      glMaxSize.classList.toggle('hd-gl-max-size-low', Boolean(gl?.low));
    }
  }

  // #426: the selected style's maps, as one line that opens to the lists,
  // and the warning about the maps being built that it hasn't covered.
  // Returns the warning, for the cfg lines' comment.
  function renderStyleMaps(style) {
    if (!styleMaps) return '';
    let summary = '';
    let warning = '';
    styleMapsGroups.replaceChildren();
    if (worldCoverageLoading) {
      summary = coverageView(worldCoverageProgress).text;
    } else if (worldCoverageError) {
      summary = STRINGS.HD.coverageFailed(worldCoverageError);
    } else if (worldCoverage) {
      // With a map list in effect the lists show only its maps, unless the
      // user asks for every map; an empty list shows every map.
      const allGroups = mapCoverage(worldCoverage, style);
      const picked = mapMode === 'some' ? [...pickedBy().keys()] : [];
      const onlyPicked = picked.length > 0 && !coverageEveryMap;
      const groups = onlyPicked ? mapCoverage(worldCoverage, style, picked) : allGroups;
      summary = coverageSentence(style, groups, onlyPicked);
      if (picked.length) {
        const label = document.createElement('label');
        label.className = 'hd-hint hd-style-maps-every';
        const box = document.createElement('input');
        box.type = 'checkbox';
        box.checked = coverageEveryMap;
        box.addEventListener('change', () => {
          coverageEveryMap = box.checked;
          renderCfgLines();
        });
        label.append(box, ` ${STRINGS.HD.COVERAGE_SHOW_EVERY_MAP}`);
        styleMapsGroups.appendChild(label);
      }
      if (worldCoverage.unreadable?.length) {
        summary += ` ${STRINGS.HD.coverageUnreadable(worldCoverage.unreadable.length)}`;
      }
      const line = (heading, names) => {
        if (!names.length) return;
        const p = document.createElement('p');
        p.className = 'hd-hint';
        const head = document.createElement('strong');
        head.textContent = heading;
        p.append(head, document.createElement('br'), names.join(', '));
        styleMapsGroups.appendChild(p);
      };
      line(STRINGS.HD.coverageGroupFull(groups.full.length), groups.full);
      line(STRINGS.HD.coverageGroupPart(groups.part.length),
        groups.part.map((m) => STRINGS.HD.coveragePartMap(m.map, m.built, m.total)));
      line(STRINGS.HD.coverageGroupNone(groups.none.length), groups.none);
      if (worldCoverage.unreadable?.length) {
        line(STRINGS.HD.coverageUnreadable(worldCoverage.unreadable.length), worldCoverage.unreadable);
      }
      // A style with no map textures anywhere already says so in the line
      // above; the warning is for one that has some maps but not these.
      if (allGroups.full.length || allGroups.part.length) {
        const listed = mapMode === 'some';
        const chosen = listed ? picked : mapNames();
        warning = mapListWarning(style, uncoveredChosen(worldCoverage, style, chosen), listed);
      }
    }
    styleMapsSummary.textContent = summary;
    styleMapsSummary.title = styleMapsGroups.childElementCount ? STRINGS.HD.COVERAGE_SHOW : '';
    styleMaps.hidden = !summary;
    drawBar(styleMapsProgress, worldCoverageLoading ? coverageView(worldCoverageProgress).bar : null);
    if (styleMapWarning) {
      styleMapWarning.textContent = warning;
      styleMapWarning.hidden = !warning;
    }
    return warning;
  }

  // The coverage scan reads every map (seconds the first time; the backend
  // keeps what it read): it runs after each status refresh without holding
  // the refresh up, one at a time, and a refresh during one runs it again
  // when it ends so the report is never older than the page.
  let coverageAgain = false;
  async function loadCoverage() {
    if (worldCoverageLoading) {
      coverageAgain = true;
      return;
    }
    worldCoverageLoading = true;
    worldCoverageProgress = null;
    renderCfgLines();
    try {
      worldCoverage = (await hdWorldCoverage(gamePath())) || null;
      worldCoverageError = '';
    } catch (err) {
      worldCoverage = null;
      worldCoverageError = String(err);
    } finally {
      worldCoverageLoading = false;
      worldCoverageProgress = null;
      renderCfgLines();
    }
    if (coverageAgain) {
      coverageAgain = false;
      loadCoverage();
    }
  }

  const myStyles = (status) => status.my_styles?.styles || [];

  function allStyles(status) {
    // Built-in styles first, then the user's own (my_styles.txt's, then any
    // other built folder).
    const names = [...status.known_styles, ...myStyles(status).map((s) => s.name), ...status.built_styles];
    return [...new Set(names)];
  }

  function renderStyles(status) {
    const previous = styleSelect.value;
    const built = new Set(status.built_styles);
    styleSelect.innerHTML = '';
    for (const name of allStyles(status)) {
      const option = document.createElement('option');
      option.value = name;
      option.textContent = name
        + (name === status.default_style ? STRINGS.HD.DEFAULT_SUFFIX : '')
        + (built.has(name) ? '' : STRINGS.HD.NOT_BUILT_SUFFIX);
      styleSelect.appendChild(option);
    }
    const pick = [previous, status.default_style, status.built_styles[0]]
      .find((s) => s && built.has(s)) || status.default_style;
    styleSelect.value = pick;
  }

  // One row per style (and `overrides`, last), one column per asset type.
  function renderTable(status) {
    const cell = (tag, text) => {
      const el = document.createElement(tag);
      el.textContent = text;
      return el;
    };
    const head = document.createElement('tr');
    head.append(cell('th', STRINGS.HD.TABLE_STYLE),
      ...status.types.map((t) => cell('th', STRINGS.HD.TYPE_NAMES[t.asset_type] || t.asset_type)));
    statusHead.replaceChildren(head);

    const names = status.types.flatMap((t) => t.folders.filter((f) => f.files > 0).map((f) => f.name));
    const known = allStyles(status);
    const rows = [...new Set(names)].sort((a, b) => {
      const rank = (n) => (n === 'overrides' ? Infinity : known.includes(n) ? known.indexOf(n) : known.length);
      return rank(a) - rank(b) || a.localeCompare(b);
    });

    statusBody.innerHTML = '';
    if (!rows.length) {
      const empty = cell('td', STRINGS.HD.NOTHING_BUILT);
      empty.colSpan = status.types.length + 1;
      const row = document.createElement('tr');
      row.append(empty);
      statusBody.appendChild(row);
      return;
    }
    const most = mostPerType(status);
    for (const name of rows) {
      const row = document.createElement('tr');
      row.append(cell('td', name), ...status.types.map((t) => {
        const folder = t.folders.find((f) => f.name === name && f.files > 0);
        if (!folder) return cell('td', '–');
        // #426: a style with fewer files than the fullest one says so, and
        // every cell says the biggest size it holds. `overrides` is the
        // user's own handful, never measured against the styles.
        const partial = name !== 'overrides' && folder.files < most[t.asset_type];
        const td = cell('td', partial
          ? STRINGS.HD.cellSummaryOf(folder.files, most[t.asset_type], formatSize(folder.bytes))
          : STRINGS.HD.cellSummary(folder.files, formatSize(folder.bytes)));
        if (partial) {
          td.classList.add('hd-cell-partial');
          td.title = STRINGS.HD.CELL_OF_TITLE;
        }
        if (folder.largest_px) {
          const size = document.createElement('div');
          size.className = 'hd-cell-largest';
          size.textContent = STRINGS.HD.largestSize(...folder.largest_px);
          size.title = STRINGS.HD.LARGEST_SIZE_TITLE;
          td.appendChild(size);
        }
        return td;
      }));
      statusBody.appendChild(row);
    }
  }

  // The probe reports modules as imported (`PIL`); people know the packages
  // by the names pip installs them under.
  const PACKAGE_NAMES = { numpy: 'NumPy', PIL: 'Pillow', scipy: 'SciPy' };
  const packages = (missing) => missing.map((m) => PACKAGE_NAMES[m] || m);

  function renderPython(python) {
    const lines = [];
    if (python?.chosen_problem) {
      const p = python.chosen_problem;
      lines.push(STRINGS.HD.pythonChosenProblem(p.exe, p.version, packages(p.missing)));
    }
    if (python?.using) {
      const u = python.using;
      lines.push(STRINGS.HD.pythonUsing(u.source, u.exe, u.version));
    } else if (python?.found_unusable) {
      const p = python.found_unusable;
      lines.push(STRINGS.HD.pythonFoundUnusable(p.exe, p.version, packages(p.missing)));
    } else {
      lines.push(STRINGS.HD.PYTHON_NONE);
    }
    pythonText.textContent = lines.join(' ');
    pythonResetBtn.hidden = !python?.chosen;
  }

  function renderTools(tools) {
    const missing = tools.models.filter((m) => !m.present).map((m) => m.style);
    const lines = [];
    if (tools.chosen && tools.source !== 'chosen') lines.push(STRINGS.HD.upscalerChosenUnused(tools.chosen));
    if (tools.upscaler_present) {
      lines.push(STRINGS.HD.upscalerUsing(tools.source, tools.dir),
        missing.length ? STRINGS.HD.modelsMissing(missing) : STRINGS.HD.ALL_MODELS_PRESENT);
    } else {
      lines.push(STRINGS.HD.UPSCALER_MISSING);
    }
    toolsText.textContent = lines.join(' ');
    upscalerResetBtn.hidden = !tools.chosen;
    realesrganLine.textContent = `set REALESRGAN=${tools.upscaler}`;
  }

  // A checkbox per choice, keeping what the user had ticked across refreshes.
  function renderChoices(container, choices, fallbackChecked) {
    const ticked = new Set([...container.querySelectorAll('input:checked')].map((i) => i.value));
    const firstTime = !container.children.length;
    container.innerHTML = '';
    for (const { value, label, disabled } of choices) {
      const wrap = document.createElement('label');
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.value = value;
      box.disabled = !!disabled;
      box.checked = !disabled && (firstTime ? fallbackChecked(value) : ticked.has(value));
      wrap.append(box, document.createTextNode(label));
      container.appendChild(wrap);
    }
  }

  function renderBuild(status) {
    // An AI style can't build until the upscaler and its own model are there.
    const ready = new Set(status.tools.upscaler_present
      ? status.tools.models.filter((m) => m.present).map((m) => m.style)
      : []);
    const aiStyles = new Set(status.tools.models.map((m) => m.style));
    // The user's own AI styles need the upscaler and whatever model they name.
    const models = new Set(status.tools.available_models);
    const custom = new Map(myStyles(status).map((s) => [s.name, s]));
    renderChoices(buildStyles, allStyles(status).map((name) => {
      const mine = custom.get(name);
      let needs = '';
      if (aiStyles.has(name) && !ready.has(name)) needs = STRINGS.HD.STYLE_NEEDS_UPSCALER;
      else if (mine?.kind === 'ai' && !status.tools.upscaler_present) needs = STRINGS.HD.STYLE_NEEDS_UPSCALER;
      else if (mine?.kind === 'ai' && !models.has(mine.model)) needs = STRINGS.HD.STYLE_NEEDS_MODEL;
      return { value: name, label: name + needs, disabled: !!needs };
    }), (name) => name === status.default_style);
    renderChoices(buildTypes, BUILD_TYPES.map((t) => ({
      value: t, label: STRINGS.HD.TYPE_NAMES[t] || t,
    })), () => true);

    canBuild = !!status.scripts && !!status.python?.using && !status.my_styles?.error;
    nothingMissing = status.tools.upscaler_present
      && status.tools.models.every((m) => m.present)
      && !!status.python?.using;
    if (!status.scripts) buildProgress.textContent = STRINGS.HD.NO_SCRIPTS;
    setBusy(busy);
  }

  // A refresh walks the whole HD folder and asks each Python it finds for
  // its version, which can take a few seconds: the button says so while it
  // runs, and the status line ends with when it last finished.
  let refreshing = null;
  function refresh() {
    refreshing ??= (async () => {
      refreshBtn.disabled = true;
      refreshBtn.textContent = STRINGS.HD.REFRESHING;
      try {
        await refreshNow();
      } finally {
        refreshBtn.disabled = false;
        refreshBtn.textContent = STRINGS.HD.REFRESH_BUTTON;
        refreshing = null;
      }
    })();
    return refreshing;
  }

  async function refreshNow() {
    let status;
    try {
      status = await hdStatus(gamePath());
    } catch (err) {
      statusText.textContent = placesNow(String(err));
      statusHead.replaceChildren();
      statusBody.innerHTML = '';
      return;
    }
    cvars = { enabled: status.enabled_cvar, style: status.style_cvar };
    lastStatus = status;
    renderOutdated(outdatedBox, status.outdated);
    statusText.textContent = [
      status.hd_root_exists ? STRINGS.HD.hdRootFound(status.hd_root) : STRINGS.HD.hdRootMissing(status.hd_root),
      status.built_styles.length ? STRINGS.HD.stylesBuilt(status.built_styles) : STRINGS.HD.NO_STYLES_BUILT,
      // #430: 2 GB is what big textures run out of.
      status.large_address_aware === true ? STRINGS.HD.ADDRESS_SPACE_4GB
        : status.large_address_aware === false ? STRINGS.HD.ADDRESS_SPACE_2GB : '',
      STRINGS.HD.checkedAt(new Date().toLocaleTimeString()),
    ].filter(Boolean).join(' ');
    renderTable(status);
    renderStyles(status);
    renderCfgLines();
    renderTools(status.tools);
    renderPython(status.python);
    renderBuild(status);
    renderMyStyles(status);
    renderPreviewChoices(status);
    renderMapList(status);

    const total = status.types.flatMap((t) => t.folders).reduce((sum, f) => sum + f.bytes, 0);
    if (footerSummary) {
      footerSummary.textContent = STRINGS.HD.footerSummary(status.built_styles.join(', '), formatSize(total));
    }
    loadCoverage();
  }

  // The style comparison: which maps and built styles to put in the sheet.
  let canPreview = false;
  let previewing = false;

  function renderPreviewChoices(status) {
    if (!previewMap) return;
    const previous = previewMap.value;
    previewMap.innerHTML = '';
    for (const [value, label] of [['', STRINGS.HD.PREVIEW_AUTO_MAP], ...status.maps.map((m) => [m, m])]) {
      const option = document.createElement('option');
      option.value = value;
      option.textContent = label;
      previewMap.appendChild(option);
    }
    if (status.maps.includes(previous)) previewMap.value = previous;
    renderChoices(previewStyles, status.built_styles.map((name) => ({ value: name, label: name })), () => true);
    canPreview = !!status.scripts && !!status.python?.using && status.built_styles.length > 0;
    if (!status.built_styles.length) previewText.textContent = STRINGS.HD.PREVIEW_NOTHING_BUILT;
    renderPreviewButton();
  }

  function renderPreviewButton() {
    if (previewBtn) previewBtn.disabled = previewing || !canPreview || !ticked(previewStyles).length;
  }

  async function showPreview() {
    const request = { maps: previewMap.value ? [previewMap.value] : [], styles: ticked(previewStyles) };
    previewing = true;
    renderPreviewButton();
    previewBtn.textContent = STRINGS.HD.PREVIEW_WORKING;
    previewText.textContent = '';
    try {
      const preview = await hdPreview(gamePath(), request);
      previewImg.src = preview.image;
      previewWrap.hidden = false;
      previewText.textContent = [
        STRINGS.HD.previewDone(preview.samples, preview.maps),
        preview.skipped.length ? STRINGS.HD.previewSkipped(preview.skipped) : '',
      ].filter(Boolean).join(' ');
    } catch (err) {
      previewText.textContent = STRINGS.IPC.hdPreviewFailed(err);
    } finally {
      previewing = false;
      previewBtn.textContent = STRINGS.HD.PREVIEW_BUTTON;
      renderPreviewButton();
    }
  }

  previewBtn?.addEventListener('click', showPreview);
  previewStyles?.addEventListener('change', renderPreviewButton);
  // 1:1 by default (the point of the sheet); a click fits it to the page.
  previewImg?.addEventListener('click', () => previewWrap.classList.toggle('hd-preview-fit'));

  // The custom-style form. `lastStatus` (declared above, shared with the
  // coverage line) is the newest status report: the form's model and blend
  // lists come from it.
  const STYLE_NAME = /^[a-z0-9_-]{1,32}$/;

  function renderMyStyles(status) {
    lastStatus = status;
    const mine = status.my_styles;
    if (!myStylesList || !mine) return;
    const lines = [mine.old_place ? STRINGS.HD.myStylesOldPlace(mine.old_place, mine.path)
      : STRINGS.HD.myStylesFile(mine.path, mine.exists)];
    if (mine.error) lines.push(STRINGS.HD.myStylesError(mine.error));
    myStylesText.textContent = lines.join(' ');

    myStylesList.innerHTML = '';
    if (!mine.styles.length && !mine.error) {
      const none = document.createElement('li');
      none.textContent = STRINGS.HD.MY_STYLES_NONE;
      myStylesList.appendChild(none);
    }
    for (const style of mine.styles) {
      const item = document.createElement('li');
      const name = document.createElement('span');
      name.className = 'hd-my-style-name';
      name.textContent = style.name;
      const what = document.createElement('span');
      what.className = 'hd-miss-detail';
      what.textContent = STRINGS.HD.styleDescription(style);
      const edit = document.createElement('button');
      edit.textContent = STRINGS.HD.STYLE_EDIT_BUTTON;
      edit.addEventListener('click', () => fillForm(style));
      const remove = document.createElement('button');
      remove.textContent = STRINGS.HD.STYLE_REMOVE_BUTTON;
      remove.addEventListener('click', () => removeStyle(style.name));
      item.append(name, what, edit, remove);
      myStylesList.appendChild(item);
    }

    // The form's lists: the models the upscaler folder has, and every style
    // a blend can mix.
    const fill = (select, values, empty) => {
      const previous = select.value;
      select.innerHTML = '';
      for (const value of values) {
        const option = document.createElement('option');
        option.value = value;
        option.textContent = value;
        select.appendChild(option);
      }
      if (!values.length && empty) {
        const option = document.createElement('option');
        option.value = '';
        option.textContent = empty;
        select.appendChild(option);
      }
      if (values.includes(previous)) select.value = previous;
      return values.includes(previous);
    };
    fill(styleModel, status.tools.available_models, STRINGS.HD.STYLE_NO_MODELS);
    styleModelHint.textContent = STRINGS.HD.styleModelHint(status.tools.dir);
    const styles = allStyles(status);
    if (!fill(styleA, styles)) styleA.value = status.default_style;
    if (!fill(styleB, styles) && styles.includes('plain')) styleB.value = 'plain';
    renderForm();
  }

  // What the form would save, and why it can't (' ' when the reason is plain
  // to see, like an empty name).
  function formStyle() {
    const name = styleName.value.trim().toLowerCase();
    const kind = styleKind.value;
    const def = kind === 'ai' ? { kind, model: styleModel.value }
      : kind === 'plain' ? { kind, sharpening: Math.round(Number(styleSharpening.value)) }
        : { kind, a: styleA.value, b: styleB.value, percent: Math.round(Number(stylePercent.value)) };
    let problem = '';
    if (!STYLE_NAME.test(name)) problem = name ? STRINGS.HD.STYLE_BAD_NAME : ' ';
    else if (lastStatus?.known_styles.includes(name)) problem = STRINGS.HD.styleBuiltIn(name);
    else if (kind === 'ai' && !def.model) problem = ' ';
    else if (kind === 'plain' && !(def.sharpening >= 0 && def.sharpening <= 500)) problem = ' ';
    else if (kind === 'blend' && !(def.percent >= 0 && def.percent <= 100)) problem = ' ';
    else if (kind === 'blend' && (def.a === name || def.b === name)) problem = STRINGS.HD.STYLE_BLENDS_ITSELF;
    return { name, def, problem };
  }

  // A style in the form that could be saved and that my_styles.txt doesn't
  // hold as it is there.
  function styleUnsaved() {
    const { name, def, problem } = formStyle();
    if (problem) return false;
    const saved = lastStatus?.my_styles?.styles.find((style) => style.name === name);
    return !saved || styleValue(saved) !== styleValue(def);
  }
  if (styleName) watchWork('hdStyle', styleUnsaved);

  // my_styles.txt's line for a style: what native::hd::my_styles writes.
  function styleValue(def) {
    if (def.kind === 'ai') return def.model;
    if (def.kind === 'plain') return `plain ${def.sharpening}`;
    return `blend ${def.a} ${def.b} ${def.percent}`;
  }

  // Whether the message line is showing a form problem (cleared once fixed),
  // rather than the outcome of a save.
  let messageIsProblem = false;

  function renderForm() {
    if (!styleKind) return;
    document.querySelectorAll('[data-style-kind]').forEach((el) => {
      el.hidden = el.dataset.styleKind !== styleKind.value;
    });
    const { name, def, problem } = formStyle();
    styleLine.textContent = `${name || '<name>'} = ${styleValue(def)}`;
    styleSaveBtn.disabled = !!problem || !lastStatus?.my_styles;
    if (problem.trim()) {
      styleMessage.textContent = problem;
      messageIsProblem = true;
    } else if (messageIsProblem) {
      styleMessage.textContent = '';
      messageIsProblem = false;
    }
  }

  function fillForm(style) {
    styleName.value = style.name;
    styleKind.value = style.kind;
    if (style.kind === 'ai') styleModel.value = style.model;
    if (style.kind === 'plain') styleSharpening.value = style.sharpening;
    if (style.kind === 'blend') {
      styleA.value = style.a;
      styleB.value = style.b;
      stylePercent.value = style.percent;
    }
    styleMessage.textContent = '';
    renderForm();
    styleName.focus();
  }

  async function saveStyle() {
    const { name, def, problem } = formStyle();
    if (problem) return;
    styleSaveBtn.disabled = true;
    try {
      await hdSaveStyle(gamePath(), name, def);
      styleMessage.textContent = STRINGS.HD.styleSaved(name);
    } catch (err) {
      styleMessage.textContent = String(err);
      renderForm();
      return;
    }
    messageIsProblem = false;
    await refresh();
  }

  async function removeStyle(name) {
    try {
      await hdRemoveStyle(gamePath(), name);
      styleMessage.textContent = STRINGS.HD.styleRemoved(name);
      // Left in the form, the style just removed would read as one not saved yet.
      if (styleName.value.trim().toLowerCase() === name) styleName.value = '';
    } catch (err) {
      styleMessage.textContent = String(err);
      return;
    }
    messageIsProblem = false;
    await refresh();
  }

  for (const input of [styleName, styleKind, styleSharpening, styleModel, stylePercent, styleA, styleB]) {
    input?.addEventListener('input', renderForm);
    input?.addEventListener('change', renderForm);
  }
  styleSaveBtn?.addEventListener('click', saveStyle);
  renderForm();

  // The map list: the install's hd_maps.txt, as native::hd::map_list reads
  // it. The list's text is what gets saved, so comments and the user's own
  // layout survive; ticking a map adds or removes one line of it. Every map
  // is the file's absence (the backend sets the list aside rather than
  // deleting it).
  let mapFile = null; // the backend's MapList, as last saved
  let mapText = ''; // the list being edited
  let mapMode = 'every'; // 'every' | 'some'

  // hdcommon.map_patterns: one per line, # starts a comment, .bsp optional,
  // case doesn't matter.
  function mapPatterns(text) {
    return text.split(/\r?\n/)
      .map((raw) => raw.split('#')[0].trim().toLowerCase())
      .map((line) => (line.endsWith('.bsp') ? line.slice(0, -4) : line))
      .filter(Boolean);
  }

  // fnmatch.fnmatchcase for * and ?, on the lowercased name.
  function patternTest(pattern) {
    const source = pattern.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*').replace(/\?/g, '.');
    const re = new RegExp(`^${source}$`, 's');
    return (name) => re.test(name.toLowerCase());
  }

  const mapNames = () => (mapFile?.maps || []).map((m) => m.name);

  // Every map name -> every line that picks it, in the list's order.
  function pickedBy() {
    const tests = mapPatterns(mapText).map((p) => [p, patternTest(p)]);
    const picked = new Map();
    for (const name of mapNames()) {
      const hits = tests.filter(([, test]) => test(name)).map(([p]) => p);
      if (hits.length) picked.set(name, hits);
    }
    return picked;
  }

  // What the search box holds, read as a list line would be.
  function searchText() {
    return mapsSearch.value.trim().toLowerCase().replace(/\.bsp$/, '');
  }

  const isWildcard = (pattern) => /[*?]/.test(pattern);

  function addPattern(pattern) {
    const lines = mapText.replace(/\s*$/, '');
    mapText = `${lines}${lines ? '\n' : ''}${pattern}\n`;
  }

  // Takes out every line whose pattern is `pattern`, comments with it.
  function removePattern(pattern) {
    mapText = mapText.split(/\r?\n/)
      .filter((raw) => mapPatterns(raw)[0] !== pattern)
      .join('\n');
  }

  const mapsDirty = () => !!mapFile
    && ((mapMode === 'some') !== mapFile.active || (mapMode === 'some' && mapText !== mapFile.text));
  watchWork('hdMapList', mapsDirty);

  function renderMapList(status) {
    const fresh = status?.map_list;
    if (fresh) {
      // A refresh keeps edits that aren't saved yet, unless it brought
      // another install's list (the game path changed): those edits were
      // to a different file.
      const keep = mapsDirty() && mapFile.path === fresh.path;
      mapFile = fresh;
      if (!keep) {
        mapText = fresh.text;
        mapMode = fresh.active ? 'some' : 'every';
      }
    }
    // The warning beside the style follows the list as it is edited.
    renderCfgLines();
    if (!mapsAvailable || !mapFile) return;

    mapsFile.textContent = mapFile.old_place
      ? STRINGS.HD.mapsOldPlace(mapFile.old_place, mapFile.path)
      : STRINGS.HD.mapsFile(mapFile.path, mapFile.active);
    mapsEveryLabel.textContent = STRINGS.HD.mapsEvery(mapFile.maps.length);
    mapsEvery.checked = mapMode === 'every';
    mapsSome.checked = mapMode === 'some';
    mapsEditor.hidden = mapMode !== 'some';

    const picked = mapMode === 'some' ? pickedBy() : null;

    // The patterns, each with the maps it picks.
    mapsPatterns.innerHTML = '';
    const patterns = [...new Set(mapPatterns(mapText))];
    if (!patterns.length) {
      const none = document.createElement('li');
      none.textContent = STRINGS.HD.MAPS_LIST_EMPTY;
      mapsPatterns.appendChild(none);
    }
    // One chip per line, flowing across and down: the pattern, how many
    // maps it picks (the names on hover), and an x to take it out.
    for (const pattern of patterns) {
      const test = patternTest(pattern);
      const hits = mapNames().filter(test);
      const item = document.createElement('li');
      item.className = 'hd-chip';
      item.dataset.pattern = pattern;
      const name = document.createElement('span');
      name.className = 'hd-chip-name';
      name.textContent = pattern;
      const what = document.createElement('span');
      what.className = 'hd-chip-count';
      what.textContent = STRINGS.HD.patternCount(hits.length);
      if (hits.length) item.title = hits.join('\n');
      else item.classList.add('hd-pattern-unused');
      const remove = document.createElement('button');
      remove.className = 'hd-chip-x';
      remove.textContent = '\u00d7';
      remove.title = STRINGS.HD.MAPS_REMOVE_BUTTON;
      remove.setAttribute('aria-label', STRINGS.HD.MAPS_REMOVE_BUTTON);
      remove.addEventListener('click', () => {
        removePattern(pattern);
        renderMapList();
      });
      item.append(name, what, remove);
      mapsPatterns.appendChild(item);
    }

    // Every map, ticked when the list picks it. The search is read exactly
    // as a list line is: `anzio` is one map, `anzio*` nothing (they all
    // start with dod_), `*anzio*` every anzio map. So what it shows is
    // what "Add as a line" would pick.
    const query = searchText();
    const matchesQuery = patternTest(query);
    const shown = mapFile.maps.filter((m) => (!query || matchesQuery(m.name))
      && (!mapsPickedOnly.checked || !picked || picked.has(m.name)));
    mapsAvailable.innerHTML = '';
    mapsAvailable.classList.toggle('hd-map-list-off', mapMode === 'every');
    if (!shown.length) {
      const none = document.createElement('li');
      none.textContent = mapFile.maps.length ? STRINGS.HD.MAPS_NO_MATCH : placesNow(STRINGS.HD.MAPS_NONE_FOUND);
      mapsAvailable.appendChild(none);
    }
    for (const map of shown) {
      const bys = picked?.get(map.name) || [];
      const byPatterns = bys.filter(isWildcard);
      const item = document.createElement('li');
      const label = document.createElement('label');
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.value = map.name;
      box.checked = mapMode === 'every' || bys.length > 0;
      box.disabled = mapMode === 'every';
      // A pattern with a wildcard can't leave one map out; its line has to
      // change. So the box stays ticked (green, even when the map has a
      // line of its own too: unticking that wouldn't drop it), and a click
      // points at every chip that picked it instead: they flash. The
      // tooltip and the help line above the list say the rest.
      const byPattern = byPatterns.length > 0;
      label.title = byPattern
        ? `${map.name} - ${STRINGS.HD.mapPickedByTitle(byPatterns, bys.length > byPatterns.length)}`
        : map.name;
      if (byPattern) box.classList.add('hd-box-pattern');
      box.addEventListener('click', (e) => {
        if (!byPattern) return;
        e.preventDefault();
        let first = true;
        for (const pattern of byPatterns) {
          const chip = mapsPatterns.querySelector(`[data-pattern="${CSS.escape(pattern)}"]`);
          if (!chip) continue;
          chip.classList.remove('hd-chip-flash');
          void chip.offsetWidth; // restart the animation
          chip.classList.add('hd-chip-flash');
          if (first) chip.scrollIntoView({ block: 'nearest' });
          first = false;
        }
      });
      box.addEventListener('change', () => {
        if (box.checked) addPattern(map.name.toLowerCase());
        else for (const line of bys) removePattern(line);
        renderMapList();
      });
      const name = document.createElement('span');
      name.className = 'hd-map-name';
      name.textContent = map.name;
      // Which line picked it is the tooltip and a small mark, not text in
      // the row: the rows are packed, and it read as clutter.
      const detail = document.createElement('span');
      detail.className = 'hd-miss-detail';
      detail.textContent = formatSize(map.bytes);
      label.append(box, name);
      if (byPattern) {
        // One mark, with a count when more than one pattern picks the map.
        // Beside the name, not inside it, so a long name shortens and the
        // mark still shows.
        const via = document.createElement('span');
        via.className = 'hd-map-via';
        via.textContent = byPatterns.length > 1 ? `\u2217${byPatterns.length}` : '\u2217';
        label.appendChild(via);
      }
      label.appendChild(detail);
      item.appendChild(label);
      mapsAvailable.appendChild(item);
    }

    const count = mapFile.maps.length;
    const summary = [mapMode === 'every'
      ? STRINGS.HD.mapsSummaryEvery(count)
      : STRINGS.HD.mapsSummary(picked.size, count)];
    // The two tick colours, explained by two ticks: shown once a pattern
    // has picked anything.
    if (mapsLegend) mapsLegend.hidden = !(mapMode === 'some' && [...picked.values()].some((bys) => bys.some(isWildcard)));
    // Adding a line only means something while picking maps.
    if (mapsAddBtn) mapsAddBtn.hidden = mapMode !== 'some';
    if (mapsDirty()) summary.push(STRINGS.HD.MAPS_UNSAVED);
    mapsSummary.textContent = summary.join(' ');
    mapsSaveBtn.disabled = !mapsDirty() || (mapMode === 'some' && !mapPatterns(mapText).length);
    mapsUndoBtn.disabled = !mapsDirty();
    renderPatternHint();
  }

  // Whether what's typed can become a line: the filtered list already
  // shows what it would pick (a line matching nothing is allowed: it picks
  // up maps added later).
  function renderPatternHint() {
    const raw = searchText();
    let why = '';
    if (/[#\s]/.test(raw)) why = STRINGS.HD.PATTERN_BAD;
    else if (raw && mapPatterns(mapText).includes(raw)) why = STRINGS.HD.PATTERN_ALREADY;
    mapsAddBtn.disabled = !raw || !!why;
    mapsPatternHint.textContent = why || STRINGS.HD.MAPS_PATTERN_HELP;
  }

  // Adds the search text as a line. The text stays, so the ticks turning
  // green in place are the confirmation.
  function addTypedPattern() {
    const raw = searchText();
    if (!raw || /[#\s]/.test(raw) || mapPatterns(mapText).includes(raw)) {
      renderPatternHint();
      return;
    }
    if (mapMode !== 'some') {
      mapMode = 'some';
      mapsSome.checked = true;
    }
    addPattern(raw);
    mapsMessage.textContent = STRINGS.HD.patternAdded(raw, mapNames().filter(patternTest(raw)).length);
    renderMapList();
  }

  async function saveMapList() {
    if (mapMode === 'some' && !mapPatterns(mapText).length) {
      mapsMessage.textContent = STRINGS.HD.MAPS_EMPTY;
      return;
    }
    mapsSaveBtn.disabled = true;
    const every = mapMode === 'every';
    const picked = every ? 0 : pickedBy().size;
    try {
      await hdSaveMapList(gamePath(), every ? null : mapText);
    } catch (err) {
      mapsMessage.textContent = String(err);
      renderMapList();
      return;
    }
    // Saved: what's on disk is now what's on screen, so the refresh below
    // takes the backend's copy.
    mapFile = { ...mapFile, active: !every, text: mapText };
    mapsMessage.textContent = every ? STRINGS.HD.MAPS_SAVED_EVERY : STRINGS.HD.mapsSaved(picked);
    await refresh();
  }

  mapsEvery?.addEventListener('change', () => {
    mapMode = 'every';
    mapsMessage.textContent = '';
    renderMapList();
  });
  mapsSome?.addEventListener('change', () => {
    mapMode = 'some';
    mapsMessage.textContent = '';
    renderMapList();
  });
  mapsSearch?.addEventListener('input', () => renderMapList());
  mapsSearch?.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') addTypedPattern();
  });
  mapsAddBtn?.addEventListener('click', addTypedPattern);
  mapsPickedOnly?.addEventListener('change', () => renderMapList());
  mapsSaveBtn?.addEventListener('click', saveMapList);
  mapsUndoBtn?.addEventListener('click', () => {
    mapText = mapFile.text;
    mapMode = mapFile.active ? 'some' : 'every';
    mapsMessage.textContent = '';
    renderMapList();
  });

  // The misses view: the newest list the game wrote to the hook log.
  let missReport = null;

  function renderMisses() {
    missesMaps.innerHTML = '';
    if (!missReport) {
      missesText.textContent = STRINGS.HD.MISSES_NONE;
      return;
    }
    const r = missReport;
    missesText.textContent = STRINGS.HD.missesFrom(r.date, r.time, r.style, r.textures, r.summary, r.maps.length);
    const showOnPurpose = missesOnPurpose.checked;
    const el = (tag, className, text) => {
      const e = document.createElement(tag);
      if (className) e.className = className;
      if (text !== undefined) e.textContent = text;
      return e;
    };
    for (const map of r.maps) {
      const details = el('details', 'hd-miss-map');
      // Open when the list is short enough to take in at once.
      details.open = r.maps.length <= 3;
      details.append(el('summary', null, STRINGS.HD.missesMap(map.map, map.total, map.on_purpose)));
      const groups = map.groups.filter((g) => showOnPurpose || g.reason !== 'on_purpose');
      if (!groups.length) details.append(el('p', 'hd-hint', STRINGS.HD.MISSES_ONLY_ON_PURPOSE));
      for (const group of groups) {
        const heading = group.heading.charAt(0).toUpperCase() + group.heading.slice(1);
        details.append(el('div', 'hd-miss-heading', `${heading} (${group.entries.length})`));
        const advice = STRINGS.HD.MISSES_ADVICE[group.reason];
        if (advice) details.append(el('p', 'hd-hint', advice));
        const list = el('ul', 'hd-miss-list');
        for (const entry of group.entries) {
          const item = el('li');
          const notes = [entry.detail];
          if (entry.loads > 1) notes.push(STRINGS.HD.missesLoads(entry.loads, entry.asset_type));
          item.append(
            el('span', 'hd-miss-type', STRINGS.HD.MISS_TYPE_NAMES[entry.asset_type] || entry.asset_type),
            el('span', 'hd-mono', entry.name),
            el('span', 'hd-miss-detail', notes.join(', ')),
          );
          if (entry.also_on.length) {
            const also = el('span', 'hd-miss-detail', STRINGS.HD.missesAlsoOn(entry.also_on.length));
            also.title = entry.also_on.join(', ');
            item.append(also);
          }
          list.append(item);
        }
        details.append(list);
      }
      missesMaps.append(details);
    }
  }

  let readingMisses = null;
  function readMisses() {
    if (!missesBtn || !missesMaps) return null;
    readingMisses ??= (async () => {
      missesBtn.disabled = true;
      missesBtn.textContent = STRINGS.HD.MISSES_READING;
      try {
        const view = await hdMisses();
        missesCommand.textContent = view.command;
        missReport = view.report;
        renderMisses();
      } catch (err) {
        missesText.textContent = String(err);
      } finally {
        missesBtn.disabled = false;
        missesBtn.textContent = STRINGS.HD.MISSES_BUTTON;
        readingMisses = null;
      }
    })();
    return readingMisses;
  }

  refreshBtn?.addEventListener('click', refresh);
  styleSelect?.addEventListener('change', renderCfgLines);
  // Refresh whenever the page is opened: builds can happen outside the app,
  // and the game writes new misses to its log.
  document.querySelector('.nav-tab-btn[data-nav="hd-textures"]')?.addEventListener('click', () => {
    refresh();
    readMisses();
  });
  missesBtn?.addEventListener('click', readMisses);
  missesOnPurpose?.addEventListener('change', renderMisses);

  async function copyText(text) {
    try {
      await navigator.clipboard.writeText(text);
      showToast(STRINGS.HD.COPIED, 'success');
    } catch (err) {
      console.error('Clipboard write failed:', err);
    }
  }
  copyBtn?.addEventListener('click', () => copyText(cfgLines.textContent));
  missesCopyBtn?.addEventListener('click', () => copyText(missesCommand.textContent));

  const showView = (line, bar, view) => {
    line.textContent = view.text;
    drawBar(bar, view.bar);
  };

  let settingUp = false;
  // The running download's and build's ids, which their Cancel buttons send
  // (#1712): a Cancel pressed before the job reaches the backend still counts.
  let setupJob = 0;
  let buildJob = 0;
  listen('hd_setup_progress', (event) => {
    if (settingUp) showView(progressText, setupBar, setupView(event.payload));
  }).catch((err) => console.error('hd_setup_progress listener failed:', err));

  // The build only reports when build_all.py prints, which can be a minute
  // apart (a one-batch step prints once, at its end), so the clock on the
  // progress line counts on by itself between reports.
  let buildStep = null;
  let buildStartedAt = 0;
  let buildClock = null;
  const showBuildStep = () => {
    if (!buildStep) return;
    const p = buildStep;
    const type = STRINGS.HD.TYPE_NAMES[p.asset_type] || p.asset_type;
    const secs = Math.max(p.elapsed_secs, Math.floor((Date.now() - buildStartedAt) / 1000));
    showView(buildProgress, buildBar, buildView(p, secs, type));
  };

  listen('hd_coverage_progress', (event) => {
    if (!worldCoverageLoading) return;
    worldCoverageProgress = event.payload;
    renderStyleMaps(styleSelect.value);
  }).catch((err) => console.error('hd_coverage_progress listener failed:', err));

  listen('hd_build_progress', (event) => {
    const p = event.payload;
    buildStep = p;
    showBuildStep();
    if (p.line) buildLine.textContent = p.line;
  }).catch((err) => console.error('hd_build_progress listener failed:', err));

  setupBtn?.addEventListener('click', async () => {
    setBusy(true);
    cancelBtn.disabled = false;
    settingUp = true;
    showView(progressText, setupBar, setupStartView());
    setupJob = downloadJobId();
    try {
      const outcome = await hdSetupTools(setupJob);
      progressText.textContent = STRINGS.HD.setupDone(outcome.fetched.length);
    } catch (err) {
      progressText.textContent = err === 'cancelled' ? STRINGS.HD.SETUP_CANCELLED : STRINGS.IPC.hdSetupFailed(err);
    } finally {
      settingUp = false;
      drawBar(setupBar, null);
      setBusy(false);
      cancelBtn.disabled = true;
      refresh();
    }
  });

  cancelBtn?.addEventListener('click', () => {
    cancelBtn.disabled = true;
    hdCancel(setupJob).catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
  });

  buildBtn?.addEventListener('click', async () => {
    const request = { styles: ticked(buildStyles), types: ticked(buildTypes), cap: cap() };
    setBusy(true);
    buildCancelBtn.disabled = false;
    showView(buildProgress, buildBar, buildStartView());
    buildLine.textContent = '';
    buildStep = null;
    buildStartedAt = Date.now();
    buildClock = setInterval(showBuildStep, 1000);
    buildJob = downloadJobId();
    try {
      const outcome = await hdBuild(gamePath(), request, buildJob);
      buildProgress.textContent = STRINGS.HD.buildDone(outcome.steps, durationText(outcome.elapsed_secs), outcome.log_path);
    } catch (err) {
      buildProgress.textContent = err === 'cancelled' ? STRINGS.HD.BUILD_CANCELLED : STRINGS.IPC.hdBuildFailed(err);
    } finally {
      clearInterval(buildClock);
      buildStep = null;
      drawBar(buildBar, null);
      setBusy(false);
      buildCancelBtn.disabled = true;
      refresh();
    }
  });

  // Build needs at least one style and one kind of file ticked.
  buildStyles?.addEventListener('change', () => setBusy(busy));
  buildTypes?.addEventListener('change', () => setBusy(busy));

  buildCancelBtn?.addEventListener('click', () => {
    buildCancelBtn.disabled = true;
    hdCancel(buildJob).catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
  });

  pythonPickBtn?.addEventListener('click', async () => {
    let picked;
    try {
      picked = await pickPath({
        field: 'hd.python',
        current: lastStatus?.python?.using?.exe,
        title: STRINGS.HD.PYTHON_PICK_TITLE,
        multiple: false,
        directory: false,
        filters: [{ name: 'python.exe', extensions: ['exe'] }],
      });
    } catch (err) {
      console.error('Python picker failed:', err);
      return;
    }
    if (!picked) return;
    try {
      await hdSetPython(picked);
    } catch {
      return; // hdSetPython already showed why
    }
    refresh();
  });

  upscalerPickBtn?.addEventListener('click', async () => {
    let picked;
    try {
      picked = await pickPath({ field: 'hd.upscaler', current: lastStatus?.tools?.dir, title: STRINGS.HD.UPSCALER_PICK_TITLE, directory: true, multiple: false });
    } catch (err) {
      console.error('Upscaler folder picker failed:', err);
      return;
    }
    if (!picked) return;
    try {
      await hdSetUpscaler(picked);
    } catch {
      return; // hdSetUpscaler already showed why
    }
    refresh();
  });

  upscalerResetBtn?.addEventListener('click', async () => {
    try {
      await hdSetUpscaler(null);
    } catch {
      return; // hdSetUpscaler already toasts the failure
    }
    refresh();
  });

  pythonResetBtn?.addEventListener('click', async () => {
    try {
      await hdSetPython(null);
    } catch {
      return; // hdSetPython already toasts the failure
    }
    refresh();
  });
}
