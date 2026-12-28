// queue_tracked_badge.js
// The bookmark beside a demo with work on it, in the queue's rows (master_pane.js). The
// new look's cards say it with their number of highlights instead (demo_card.js).

// Feather "bookmark" icon, same stroke="currentColor" pattern as
// list_editor.js's trash icon — WebView2 renders emoji as a flat monochrome
// glyph that ignores CSS color, so an inline SVG is what actually themes.
const TRACKED_ICON_SVG = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"></path></svg>`;

/** The bookmark, with `title` as its tooltip. */
export function trackedBadge(title) {
  const badge = document.createElement('span');
  badge.className = 'queue-tracked-badge';
  badge.innerHTML = TRACKED_ICON_SVG;
  badge.style.color = 'var(--warn-orange)';
  badge.style.flexShrink = '0';
  badge.style.display = 'inline-flex';
  badge.title = title;
  return badge;
}
