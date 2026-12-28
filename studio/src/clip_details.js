// clip_details.js
// An open clip on the new look's Clips page: what Highlight Details lets you change on
// it (its status, review mark, Kill Range, clip name and note), its tags and the same
// highlight in another copy, a picture of its take, and every take and render it had.
// The boxes are highlight_card.js's and wired by highlight_fields.js, so each does here
// what it does there.

import { button, el } from './shell_nodes.js';
import { fieldsHtml, reviewSelectHtml, stateHtml } from './highlight_card.js';
import { fillKillRange, wireClipName, wireKillRange, wireNote, wireStatus } from './highlight_fields.js';
import { clipStatus } from './clips_page_logic.js';
import { highlightTagsHtml } from './highlight_tags.js';
import { sameHighlightNote } from './same_highlight_notes.js';
import { redrawSameRow, rememberSameNote, wireUseOnBoth } from './same_highlight_rows.js';
import { statusColor } from './status_colors.js';
import { isSkipped, setCuration } from './take_index.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const everyPlayer = () => true;

/** What the details were drawn from. A note or a name being typed is not in it: its box
 *  shows it already, and a redraw would take the caret. */
const drawnFrom = ({ streak, keys }) =>
  JSON.stringify([streak.status, streak.statusByHand, streak.curation, streak.start_index, streak.end_index, keys]);

/**
 * @param {object} app  same (queue_same_highlights.js), getProjectTeams(), history
 *   (capture_history.js), thumbOf(clip) the render list's picture of its take or null,
 *   and onEdit(clip) for each change made here.
 * @returns {{ of: (clip) => HTMLElement }}  the clip's details, the same element until
 *   something in them changed.
 */
export function createClipDetails({ same, getProjectTeams, history, thumbOf, onEdit }) {
  let shown = { streak: null, from: '', node: null };

  function build(clip) {
    const { demo, streak } = clip;
    fillKillRange(streak);
    const node = el('div', 'clip-details');
    node.innerHTML = `
      <div class="clip-details-marks">
        <label><span>${S.REVIEW}</span>${reviewSelectHtml(streak)}</label>
        <div class="clip-details-status"><span>${S.STATUS}</span>${stateHtml(streak)}</div>
      </div>
      ${fieldsHtml(streak)}
      <div class="same-highlight-slot"></div>
      ${highlightTagsHtml(streak)}`;
    node.prepend(el('div', 'clip-details-picture'));
    // A clip with no status is Pending on this page (clipStatus), so the box says so too.
    const status = node.querySelector('.streak-status-select');
    status.querySelector(`option[value="${STRINGS.HIGHLIGHTS.STATUS_UNSET_DEFAULT}"]`)?.remove();
    status.value = clipStatus(streak);
    status.style.color = statusColor(status.value);

    const edited = () => onEdit(clip);
    node.querySelector('.streak-curation-select').addEventListener('change', (e) => {
      setCuration(streak, e.target.value);
      edited();
    });
    wireStatus(node, streak, edited);
    wireKillRange(node, streak, edited);
    wireClipName(node, { demo, streak, projectTeams: getProjectTeams(), onChange: edited });
    const wireSame = () => wireUseOnBoth(node, {
      streak, demo, conflict: same.conflictOf(streak), stillInQueue: (s) => same.holds(s), onChanged: edited,
    });
    const note = sameHighlightNote(streak, same, everyPlayer);
    node.querySelector('.same-highlight-slot').innerHTML = note;
    rememberSameNote(node, note);
    wireSame();
    wireNote(node, streak, () => {
      if (redrawSameRow(node, { streak, same, isShown: everyPlayer, skipped: isSkipped(streak) })) wireSame();
      edited();
    });
    history.show(node, demo, streak);
    return node;
  }

  /** The take's picture once the render list has made one; a press opens its nine frames. */
  function drawPicture(node, clip) {
    const box = node.querySelector('.clip-details-picture');
    const thumb = thumbOf(clip);
    if (box.dataset.src === (thumb?.src ?? '')) return;
    box.dataset.src = thumb?.src ?? '';
    if (!thumb) {
      box.replaceChildren();
      return;
    }
    const picture = el('img');
    picture.src = thumb.src;
    picture.alt = S.TAKE_PICTURE_TITLE;
    // Today's thumbnail opens them: pressed where it is, whichever one is there then.
    const open = button('clip-picture-btn', undefined, { title: S.TAKE_PICTURE_TITLE, onClick: () => thumbOf(clip)?.click() });
    open.append(picture);
    box.replaceChildren(open);
  }

  /** Keeps the focus on the box it was in when the details are drawn again. */
  function redraw(clip) {
    const focused = shown.node?.contains(document.activeElement) ? document.activeElement.classList[0] : null;
    shown = { streak: clip.streak, from: drawnFrom(clip), node: build(clip), refocus: focused };
  }

  function of(clip) {
    if (shown.streak !== clip.streak || shown.from !== drawnFrom(clip)) redraw(clip);
    drawPicture(shown.node, clip);
    return shown.node;
  }

  /** Once the details are in the page again. */
  function settleFocus() {
    if (!shown.refocus) return;
    shown.node.querySelector(`.${shown.refocus}`)?.focus({ preventScroll: true });
    shown.refocus = null;
  }

  return { of, settleFocus };
}
