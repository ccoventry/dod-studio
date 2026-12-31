// strings.js
//
// Single centralized source for every user-facing English string in the
// studio frontend. NOT an i18n system — no language switching, no
// key-based lookup abstraction beyond plain named constants/functions. The
// point is purely "one place to find/edit any UI string."
//
// Grouped by pane/feature area for readability. Static strings are plain
// values; strings built from a template/interpolation are functions that
// return the built string (keeps the interpolation logic here, not
// scattered across the pane files).
//
// Rust backend error strings (src-tauri/) and console.log/console.error
// developer diagnostics are explicitly OUT OF SCOPE and are not represented
// here — only text actually shown to the end user.

import { SHELL_STRINGS } from './strings/shell.js';
import { SHARED_STRINGS } from './strings/shared.js';
import { WORKSPACE_STRINGS } from './strings/workspace.js';
import { LOCAL_COPIES_STRINGS } from './strings/local_copies.js';
import { MISSING_DEMOS_STRINGS } from './strings/missing_demos.js';
import { HIGHLIGHT_TAGS_STRINGS } from './strings/highlight_tags.js';
import { HIGHLIGHTS_STRINGS } from './strings/highlights.js';
import { BETTER_COPY_STRINGS } from './strings/better_copy.js';
import { COVERED_DEMOS_STRINGS } from './strings/covered_demos.js';
import { CAPTURE_CONFIG_STRINGS } from './strings/capture_config.js';
import { CAPTURE_STRINGS } from './strings/capture.js';
import { RENDER_STRINGS } from './strings/render.js';
import { REPAIR_STRINGS } from './strings/repair.js';
import { AUDITOR_STRINGS } from './strings/auditor.js';
import { ANALYZER_STRINGS } from './strings/analyzer.js';
import { BLENDER_STRINGS } from './strings/blender.js';
import { HD_STRINGS } from './strings/hd.js';
import { OVERVIEWS_STRINGS } from './strings/overviews.js';
import { COMMANDS_PAGE_STRINGS } from './strings/commands_page.js';
import { SETUP_STRINGS } from './strings/setup.js';
import { REPORT_STRINGS } from './strings/report.js';
import { NEW_UI_STRINGS } from './strings/new_ui.js';
import { DEMOS_PAGE_STRINGS } from './strings/demos_page.js';
import { LIKELY_KEEPS_STRINGS } from './strings/likely_keeps.js';
import { CLIPS_BATCH_STRINGS } from './strings/clips_batch.js';
import { CAPTURE_NEEDS_STRINGS } from './strings/capture_needs.js';
import { CLIP_TAKES_STRINGS } from './strings/clip_takes.js';
import { CLIPS_PAGE_STRINGS } from './strings/clips_page.js';
import { HIGHLIGHTS_SIDE_STRINGS } from './strings/highlights_side.js';
import { MATCH_LINE_STRINGS } from './strings/match_line.js';
import { SETTINGS_PAGE_STRINGS } from './strings/settings_page.js';
import { HELP_SETUP_PAGES_STRINGS } from './strings/help_setup_pages.js';
import { POP_UPS_STRINGS } from './strings/pop_ups.js';
import { FIND_BY_PLAYER_STRINGS } from './strings/find_by_player.js';
import { WATCH_IN_GAME_STRINGS } from './strings/watch_in_game.js';
import { QUEUE_ATTENTION_STRINGS } from './strings/queue_attention.js';
import { AFTER_DAMAGE_STRINGS } from './strings/after_damage.js';
import { FINISH_NEEDS_STRINGS } from './strings/finish_needs.js';

// One area per file under strings/, so a feature PR edits its own area's file and
// not one 4,000-line file every PR conflicts in (#604). Key names are unique
// across the areas (strings.test.js).
export const STRINGS = {
  ...SHELL_STRINGS,
  ...SHARED_STRINGS,
  ...WORKSPACE_STRINGS,
  ...LOCAL_COPIES_STRINGS,
  ...MISSING_DEMOS_STRINGS,
  ...HIGHLIGHT_TAGS_STRINGS,
  ...HIGHLIGHTS_STRINGS,
  ...BETTER_COPY_STRINGS,
  ...COVERED_DEMOS_STRINGS,
  ...CAPTURE_CONFIG_STRINGS,
  ...CAPTURE_STRINGS,
  ...RENDER_STRINGS,
  ...AFTER_DAMAGE_STRINGS,
  ...REPAIR_STRINGS,
  ...AUDITOR_STRINGS,
  ...ANALYZER_STRINGS,
  ...BLENDER_STRINGS,
  ...HD_STRINGS,
  ...OVERVIEWS_STRINGS,
  ...COMMANDS_PAGE_STRINGS,
  ...SETUP_STRINGS,
  ...REPORT_STRINGS,
  ...NEW_UI_STRINGS,
  ...DEMOS_PAGE_STRINGS,
  ...LIKELY_KEEPS_STRINGS,
  ...CLIPS_BATCH_STRINGS,
  ...CAPTURE_NEEDS_STRINGS,
  ...CLIP_TAKES_STRINGS,
  ...CLIPS_PAGE_STRINGS,
  ...HIGHLIGHTS_SIDE_STRINGS,
  ...MATCH_LINE_STRINGS,
  ...SETTINGS_PAGE_STRINGS,
  ...HELP_SETUP_PAGES_STRINGS,
  ...POP_UPS_STRINGS,
  ...FIND_BY_PLAYER_STRINGS,
  ...WATCH_IN_GAME_STRINGS,
  ...QUEUE_ATTENTION_STRINGS,
  ...FINISH_NEEDS_STRINGS,
};
