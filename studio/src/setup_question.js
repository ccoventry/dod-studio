// setup_question.js
// Setup's first step in the new look: what do you want DoD Studio for? Three answers,
// the first with a second question about the finished clips. setup_window.js shows it as
// it does its other steps, and setup_use.js keeps the answer.

import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';
import { kindOfUse } from './setup_use.js';

const S = STRINGS.SETUP_PAGE;

/** The answer that is ticked before anyone picks one. */
export const SUGGESTED_USE = 'editing';

const radio = (group, value, picked, { label, hint }, more = '') => `<label class="setup-use-pick">
    <input type="radio" name="${group}" id="${group}-${value}" value="${value}"${picked ? ' checked' : ''} aria-labelledby="${group}-${value}-label" aria-describedby="${group}-${value}-about" />
    <span class="setup-use-text"><span class="setup-use-label" id="${group}-${value}-label">${escapeHtml(label)}</span>
      <span id="${group}-${value}-about"><span class="setup-use-hint">${escapeHtml(hint)}</span>${more}</span></span>
  </label>`;

const needs = (text) => `<span class="setup-use-needs">${escapeHtml(text)}</span>`;

/** The step for the answer `use`, '' while there is none. */
export function questionHtml(use) {
  const answer = use || SUGGESTED_USE;
  const kind = kindOfUse(answer);
  const clips = `<div class="setup-use-clips" role="radiogroup" aria-labelledby="setup-use-clips-title">
      <span class="setup-use-label" id="setup-use-clips-title">${escapeHtml(S.CLIPS_FOR)}</span>
      ${Object.entries(S.CLIPS).map(([value, text]) => `<div class="setup-use-option">${radio('setup-clips-for', value, value === answer, text)}</div>`).join('')}
    </div>`;
  const options = Object.entries(S.USES).map(([value, text]) => `<div class="setup-use-option">
      ${radio('setup-use', value, value === kind, text, needs(text.needs))}${value === 'capture' && kind === 'capture' ? clips : ''}
    </div>`).join('');
  return `<div class="setup-use" role="radiogroup" aria-labelledby="setup-step-title">${options}</div>
    <p class="setup-muted">${escapeHtml(S.USE_LATER)}</p>`;
}

/** Calls `answer(use, { forClips })` on a pick in the step questionHtml drew. */
export function wireQuestion(contentEl, answer) {
  contentEl.querySelectorAll('[name="setup-use"]').forEach((input) => {
    input.addEventListener('change', () => answer(input.value === 'capture' ? SUGGESTED_USE : input.value, { forClips: false }));
  });
  contentEl.querySelectorAll('[name="setup-clips-for"]').forEach((input) => {
    input.addEventListener('change', () => answer(input.value, { forClips: true }));
  });
}
