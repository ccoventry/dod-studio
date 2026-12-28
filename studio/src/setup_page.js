// setup_page.js
// The new look's Setup page: the Setup window (setup_window.js) as a page of the frame,
// its steps in a list with what each one found. The window's own box is moved here while
// the look is on, so its steps, buttons and checks are today's. Opening the window, from
// Help, the queue's checklist or a first start, opens the page; going to another page
// closes the window, and unlike Skip setup leaves it to open again at the next start.

import { STRINGS } from './strings.js';
import { borrow, button, el, find } from './shell_nodes.js';
import { follow } from './follow.js';

const S = STRINGS.SETUP_PAGE;
const TICK = '✓';

/** What one of the window's step labels says: `{ name, note, title, done, now }`. */
const stepOf = (li) => ({
  name: li.dataset.name,
  note: li.dataset.note,
  title: li.title,
  done: li.classList.contains('done'),
  now: li.classList.contains('now'),
});

/**
 * @param {object} shell  page_shell.js's openOwn and closeOwn
 * @returns {{ show: () => void, hide: () => void }}
 */
export function createSetupPage({ openOwn, closeOwn }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;

  function addStep(list, index) {
    const item = el('li');
    const line = button('setup-page-step', undefined, { onClick: () => find(`#setup-steps li[data-index="${index}"]`).click() });
    const mark = el('span', 'setup-page-mark');
    mark.setAttribute('aria-hidden', 'true');
    const text = el('span', 'setup-page-step-text');
    const name = el('span', 'setup-page-step-name');
    const note = el('span', 'setup-page-step-note');
    text.append(name, note);
    line.append(mark, text);
    item.append(line);
    list.append(item);
    return (step) => {
      line.title = step.title;
      line.classList.toggle('is-done', step.done);
      if (step.now) line.setAttribute('aria-current', 'step');
      else line.removeAttribute('aria-current');
      mark.textContent = step.done ? TICK : String(index + 1);
      name.textContent = step.name;
      note.textContent = step.note;
    };
  }

  function show() {
    if (undo) return;
    undo = [];
    const page = el('div', 'setup-page shell-own-page');
    page.dataset.own = 'setup';
    const steps = el('section', 'page-card setup-page-steps');
    const list = el('ol');
    list.setAttribute('aria-label', S.STEPS);
    steps.append(el('h2', 'page-card-title', S.STEPS), list);
    page.append(steps);
    const box = find('#setup-modal .setup-modal-content');
    undo.push(borrow(box, page));
    // Part of a page here, no dialog.
    box.setAttribute('role', 'region');
    undo.push(() => box.setAttribute('role', 'dialog'));
    find('#app-container').append(page);
    undo.push(() => page.remove());

    // The steps are drawn again at every change, so the lines here are kept and
    // refilled: the one the keyboard is on stays.
    const draw = [];
    undo.push(follow(['#setup-steps'], { childList: true }, () => {
      const now = [...find('#setup-steps').children].map(stepOf);
      while (draw.length < now.length) draw.push(addStep(list, draw.length));
      now.forEach((step, i) => draw[i](step));
    }));
    const modal = find('#setup-modal');
    undo.push(follow(['#setup-modal'], { attributeFilter: ['style'] }, () => {
      if (modal.style.display === 'none') closeOwn('setup');
      else openOwn('setup', () => { modal.style.display = 'none'; });
    }));
  }

  function hide() {
    if (!undo) return;
    undo.reverse().forEach((step) => step());
    undo = null;
  }

  return { show, hide };
}
