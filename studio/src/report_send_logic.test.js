import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { STRINGS } from './strings.js';
import {
  MAX_SEND_BYTES, SHORT_ID_DIGITS, shortId, neverFitsASentReport, sendRequest, waitText, outcomeText, readyLines,
  leftOutText, waitingText, startMessages,
} from './report_send_logic.js';

const R = STRINGS.REPORT;
const ID = '3f2a9c1e00000000000000000000abcd';
const VERSIONS = { studio: '0.2.1-17', channel: 'experimental', engine: '25th Anniversary', hlae: '2.194.0', windows: 'Windows 11 Home (build 26300)' };
const COLLECTED = { reportText: 'It froze', kind: 'problem', where: 'game', versions: VERSIONS, paths: ['L/a.md'] };

describe('the values the backend has too', () => {
  const envelope = readFileSync(new URL('../../native/src/problem_report/envelope.rs', import.meta.url), 'utf8');

  it('the size limit and the shown digits are the backend\'s', () => {
    expect(envelope).toContain('pub const MAX_ENVELOPE_BYTES: u64 = 10 * 1024 * 1024;');
    expect(MAX_SEND_BYTES).toBe(10 * 1024 * 1024);
    expect(envelope).toContain(`const SHORT_ID_DIGITS: usize = ${SHORT_ID_DIGITS};`);
  });
});

describe('what is asked of the backend', () => {
  it('holds the text, the picks, the versions and the files', () => {
    expect(sendRequest(COLLECTED)).toEqual({
      report_text: 'It froze', kind: 'problem', place: 'game', versions: VERSIONS, crash_id: null, paths: ['L/a.md'],
    });
    expect(sendRequest({ ...COLLECTED, crashId: 'crash_1.dmp' }).crash_id).toBe('crash_1.dmp');
  });

  it('a suggestion happened nowhere', () => {
    expect(sendRequest({ ...COLLECTED, kind: 'suggestion' }).place).toBeNull();
  });

  it('versions that could not be read are unknown', () => {
    expect(Object.values(sendRequest({ ...COLLECTED, versions: null }).versions)).toEqual(Array(5).fill('unknown'));
  });
});

describe('what came of sending', () => {
  it('a sent report shows the first digits of its ID', () => {
    expect(shortId(ID)).toBe('3f2a9c1e');
    expect(outcomeText(ID, { status: 'sent' })).toBe('Sent. Report ID 3f2a9c1e. Give this ID if you ask about the report.');
  });

  it('one that did not arrive says why and that it is kept', () => {
    expect(outcomeText(ID, { status: 'not_yet', reason: 'no_connection', wait_secs: null })).toBe(`${R.NOT_SENT_NO_CONNECTION} ${R.NOT_SENT_KEPT}`);
    expect(outcomeText(ID, { status: 'not_yet', reason: 'unavailable', wait_secs: null })).toBe(`${R.NOT_SENT_UNAVAILABLE} ${R.NOT_SENT_KEPT}`);
    expect(outcomeText(ID, { status: 'not_yet', reason: 'broke_off', wait_secs: null })).toBe(`${R.NOT_SENT_BROKE_OFF} ${R.NOT_SENT_KEPT}`);
    expect(outcomeText(ID, { status: 'not_yet', reason: 'too_many', wait_secs: 420 }))
      .toBe(`${R.NOT_SENT_TOO_MANY} You can try again in 7 minutes. ${R.NOT_SENT_KEPT}`);
  });

  it('one that was refused does not say it is kept', () => {
    expect(outcomeText(ID, { status: 'refused' })).toBe(R.SEND_REFUSED);
    expect(R.SEND_REFUSED).not.toContain('kept');
  });

  it('a refused report the form no longer holds is said to be gone', () => {
    const text = outcomeText(ID, { status: 'refused' }, { id: ID, written_unix_secs: 1798189200 });
    expect(text).toMatch(/3f2a9c1e.*removed\. Please report it again\.$/);
    expect(text).not.toContain('Save report');
  });

  it('one that is gone is not called sent', () => {
    expect(outcomeText(ID, { status: 'no_longer_waiting' })).toBe(R.NO_LONGER_WAITING);
  });

  it('a wait is rounded up, in minutes up to an hour and hours after', () => {
    expect(waitText(null)).toBe('');
    expect(waitText(0)).toBe('');
    expect(waitText(1)).toBe('You can try again in 1 minute.');
    expect(waitText(3600)).toBe('You can try again in 60 minutes.');
    expect(waitText(3601)).toBe('You can try again in 2 hours.');
    expect(waitText(50000)).toBe('You can try again in 14 hours.');
  });
});

describe('the report that is ready', () => {
  const ready = { files: ['activity_20261225.md'], left_out: null };

  it('lists the text, the versions and each file, and the Discord name only when given', () => {
    expect(readyLines(ready, '')).toEqual([R.READY_TEXT, 'activity_20261225.md']);
    expect(readyLines(ready, 'm00cat')).toEqual([R.READY_TEXT_AND_DISCORD, 'activity_20261225.md']);
  });

  it('says where the crash it is about happened, when Studio knows', () => {
    const lines = readyLines({ ...ready, crash: 'hw.dll+0x6c839' }, '');
    expect(lines).toEqual([R.READY_TEXT, 'Where it crashed or froze: hw.dll+0x6c839', 'activity_20261225.md']);
  });

  it('names a crash dump that stays, with its size and the limit', () => {
    expect(leftOutText(ready)).toBe('');
    const text = leftOutText({ ...ready, left_out: { name: 'hl.exe.1.dmp', size_bytes: 46 * 1024 * 1024 } });
    expect(text).toContain('hl.exe.1.dmp (46.0 MB)');
    expect(text).toContain('10.0 MB');
  });

  it('only a crash dump over the limit can never go: the logs are compressed', () => {
    const big = MAX_SEND_BYTES + 1;
    expect(neverFitsASentReport({ kind: 'crash_dump', size_bytes: big })).toBe(true);
    expect(neverFitsASentReport({ kind: 'crash_dump', size_bytes: 1024 })).toBe(false);
    expect(neverFitsASentReport({ kind: 'hook_log', size_bytes: big })).toBe(false);
  });
});

describe('the waiting reports', () => {
  it('a row is the first line and the date it was written', () => {
    expect(waitingText({ title: 'It froze', written_unix_secs: 1798189200 })).toMatch(/^It froze \(2026-12-2\d \d{2}:\d{2}\)$/);
  });

  it('the start names each report by date and ID, never by the user\'s words, which would be logged', () => {
    const report = { id: ID, title: 'My private words', written_unix_secs: 1798189200 };
    const messages = startMessages({ sent: [report], refused: [report], dropped: [report] });
    expect(messages.map((m) => m.kind)).toEqual(['success', 'warning', 'warning']);
    expect(messages[0].text).toMatch(/^Your report from 2026-12-2\d \d{2}:\d{2} has been sent\. Report ID 3f2a9c1e\.$/);
    for (const { text } of messages) {
      expect(text).toContain('3f2a9c1e');
      expect(text).not.toContain('private');
    }
    expect(startMessages({})).toEqual([]);
  });

  it('two weeks is how long the backend keeps one', () => {
    const outbox = readFileSync(new URL('../../native/src/problem_report/outbox.rs', import.meta.url), 'utf8');
    expect(outbox).toContain('pub const KEEP_DAYS: i64 = 14;');
  });
});
