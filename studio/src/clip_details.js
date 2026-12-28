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
import { rendersOf } from './take_renders.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const everyPlayer = () => true;

/** What the details were drawn from. A note or a name being typed is not in it: its box
 *  shows it already, and a redraw would take the caret. */
const drawnFrom = ({ streak, keys }, takeIndex) => JSON.stringify([
  streak.status, streak.statusByHand, streak.curation, streak.start_index, streak.end_index, keys,
  keys.map((key) => rendersOf(takeIndex, key).length),
]);

/** The caret's place in a text box, or null: a number box or a button has none to read. */
export const caretOf = (box) => (box.selectionStart == null ? null : [box.selectionStart, box.selectionEnd]);

/**
 * @param {object} app  same (queue_same_highlights.js), getTakeIndex(), getProjectTeams(), history
 *   (capture_history.js), thumbOf(clip) the render list's picture of its take or null,
 *   and onEdit(clip) for each change made here.
 * @returns {{ of: (clip) => HTMLElement }}  the clip's details, the same element until
 *   something in them changed.
 */
export function createClipDetails({ same, getTakeIndex, getProjectTeams, history, thumbOf, onEdit }) {
  let shown = { streak: null, from: '', node: null, updateSame: null };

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

    // An Undo in a toast can outlive the highlight: another project's is then in its place.
    const edited = () => { if (same.holds(streak)) onEdit(clip); };
    // Answered for both copies, so the boxes here hold an old answer.
    const answered = () => {
      shown.from = '';
      edited();
    };
    node.querySelector('.streak-curation-select').addEventListener('change', (e) => {
      setCuration(streak, e.target.value);
      edited();
    });
    wireStatus(node, streak, edited);
    // Once the key or click that left the box has put the focus in the next one: a redraw
    // in between takes that box away, and the focus with it.
    wireKillRange(node, streak, () => setTimeout(edited));
    wireClipName(node, { demo, streak, projectTeams: getProjectTeams(), onChange: edited });
    const wireSame = () => wireUseOnBoth(node, {
      streak, demo, conflict: same.conflictOf(streak), stillInQueue: (s) => same.holds(s), onChanged: answered,
    });
    const note = sameHighlightNote(streak, same, everyPlayer);
    node.querySelector('.same-highlight-slot').innerHTML = note;
    rememberSameNote(node, note);
    wireSame();
    const updateSame = () => {
      if (redrawSameRow(node, { streak, same, isShown: everyPlayer, skipped: isSkipped(streak) })) wireSame();
    };
    wireNote(node, streak, () => {
      updateSame();
      edited();
    });
    history.show(node, demo, streak);
    return { node, updateSame };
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

  /** Keeps the focus on the box it was in, and its caret, when the details are drawn again. */
  function redraw(clip, from) {
    const box = shown.node?.contains(document.activeElement) ? document.activeElement : null;
    const refocus = box && { name: box.classList[0], value: box.value, caret: caretOf(box) };
    shown = { streak: clip.streak, from, ...build(clip), refocus };
  }

  function of(clip) {
    const from = drawnFrom(clip, getTakeIndex());
    if (shown.streak !== clip.streak || shown.from !== from) redraw(clip, from);
    // The other copy may have been answered since.
    else shown.updateSame();
    drawPicture(shown.node, clip);
    return shown.node;
  }

  /** Once the details are in the page again; `row` is the clip's own button, for a focus
   *  that was on something that is gone or can't be told apart. */
  function settleFocus(row) {
    if (!shown.refocus) return;
    const { name, value, caret } = shown.refocus;
    shown.refocus = null;
    // "Use on both" goes with its line; the note it wrote is where the work goes on.
    const instead = name === 'same-highlight-use-btn' ? shown.node.querySelector('.streak-notes-input') : row;
    const box = (name && shown.node.querySelector(`.${name}`)) || instead;
    box.focus({ preventScroll: true });
    if (caret && box.value === value) box.setSelectionRange(...caret);
    // As a Tab into a Kill Range box leaves it: what is typed next takes the number's place.
    if (box.type === 'number') box.select();
  }

  return { of, settleFocus };
}
