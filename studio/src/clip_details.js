// clip_details.js
// An open clip on the new look's Clips page, laid out as an open highlight on Demos
// (highlight_line.js): a picture of its take, its name, its kills and which of them to
// clip, the note, the review mark and the status, then its tags, the same highlight in
// another copy, its demo, and every take and render it had. Each part is made once per
// clip and brought up to date where it stands, as renders and answers come while one of
// its boxes is typed in.

import { button, el } from './shell_nodes.js';
import { stateHtml } from './highlight_card.js';
import { drawClipName, fillKillRange, wireClipName, wireStatus } from './highlight_fields.js';
import { bringIntoSight, buildNote, buildRange, buildSameLine, drawKills, keepInSight } from './highlight_open_parts.js';
import { highlightTagsHtml } from './highlight_tags.js';
import { keepFocus } from './clip_takes_table.js';
import { buildCaptureAgain } from './clip_capture_again.js';
import { createMarkWords } from './mark_words.js';
import { placesNow } from './place_names.js';
import { afterMove } from './press_wait.js';
import { clipStatus } from './clips_page_logic.js';
import { sameHighlightNote } from './same_highlight_notes.js';
import { statusColor } from './status_colors.js';
import { setCuration } from './take_index.js';
import { rendersOf } from './take_renders.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const H = STRINGS.HIGHLIGHTS;

const everyPlayer = () => true;

/** `draw(value)` only when `value()` is another than the last time: a render's news draws the
 *  page several times a second, which would take away what is selected or pointed at. */
function whenChanged(value, draw) {
  let drawn;
  return () => {
    const now = value();
    if (now === drawn) return;
    drawn = now;
    draw(now);
  };
}

/** One part of an open clip under its word. */
function field(className, label, ...content) {
  const node = el('div', `highlights-field ${className}`);
  node.append(el('span', 'highlights-label', label), ...content);
  return node;
}

/** The clip's name. `onChange()` hears of one once it is entered. */
function buildName(clip, projectTeams, onChange) {
  const { demo, streak } = clip;
  const node = el('label', 'highlights-field clip-name-field');
  const box = el('input', 'streak-clip-name-input');
  box.type = 'text';
  box.spellcheck = false;
  box.title = placesNow(H.CLIP_NAME_INPUT_TITLE);
  node.append(el('span', 'highlights-label', H.CLIP_NAME_LABEL), box);
  wireClipName(node, { demo, streak, projectTeams: projectTeams(), onChange });
  return { node, refresh: () => drawClipName(box, { demo, streak, projectTeams: projectTeams() }) };
}

/** Today's Status box, with its marks. */
function buildStatus(streak, onChange) {
  const node = field('clip-status-field', S.STATUS);
  const refresh = whenChanged(() => stateHtml(streak), (html) => {
    const had = node.contains(document.activeElement);
    node.querySelector('.highlight-state')?.remove();
    node.insertAdjacentHTML('beforeend', html);
    const box = node.querySelector('.streak-status-select');
    // A clip with no status is Pending on this page (clipStatus), so the box says so too.
    box.querySelector(`option[value="${H.STATUS_UNSET_DEFAULT}"]`)?.remove();
    box.value = clipStatus(streak);
    box.style.color = statusColor(box.value);
    wireStatus(node, streak, onChange);
    if (had) box.focus({ preventScroll: true });
  });
  return { node, refresh };
}

/** The take's picture once the render list has made one; a press opens its nine frames.
 *  `thumb()` is the render list's own, or null. */
function buildPicture(thumb) {
  const node = el('div', 'clip-picture');
  const refresh = whenChanged(() => thumb()?.src ?? '', (src) => {
    if (!src) {
      node.replaceChildren();
      return;
    }
    const picture = el('img');
    picture.src = src;
    picture.alt = S.TAKE_PICTURE_TITLE;
    // Today's thumbnail opens them: pressed where it is, whichever one is there then.
    const open = button('clip-picture-btn', undefined, { title: S.TAKE_PICTURE_TITLE, onClick: () => thumb()?.click() });
    open.append(picture);
    node.replaceChildren(open);
  });
  return { node, refresh };
}

/** Its kills, one by one, those left out greyed. */
function buildKills({ demo, streak }) {
  const node = el('ol', 'highlights-kills');
  node.setAttribute('aria-label', STRINGS.HIGHLIGHTS_SIDE.KILLS);
  return { node, refresh: whenChanged(() => `${streak.start_index}-${streak.end_index}`, () => drawKills(node, streak, demo.tickrate)) };
}

function buildTags(streak) {
  const node = el('div', 'clip-tags');
  return { node, refresh: whenChanged(() => highlightTagsHtml(streak), (html) => { node.innerHTML = html; }) };
}

/** Every take and render the clip had (capture_history.js, clip_takes_table.js), drawn again
 *  when a render starts or ends, and when the take goes. `getKeys()` are its takes now;
 *  `onLostFocus()` runs when the button that had the focus is gone with its take. */
