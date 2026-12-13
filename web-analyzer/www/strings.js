// The site's text: Studio's Demo Analyzer text (the report's own, shared with
// the desktop app, #238), plus what only this site says.
import { ANALYZER_STRINGS } from '../../studio/src/strings/analyzer.js';

export const STRINGS = {
  ...ANALYZER_STRINGS,

  // The empty report: this site takes a dropped file, where Studio has folders
  // and a Workspace to pick from.
  EMPTY_DROP_DEMO: 'Drop a .dem file, or click to browse for one.',

  // The worker could not start, or died (analyzer_client.js).
  ANALYZER_STOPPED: 'The analyzer stopped or could not load. Reload the page and try again.',

  // Several demos picked at once (#102); Studio has no batch list.
  BATCH: {
    batchSummary: (total, done, failed) => {
      const parts = [`${done} of ${total} analyzed`];
      if (failed) parts.push(`${failed} failed`);
      return parts.join(', ');
    },
    STATUS_WAITING: 'Waiting',
    statusAnalyzingPct: (pct) => `Analyzing… ${pct}%`,
    STATUS_DONE: 'Done',
    statusFailed: (err) => `Failed: ${err}`,
    VIEW_BUTTON: 'View',
    VIEW_BUTTON_TITLE: 'Show this demo\'s report below',
    DOWNLOAD_ONE_BUTTON: 'JSON',
    DOWNLOAD_ONE_TITLE: 'Download this demo\'s results as a JSON file',
    DOWNLOAD_ALL_BUTTON: 'Download all (JSON)',
    DOWNLOAD_ALL_TITLE: 'Download every demo\'s results as one JSON file (a list, one entry per demo)',
    NO_DEMO_FILES: 'None of those files are .dem demos.',
  },
};
