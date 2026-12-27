import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  crashIdFor, visibleFiles, pretickedPaths, canSave, issueTitle, reportText, issueUrl, defaultReportName,
  defaultReportPath, tooBigForGitHub, fileDateText, MAX_ISSUE_URL_CHARS, MAX_TITLE_CHARS, ISSUE_NEW_URL,
  REPORT_TEXT_NAME, sameReportForm,
} from './report_logic.js';

const FILES = [
  { path: 'L/activity_20261130.md', name: 'activity_20261130.md', kind: 'activity_log', size_bytes: 2048, kept_bytes: null },
  { path: 'L/activity_20261129.md', name: 'activity_20261129.md', kind: 'activity_log', size_bytes: 1024, kept_bytes: null },
  { path: 'L/dodstudio_goldsrc_hooks_20261130.log', name: 'dodstudio_goldsrc_hooks_20261130.log', kind: 'hook_log', size_bytes: 20 * 1024 * 1024, kept_bytes: 8 * 1024 * 1024 },
  { path: 'G/qconsole.log', name: 'qconsole.log', kind: 'console_log', size_bytes: 4096, kept_bytes: null },
  { path: 'D/hl.exe.5328.dmp', name: 'hl.exe.5328.dmp', kind: 'crash_dump', size_bytes: 46 * 1024 * 1024, kept_bytes: null },
];

const VERSIONS = { studio: '0.2.1-17', channel: 'experimental', engine: '25th Anniversary', hlae: '2.192.4.0', windows: 'Windows 11 Home (build 26300)' };

const paramsOf = (url) => new URL(url).searchParams;

describe('which crash a report is about (#2147)', () => {
  const crash = { id: 'crash_1.dmp', text: 'The game closed unexpectedly at 9:42 PM (x).\n\nWhat I was doing: ' };

  it('is the one the prompt opened it with, whatever is written after its line', () => {
    expect(crashIdFor(crash, crash.text)).toBe('crash_1.dmp');
    expect(crashIdFor(crash, `Hi! ${crash.text}a jump`)).toBe('crash_1.dmp');
  });

  it('is none once that line is gone, or when no prompt opened it', () => {
    expect(crashIdFor(crash, 'The queue is empty')).toBeNull();
    expect(crashIdFor(null, 'It froze')).toBeNull();
    expect(crashIdFor({ id: 'crash_1.dmp', text: '' }, 'It froze')).toBeNull();
  });
});

describe('which files are ticked (#934)', () => {
  it('a problem in Studio ticks the activity logs only', () => {
    expect(pretickedPaths(FILES, { kind: 'problem', where: 'studio' })).toEqual(['L/activity_20261130.md', 'L/activity_20261129.md']);
  });

  it('a problem in the game ticks the hook log, the console log and the activity logs', () => {
    expect(pretickedPaths(FILES, { kind: 'problem', where: 'game' }).sort()).toEqual([
      'G/qconsole.log', 'L/activity_20261129.md', 'L/activity_20261130.md', 'L/dodstudio_goldsrc_hooks_20261130.log',
    ]);
  });

  it('a capture or render ticks every log', () => {
    expect(pretickedPaths(FILES, { kind: 'problem', where: 'capture' })).toHaveLength(4);
  });

  it('a suggestion ticks nothing', () => {
    expect(pretickedPaths(FILES, { kind: 'suggestion', where: 'game' })).toEqual([]);
  });

  it('the crash dump is never ticked by itself', () => {
    for (const where of ['studio', 'game', 'capture']) {
      expect(pretickedPaths(FILES, { kind: 'problem', where })).not.toContain('D/hl.exe.5328.dmp');
    }
  });

  it('the crash dump is offered on a problem only', () => {
    expect(visibleFiles(FILES, 'problem')).toHaveLength(5);
    expect(visibleFiles(FILES, 'suggestion').map((f) => f.kind)).not.toContain('crash_dump');
  });
});

