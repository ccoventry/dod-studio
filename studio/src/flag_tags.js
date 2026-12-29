// flag_tags.js
// The big moments at the flags among a highlight's kills (#1132). The scan
// keeps a list of tags per kill in `streak.flag_tags` (beside `kills`), from
// the killer's side: 'cap_out' (it led into the killer's team taking the last
// flag it needed), 'saved_last_flag' (it kept the enemy from the one flag the
// enemy still needed) and 'cleared_flag' (it stopped a timed capture of any
// other flag). The rules are in analysis/src/flag_moments.rs. A tag this list
// doesn't have, from a scan by another version, is left out.
// highlight_tags.js draws them on the card.

/** The order the tags show in. */
const FLAG_TAGS = ['cap_out', 'saved_last_flag', 'cleared_flag'];

/** How many of the Kill Range's kills carry each tag, as `[tag, count]` in
 *  `FLAG_TAGS` order, only tags with a count. Empty when the highlight
 *  carries no tags (a project saved before #1132, until scanned again). */
export function flagTagCounts(streak) {
  const perKill = streak?.flag_tags;
  if (!Array.isArray(perKill) || perKill.length === 0) return [];
  const start = Math.min(streak.start_index ?? 0, perKill.length - 1);
  const end = Math.max(start, Math.min(streak.end_index ?? perKill.length - 1, perKill.length - 1));
  const range = perKill.slice(start, end + 1);
  return FLAG_TAGS
    .map((tag) => [tag, range.filter((tags) => Array.isArray(tags) && tags.includes(tag)).length])
    .filter(([, count]) => count > 0);
}
