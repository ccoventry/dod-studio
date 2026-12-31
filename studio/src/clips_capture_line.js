// clips_capture_line.js
// The end of the line under the new look's clip list: how the next batch captures the
// clips and what they are finished as, in a few words, with Change for the settings. All
// of today's summary (capture_summary.js) is its tooltip, and what keeps a batch from
// running stays in sight beside it, as the way to its own setting.

import { button, el, find } from './shell_nodes.js';
import { summaryParts } from './capture_summary.js';
import { captureSetup, openSetting } from './capture_summary_ui.js';
import { captureLine } from './clips_capture_words.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** Opens Settings at the capture's size, or at its frame rate for Blender. */
export function openCaptureSettings() {
  const setup = captureSetup();
  const { tab, field } = summaryParts(setup).at(setup.mode === 'agr' ? 0 : 1);
  openSetting(tab, field);
}

/** Builds the line into `parent`; `undo` collects what stops it. */
export function buildCaptureLine(parent, undo) {
  const line = el('div', 'clips-capture-line');
  const words = el('span');
  const problems = el('span', 'clips-capture-problems');
  const change = button('clips-text-btn', S.CHANGE, {
    title: S.CHANGE_TITLE,
    onClick: openCaptureSettings,
  });
  line.append(problems, words, change);
  parent.append(line);

  function draw() {
    const setup = captureSetup();
    if (!setup) return;
    const now = captureLine(setup);
    words.textContent = now.text;
    words.title = now.title;
    problems.replaceChildren(...now.problems.map(({ text, tab, field, blocking }) =>
      button(blocking ? 'clips-text-btn clip-problem' : 'clips-text-btn', text, { title: S.CHANGE_TITLE, onClick: () => openSetting(tab, field) })));
  }

  // Today's own summary is drawn at each change of what it says.
  const observer = new MutationObserver(draw);
  observer.observe(find('#capture-summary-strip'), { childList: true });
  undo.push(() => observer.disconnect());
  draw();
}