describe('saving waits for a description', () => {
  it('is off for empty or blank text and on once something is written', () => {
    expect(canSave('')).toBe(false);
    expect(canSave('   \n ')).toBe(false);
    expect(canSave(null)).toBe(false);
    expect(canSave('The game froze')).toBe(true);
  });
});

describe('the issue title', () => {
  it('is the first written line', () => {
    expect(issueTitle('\n  Capture stops at clip 3  \nmore detail')).toBe('Capture stops at clip 3');
  });

  it('is cut to its limit with an ellipsis', () => {
    const title = issueTitle('x'.repeat(200));
    expect(Array.from(title)).toHaveLength(MAX_TITLE_CHARS);
    expect(title.endsWith('…')).toBe(true);
  });

  it('never splits an emoji at the cut, so the address can still be built', () => {
    // The emoji is characters 79-80 in UTF-16 units: a cut by units would
    // leave half of it, which encodeURIComponent refuses.
    const line = `${'x'.repeat(78)}\u{1F600}${'y'.repeat(20)}`;
    const title = issueTitle(line);
    expect(title).toBe(`${'x'.repeat(78)}\u{1F600}…`);
    expect(() => issueUrl({ kind: 'problem', where: 'studio', description: line, versions: VERSIONS })).not.toThrow();
  });
});

describe('the report text', () => {
  it('holds the description, where, every version and each attached file', () => {
    const text = reportText({ kind: 'problem', where: 'game', description: ' It froze \n', versions: VERSIONS, files: FILES.slice(0, 3) });
    expect(text.startsWith('It froze\n')).toBe(true);
    for (const part of ['Kind: Problem', 'Where: In the game', 'DoD Studio: 0.2.1-17 (experimental channel)',
      'Game engine: 25th Anniversary', 'HLAE: 2.192.4.0', 'Windows: Windows 11 Home (build 26300)',
      '- activity_20261130.md (2 KB)', '- dodstudio_goldsrc_hooks_20261130.log (its last 8.0 MB)']) {
      expect(text).toContain(part);
    }
  });

  it('a suggestion has no where line and says when nothing is attached', () => {
    const text = reportText({ kind: 'suggestion', where: 'game', description: 'Add x', versions: VERSIONS, files: [] });
    expect(text).toContain('Kind: Suggestion');
    expect(text).not.toContain('Where:');
    expect(text).toContain('No files attached.');
  });

  it('names the ticked files that were gone when it was saved', () => {
    const text = reportText({ kind: 'problem', where: 'studio', description: 'x', versions: VERSIONS, files: [FILES[0]], missing: ['activity_20261129.md'] });
    expect(text).toContain('- activity_20261130.md (2 KB)');
    expect(text).toContain('gone when the report was saved');
    expect(text).toContain('- activity_20261129.md');
  });

  it('a version that could not be read says unknown', () => {
    expect(reportText({ kind: 'problem', where: 'studio', description: 'x', versions: null, files: [] })).toContain('HLAE: unknown');
  });
});

describe('the GitHub new-issue address', () => {
  it('fills in the title, the text with the versions, and the label', () => {
    const url = issueUrl({ kind: 'problem', where: 'game', description: 'It froze\nat 1:23', versions: VERSIONS });
    expect(url.startsWith(`${ISSUE_NEW_URL}?`)).toBe(true);
    const params = paramsOf(url);
    expect(params.get('title')).toBe('It froze');
    expect(params.get('body')).toContain('It froze\nat 1:23');
    expect(params.get('body')).toContain('HLAE: 2.192.4.0');
    expect(params.get('labels')).toBe('bug');
    expect(url).not.toContain('+');
  });

  it('labels a suggestion as an enhancement', () => {
    expect(paramsOf(issueUrl({ kind: 'suggestion', where: 'studio', description: 'Add x', versions: VERSIONS })).get('labels')).toBe('enhancement');
  });

  it('never names the logs, only says they are in the zip', () => {
    const body = paramsOf(issueUrl({ kind: 'problem', where: 'game', description: 'x', versions: VERSIONS })).get('body');
    expect(body).not.toContain('activity_');
    expect(body).toContain('.zip');
  });

  it('a long description is cut to fit and says the whole text is in the zip', () => {
    const description = 'ü word '.repeat(3000);
    const url = issueUrl({ kind: 'problem', where: 'studio', description, versions: VERSIONS });
    expect(url.length).toBeLessThanOrEqual(MAX_ISSUE_URL_CHARS);
    const body = paramsOf(url).get('body');
    expect(body).toContain('report.txt');
    expect(body).toContain('HLAE: 2.192.4.0');
    // As much of the text as fits: within one word of the limit.
    expect(url.length).toBeGreaterThan(MAX_ISSUE_URL_CHARS - 20);
  });
});