function buildTakes({ demo, streak }, { history, table, listState, getTakeIndex, getKeys, captureItem, onLostFocus }) {
  const node = el('div', 'clip-takes');
  const again = buildCaptureAgain(captureItem);
  node.append(again.node);
  const redraw = whenChanged(() => JSON.stringify(getKeys().map((key) => [key, rendersOf(getTakeIndex(), key).length, listState(key)])), () => {
    const kept = keepFocus(node, () => {
      again.node.nextSibling?.remove();
      history.show(node, demo, streak);
    });
    if (!kept) onLostFocus();
    node.hidden = !getKeys().length;
  });
  const refresh = () => {
    redraw();
    table.refresh(node);
    again.refresh();
  };
  return { node, refresh };
}

/** Which demo it is of, and the way to it. */
function buildDemoLine({ demo }, showInDemos) {
  const node = el('div', 'highlights-clip-line');
  const name = el('span');
  const missing = el('span', 'clip-problem', S.DEMO_MISSING);
  node.append(name, missing, button('highlights-link', S.SHOW_IN_DEMOS, { onClick: showInDemos }));
  return { node, refresh };

  // A demo that was moved gets its new place, and with it a name, where it stands.
  function refresh() {
    const words = demo.name || demo.path;
    if (name.textContent !== words) name.textContent = words;
    name.title = demo.path;
    missing.hidden = !demo.missing;
  }
}

/**
 * @param {object} app  same (queue_same_highlights.js), getTakeIndex(), getProjectTeams(), history
 *   (capture_history.js), takesTable (clip_takes_table.js) that draws it, listState(takeKey)
 *   what the render list has of a take that its table shows, thumbOf(clip) the render list's
 *   picture of its take or null, captureItem(clip) the menu's Capture for it, showInDemos(clip),
 *   and onEdit(clip) for each change made here.
 * @returns {{ of: Function, focusNote: Function, settleFocus: Function }}  of(clip, { opened })
 *   is the clip's details, brought up to date: the same element while the same clip is open.
 *   `opened`: it was closed until now.
 *   focusNote() goes to its note. settleFocus(arrow), once they are in the page, gives the
 *   focus to the clip's own button when what had it is gone.
 */
export function createClipDetails({ same, getTakeIndex, getProjectTeams, history, takesTable, listState, thumbOf, captureItem, showInDemos, onEdit }) {
  let shown = { streak: null, node: null, note: null, refresh: () => {} };
  let lostFocus = false;

  function build(first) {
    // The page makes its clips anew at each change to the project: the last one drawn.
    let clip = first;
    const { demo, streak } = clip;
    fillKillRange(streak);
    // An Undo in a toast can outlive the highlight: another project's is then in its place.
    const edited = () => { if (same.holds(streak)) onEdit(clip); };
    // Once the press that left a box is over, as what it presses may move, or go, with the change.
    const typed = () => afterMove(edited);

    const picture = buildPicture(() => thumbOf(clip));
    const name = buildName(clip, getProjectTeams, typed);
    const kills = buildKills(clip);
    const range = buildRange(streak, typed, () => note.box);
    const note = buildNote(streak, typed);
    const marks = createMarkWords({
      label: S.REVIEW,
      markOf: () => streak.curation || '',
      onPick(mark) {
        setCuration(streak, mark);
        edited();
      },
    });
    const status = buildStatus(streak, edited);
    const tags = buildTags(streak);
    const sameLine = buildSameLine({ demo, streak, same, onChanged: edited, focusAfter: () => note.box });
    const takes = buildTakes(clip, { history, table: takesTable, listState, getTakeIndex, getKeys: () => clip.keys, captureItem: () => captureItem(clip), onLostFocus: () => { lostFocus = true; } });
    const demoLine = buildDemoLine(clip, () => showInDemos(clip));

    const fields = el('div', 'highlights-fields');
    fields.append(name.node, range.node, note.node, field('clip-marks-field', S.REVIEW, marks.node), status.node);
    const node = el('div', 'clip-details');
    node.setAttribute('role', 'group');
    node.append(picture.node, kills.node, fields, tags.node, sameLine.node, demoLine.node, takes.node);
    keepInSight(node);

    function refresh(now) {
      clip = now;
      node.setAttribute('aria-label', clip.name);
      [picture, name, kills, range, note, marks, status, tags, demoLine, takes].forEach((part) => part.refresh());
      sameLine.refresh(() => sameHighlightNote(streak, same, everyPlayer));
    }
    return { streak, node, note, refresh };
  }

  function of(clip, { opened }) {
    // Made anew each time it is opened, so its takes are looked for on the disk again: one
    // can have been moved by hand since.
    if (opened || shown.streak !== clip.streak) shown = build(clip);
    shown.refresh(clip);
    return shown.node;
  }

  function focusNote() {
    shown.note.box.focus({ preventScroll: true });
    bringIntoSight(shown.note.box);
  }

  function settleFocus(arrow) {
    if (!lostFocus) return;
    lostFocus = false;
    arrow.focus({ preventScroll: true });
  }

  return { of, focusNote, settleFocus };
}
