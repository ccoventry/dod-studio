import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';

// A line ceiling per hot frontend file (#1179), beside main_js_budget.test.js
// and the Rust twin source-checks/tests/file_ceilings.rs. A prompt to look, not a
// limit to design around: a file past its number is asking whether it still
// has one job (docs/coding_standards.md, section 1). Move the code that
// belongs to another area into its own module, or raise the number with the
// reason in the PR. Each is the size on the day it was set plus about 3%.
const CEILINGS = {
  'capture_pane.js': 1440, // +6: Cancel Batch stops Repair first while it repairs (three cut-off demos took 33 s), its logic in cut_off_demos.js (#1983); +11: Repair first does not start a batch that would leave picked highlights out (the picked list read again after it, the check and its logged stop line), the check in cut_off_demos.js (#1983); +5: the before-batch offer to repair demos cut off before their end (its import, the call with its repair step, and reading the queue again after a repair), its logic in cut_off_demos.js (#1983); +2: skipped_demos_line's import and its one startSkippedDemosLine wiring line, its logic in skipped_demos_line.js (#2025); +9: configCheckRequest, the config checks' request shared with the setting values view (#478); +1: the import of batch_serial's bumpBatchSerial for the close prompt (#1835); was 1406 for hl_path_watch's readHlPath (#1630)
  'hd_pane.js': 1350,
  'render_pane.js': 1203, // +2: Tidy Take Folders' import and its one startTakeTidy wiring line, its logic in take_tidy.js (#1527); +1: the import of render_clear_refusals' toastRenderFailure for the Clear Queue refusal warnings (#1881)
  'overviews_pane.js': 1150,
  'analyzer_report.js': 1160, // +10: the tab buttons' wiring, which Studio and the web analyzer each had, and what the two hand the report (#238)
  'analyzer_browser.js': 900,
  'detail_pane.js': 794, // +25: a demo group's parts listed as one (#1646 part 2); +3: the damaged-demo warning's import and call (#1668), its logic in detail_damage_warning_logic.js; +16: a typed note redraws its row's same-highlight parts and the header box (#1590), the redraw itself in same_highlight_rows.js
};

describe('hot frontend files', () => {
  for (const [file, ceiling] of Object.entries(CEILINGS)) {
    it(`${file} stays under ${ceiling} lines`, () => {
      const lines = readFileSync(new URL(`./${file}`, import.meta.url), 'utf8').split('\n').length;
      expect(lines).toBeLessThanOrEqual(ceiling);
    });
  }
});