describe('the saved file', () => {
  it('is named for the local date and time', () => {
    expect(defaultReportName(new Date(2026, 10, 30, 4, 7))).toBe('dodstudio-report-20261130-0407.zip');
  });

  it('defaults to the Desktop, or the bare name when the Desktop is unknown', () => {
    expect(defaultReportPath('C:\\Users\\x\\Desktop\\', 'r.zip')).toBe('C:\\Users\\x\\Desktop\\r.zip');
    expect(defaultReportPath(null, 'r.zip')).toBe('r.zip');
  });

  it('names its text file as the Rust side writes it', () => {
    const bundle = readFileSync(new URL('../../native/src/problem_report/bundle.rs', import.meta.url), 'utf8');
    expect(bundle).toContain(`pub const REPORT_TEXT_NAME: &str = "${REPORT_TEXT_NAME}";`);
  });

  it('is flagged when it is over GitHub\'s 25 MB', () => {
    expect(tooBigForGitHub(25 * 1024 * 1024)).toBe(false);
    expect(tooBigForGitHub(25 * 1024 * 1024 + 1)).toBe(true);
  });
});

describe('a crash dump row', () => {
  it('shows when the dump was written, in local time', () => {
    const secs = new Date(2026, 10, 28, 2, 49).getTime() / 1000;
    expect(fileDateText(secs)).toBe('2026-11-28 02:49');
  });

  it('shows no date when it is unknown', () => {
    expect(fileDateText(0)).toBe('');
    expect(fileDateText(undefined)).toBe('');
  });
});

describe('whether the form is what the last zip holds (#1621)', () => {
  const saved = { description: 'It froze', kind: 'problem', where: 'game', ticked: ['b', 'a'] };

  it('is the same form with the ticks in another order', () => {
    expect(sameReportForm(saved, { ...saved, ticked: ['a', 'b'] })).toBe(true);
  });

  it('differs on more text, another pick or another tick', () => {
    expect(sameReportForm(saved, { ...saved, description: 'It froze. Then more.' })).toBe(false);
    expect(sameReportForm(saved, { ...saved, kind: 'suggestion' })).toBe(false);
    expect(sameReportForm(saved, { ...saved, where: 'studio' })).toBe(false);
    expect(sameReportForm(saved, { ...saved, ticked: ['a'] })).toBe(false);
  });

  it('is never the same as no saved form', () => {
    expect(sameReportForm(null, saved)).toBe(false);
  });
});

describe('the Discord name (#2147)', () => {
  const report = { kind: 'problem', where: 'game', description: 'It froze', versions: VERSIONS, files: [], missing: [] };

  it('is in the report\'s text only when it is given', () => {
    expect(reportText(report)).not.toContain('Discord');
    expect(reportText({ ...report, discordName: 'm00cat' })).toContain('\nDiscord name: m00cat\n');
  });

  it('never goes in the public GitHub issue', () => {
    expect(decodeURIComponent(issueUrl({ ...report, discordName: 'm00cat' }))).not.toContain('m00cat');
  });

  it('makes a form another one when it changes', () => {
    const form = { description: 'x', kind: 'problem', where: 'game', ticked: [] };
    expect(sameReportForm({ ...form, discordName: '' }, form)).toBe(true);
    expect(sameReportForm({ ...form, discordName: 'm00cat' }, form)).toBe(false);
  });
});
