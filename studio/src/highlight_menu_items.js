// highlight_menu_items.js
// Which items a highlight's right-click menu shows on the new look's Demos page, and
// which are dimmed (#1111). Pure, so it is tested without a page; highlight_menu.js
// supplies what each item runs. Watch, Keep, Maybe and Skip aren't in it: they are on
// the line itself.

import { isSkipped } from './take_index.js';
import { STRINGS } from './strings.js';

/**
 * The items top to bottom: open, change, copy.
 * @param {object} facts  demo, streak; clip, or null while the Clips page doesn't list it;
 *   offer, highlight_line_logic.js's tickOffer(); tickTitle; and time, as the line says it.
 * @param {object} run  what each item does: openInClips, openInAnalyzer, openFolder,
 *   setTick(on), openNote, openRange and copyTime.
 */
export function highlightMenuItems({ demo, streak, clip, offer, tickTitle, time }, run) {
  const S = STRINGS.HIGHLIGHTS_SIDE;
  const M = STRINGS.CONTEXT_MENU;
  const gone = demo.missing ? M.DEMO_MISSING : false;
  const kills = (streak.kills || []).length;
  const oneRange = (kills === 0 && S.KILLS_UNKNOWN) || (kills === 1 && S.ONE_KILL);
  const noClip = isSkipped(streak) ? STRINGS.HIGHLIGHTS.SKIPPED_CB_TITLE : S.NOT_IN_CLIPS;
  return [
    { label: S.OPEN_IN_CLIPS, title: S.OPEN_IN_CLIPS_TITLE, disabled: !clip && noClip, onSelect: run.openInClips },
    { label: M.OPEN_IN_ANALYZER, title: S.IN_ANALYZER_TITLE, disabled: gone, onSelect: run.openInAnalyzer },
    { label: M.OPEN_FOLDER, title: S.FOLDER_TITLE, disabled: gone, onSelect: run.openFolder },
    { separator: true },
    offer === 'tick' && { label: S.TICK_FOR_CAPTURE, title: tickTitle, onSelect: () => run.setTick(true) },
    offer === 'untick' && { label: S.UNTICK_FOR_CAPTURE, onSelect: () => run.setTick(false) },
    { label: String(streak.notes || '').trim() ? S.EDIT_NOTE : S.ADD_NOTE, onSelect: run.openNote },
    { label: S.EDIT_RANGE, title: S.EDIT_RANGE_TITLE, disabled: oneRange, onSelect: run.openRange },
    { separator: true },
    { label: S.copyTime(time), title: S.COPY_TIME_TITLE, onSelect: run.copyTime },
  ];
}
