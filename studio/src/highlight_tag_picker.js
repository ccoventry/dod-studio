// highlight_tag_picker.js
// Which highlight tags the cards show (#1132): a box per tag in Settings, all ticked
// to begin with, saved for the app. Unticking one takes its chip off the cards and
// nothing else: the highlight stays, in its place, ticked or not (#2095).
//
// The settings file keeps the tags that are off, not the ones that are on, so a tag
// a later build adds starts on, and one only a newer build knows stays as it was.

import { el } from './shell_nodes.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { STRINGS } from './strings.js';

const BOXES = '#config-highlight-tags';

/** Every id highlightTags gives a tag (highlight_tags.js), in the order the boxes show. */
export const HIGHLIGHT_TAG_IDS = Object.freeze([
  'multi_kill', 'grenade_multi_kill', 'fast', 'headshots',
  'wallshot', 'corner_shot', 'noscope', 'flick', 'snipe',
  'grenade', 'melee', 'pistol',
  'while_capping', 'flag_defence', 'cleared_flag',
]);

let off = new Set();

/** Whether the cards show the tag with this id. */
export const isTagShown = (id) => !off.has(id);

/** What settings_sync.js saves; clip_details.js draws a kept clip again once it changed. */
export const highlightTagSettings = () => ({ hidden_highlight_tags: [...off] });

/** Takes the loaded settings; anything but a list of ids leaves every tag on. */
export function applyHighlightTagSettings(settings) {
  const saved = settings?.hidden_highlight_tags;
  off = new Set(Array.isArray(saved) ? saved.filter((id) => typeof id === 'string') : []);
  document.querySelectorAll(`${BOXES} input`).forEach((box) => { box.checked = isTagShown(box.value); });
  showChosenTags();
}

/** Brings the tag rows already on the page in line with the boxes. They hold every tag
 *  the highlight has, the ones that are off hidden, so no card is drawn again. */
function showChosenTags() {
  document.querySelectorAll('.highlight-tags').forEach((row) => {
    const chips = [...row.children];
    chips.forEach((chip) => { chip.hidden = !isTagShown(chip.dataset.tag); });
    row.hidden = chips.every((chip) => chip.hidden);
  });
}

/** Builds the boxes. `persist()` saves the settings file. */
export function startHighlightTagPicker({ persist }) {
  const S = STRINGS.HIGHLIGHT_TAGS;
  const boxes = document.querySelector(BOXES);
  HIGHLIGHT_TAG_IDS.forEach((id) => {
    const { label, title } = S.PICKER[id];
    const line = el('div', 'control-group');
    const box = el('input');
    box.type = 'checkbox';
    box.id = `config-highlight-tag-${id}`;
    box.value = id;
    box.checked = isTagShown(id);
    box.addEventListener('change', () => {
      if (box.checked) off.delete(id);
      else off.add(id);
      showChosenTags();
      logFrontendEvent(S.pickedLog(label, box.checked));
      persist();
    });
    const name = el('label', '', label);
    name.htmlFor = box.id;
    name.title = title;
    line.append(box, name);
    boxes.append(line);
  });
}
