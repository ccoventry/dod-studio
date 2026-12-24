import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';

// main.js holds the app's state, the factories' wiring and boot order; the
// features live in their own modules (#683 took it from 2,155 lines to under
// 800; a second pass took it from 900 to under 560). The budget is a backstop,
// not a target: build a feature in its own module from its first line and wire
// it in with one startX/createX call. Growing past the budget should be a
// decision, not drift: raise the number here only with a reason in the PR.
const BUDGET = 602; // +2: the import and one call that keep the settings snapshot older projects start from, once settings load, its logic in project_settings_snapshot.js (#1085); +2: Last Batch's import and one startLastBatchDeletes wiring line, its logic in batch_results.js (#2272); +2: Watch in Game and Test Capture on a Highlight Details row, its import and one createWatchInGame wiring line, its logic in watch_in_game.js and watch_in_game_logic.js (#2113); +2: the needs-attention bar's import and one createQueueAttention call (queue_attention.js, #2065); +2: Find by Player's import and its one startFindByPlayer wiring line, its logic in find_by_player.js and find_by_player_logic.js (#2061); +11: one copy of each recording in the project (#1963): queue_covered_demos.js's import, its factory call (the queue, the review library, demo groups and row ticks it takes), and the project session's and scan's hooks; +2: the setting values view's import and factory call (setting_values.js, #478), its request read from capture_pane.js on the existing import line; +2: the one-time hints notice's import and start call (hints_notice.js, #1819); +1: Review gets the game path as an argument, not read from the page (#1630); +5: demo groups for a half split by reconnects (#1646): demo_groups.js's import, its factory call and comment, and the project session's getter/setter line; its grouping hook and menu actions ride on existing lines; +5: the same highlight in two copies of one recording (#1584): queue_same_highlights.js's import, its factory call and comment, the master pane's lookup, and its reviewSkips handed to Review (its afterLoad, markProjectDirty and Highlight Details hooks ride on existing lines); +2: Help > Report a problem's import and start call (#934); +1: the Render tab gets the project's markDirty, so Find Moved Videos can save the clips' new paths (#1442); +4: Review asking about a demo whose file is missing (review_missing_demos.js), one import and a factory call over three lines (#1376); +5: demo_file_recheck.js's import and call, and the two project_demos.js functions it takes, so a demo renamed while Studio is open shows as missing; +2: startDamagedDemoToasts import and call (#1373); +2: startUnreadSettingsNotice import and call (#1623); +3: Highlight Details' damage warning, its import and one wiring call, the repair handlers shared with the queue row (#1668); +1: the Clear/remove prompt names the project Save Session First writes (queue_actions.js's saveTargetLine, #1747)

describe('main.js', () => {
  it(`stays under ${BUDGET} lines`, () => {
    const lines = readFileSync(new URL('./main.js', import.meta.url), 'utf8').split('\n').length;
    expect(lines).toBeLessThanOrEqual(BUDGET);
  });
});
