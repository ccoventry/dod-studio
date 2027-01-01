import { describe, it, expect } from 'vitest';
import { STRINGS } from './strings.js';

// The toast formatters: plural and count wording that is easy to break and
// only ever seen at the end of a long scan or before a capture.

describe('scanCompleteToast', () => {
  it('says how many demos were found', () => {
    expect(STRINGS.MAIN.scanCompleteToast(12)).toBe('Scan complete (12 demos found)');
  });

  it('mentions unchanged demos only when there are some (#456)', () => {
    expect(STRINGS.MAIN.scanCompleteToast(3, 0)).toBe('Scan complete (3 demos found)');
    expect(STRINGS.MAIN.scanCompleteToast(3, 40)).toBe(
      'Scan complete (3 new or changed demos found, 40 already in the queue and unchanged)'
    );
  });
});

describe('review refusedToast (#880)', () => {
  it('says a review is running and to end it first', () => {
    expect(STRINGS.REVIEW.refusedToast('viewdemo')).toBe(
      "A review is running in the game, so it didn't load the preview. End the review first (Stop), then try again."
    );
  });

  it('names a seek as a jump, and anything else plainly', () => {
    expect(STRINGS.REVIEW.refusedToast('ds_demo_seek_to')).toContain("didn't jump to that time");
    expect(STRINGS.REVIEW.refusedToast('spec_mode')).toContain("didn't do that");
    expect(STRINGS.REVIEW.refusedToast(undefined)).toContain('A review is running in the game');
  });
});

describe('scanCancelledToast', () => {
  it('says nothing was added when Cancel came while listing folders (#843)', () => {
    expect(STRINGS.MAIN.scanCancelledToast(0)).toBe('Scan cancelled, nothing added');
  });

  it('counts the demos parsed before the cancel', () => {
    expect(STRINGS.MAIN.scanCancelledToast(4)).toBe('Scan cancelled (4 demos added before cancel)');
  });
});

describe('skippedDemosToast', () => {
  const skipped = (n) =>
    Array.from({ length: n }, (_, i) => ({ name: `d${i + 1}.dem`, reason: 'too short' }));

  it('names up to three demos with their reasons', () => {
    expect(STRINGS.MAIN.skippedDemosToast(skipped(2))).toBe(
      '2 demos could not be read and were skipped: d1.dem (too short); d2.dem (too short)'
    );
  });

  it('counts the rest past three instead of listing them', () => {
    const text = STRINGS.MAIN.skippedDemosToast(skipped(5));
    expect(text).toContain('d3.dem (too short); and 2 more');
    expect(text).not.toContain('d4.dem');
    expect(text.startsWith('5 demos')).toBe(true);
  });

  it('has no "and N more" at exactly three', () => {
    expect(STRINGS.MAIN.skippedDemosToast(skipped(3))).not.toContain('more');
  });
});

describe('bannedCommandsWarning', () => {
  it('is singular for one command', () => {
    const text = STRINGS.CAPTURE.bannedCommandsWarning(1);
    expect(text).toMatch(/^1 command in /);
    expect(text).toContain('fix or remove it');
  });

  it('is plural otherwise', () => {
    const text = STRINGS.CAPTURE.bannedCommandsWarning(3);
    expect(text).toMatch(/^3 commands in /);
    expect(text).toContain('fix or remove them');
  });
});

describe('takesFoundMissing (#1081)', () => {
  it('does not call a clip Cancel cut short missing', () => {
    expect(STRINGS.CAPTURE.takesFoundMissing(0, 1, { cutShort: 1 })).toBe(
      '0/1 take found on disk — 1 cut short by Cancel (partial take, not captured).',
    );
    expect(STRINGS.CAPTURE.takesFoundMissing(1, 3, { missing: 1, cutShort: 1 })).toBe(
      '1/3 takes found on disk — 1 missing, 1 cut short by Cancel (partial take, not captured).',
    );
    expect(STRINGS.CAPTURE.takesFoundMissing(1, 2, { missing: 1 })).toBe('1/2 takes found on disk — 1 missing.');
    // #1105: a take whose video stopped early is not blamed on Cancel.
    expect(STRINGS.CAPTURE.takesFoundMissing(1, 2, { stoppedEarly: 1 })).toBe(
      '1/2 takes found on disk — 1 with video that stops early (partial take, not captured).',
    );
  });

  it('names the game closing or the batch stopping instead of Cancel', () => {
    expect(STRINGS.CAPTURE.takesFoundMissing(1, 2, { cutShort: 1, cutBy: 'game_closed' })).toBe(
      '1/2 takes found on disk — 1 cut short when the game closed (partial take, not captured).',
    );
    expect(STRINGS.CAPTURE.takesFoundMissing(0, 1, { cutShort: 1, cutBy: 'stopped' })).toBe(
      '0/1 take found on disk — 1 cut short when the batch stopped (partial take, not captured).',
    );
    expect(STRINGS.BATCH_RESULTS.cutShortBy('game_closed')).toBe('Cut short: the game closed (partial take, not captured)');
    expect(STRINGS.BATCH_RESULTS.cutShortBy(null)).toBe(STRINGS.BATCH_RESULTS.STATUS.cut_short);
    // An OBS recording nobody stopped, found by the catch-up after a restart (#20).
    expect(STRINGS.BATCH_RESULTS.cutShortBy('studio_closed')).toBe('Cut short: DoD Studio closed while OBS recorded it (not captured)');
  });

  it('says a clip the batch ended before reaching is not reached, not missing (#1434)', () => {
    expect(STRINGS.CAPTURE.takesFoundMissing(174, 340, { notReached: 165, cutShort: 1 })).toBe(
      '174/340 takes found on disk — 165 not reached (batch cancelled), 1 cut short by Cancel (partial take, not captured).',
    );
    expect(STRINGS.CAPTURE.takesFoundMissing(1, 3, { notReached: 2, endedBy: 'game_closed' })).toBe(
      '1/3 takes found on disk — 2 not reached (the game closed).',
    );
    // #1685: a stop for room is not called a cancel.
    expect(STRINGS.CAPTURE.takesFoundMissing(12, 31, { notReached: 19, endedBy: 'room' })).toContain('19 not reached (the batch stopped for lack of room)');
    expect(STRINGS.BATCH_RESULTS.notReachedBy('room')).not.toMatch(/cancel/);
    expect(STRINGS.BATCH_RESULTS.notReachedBy('cancel')).toBe('Not reached: the batch was cancelled first');
    expect(STRINGS.BATCH_RESULTS.notReachedBy('stopped')).toBe('Not reached: the batch stopped first');
  });

  it('says a take OBS started late is missing its opening, not missing (#1109)', () => {
    expect(STRINGS.CAPTURE.takesFoundMissing(2, 3, { startedLate: 1 })).toBe(
      "2/3 takes found on disk — 1 OBS started recording late (missing the clip's opening, not captured).",
    );
    expect(STRINGS.BATCH_RESULTS.startedLate(240)).toBe("OBS started 240 ms late: missing the clip's opening (not captured)");
  });

  it('says a clip the game reported failed is failed, not missing (#1401)', () => {
    expect(STRINGS.CAPTURE.takesFoundMissing(1, 3, { missing: 1, failed: 1 })).toBe(
      '1/3 takes found on disk — 1 missing, 1 failed in the game (not captured).',
    );
    expect(STRINGS.BATCH_RESULTS.clipFailed('no_start')).toBe('Failed: the game never started recording it (not captured)');
    expect(STRINGS.BATCH_RESULTS.clipShort(16.75, 16.76, 1)).toBe('Captured, but missing 1 kill: 16.75 s of 16.76 s planned');
    expect(STRINGS.BATCH_RESULTS.clipShort(10, 19.88, 0)).toBe('Captured, but short: 10.00 s of 19.88 s planned');
  });
});

describe('finish step (#440)', () => {
  it('mentions clips in progress only when there are some', () => {
    expect(STRINGS.FINISH.progressStatus(3, 12, 2)).toBe('Finishing clips: 3 of 12, 2 in progress');
    expect(STRINGS.FINISH.progressStatus(12, 12, 0)).toBe('Finishing clips: 12 of 12');
  });

  it('says how many clips are ready, and what went wrong only when something did', () => {
    expect(STRINGS.FINISH.doneSummary(12, 0, 0)).toBe('12 clips ready.');
    expect(STRINGS.FINISH.doneSummary(1, 0, 0)).toBe('1 clip ready.');
    expect(STRINGS.FINISH.doneSummary(10, 1, 1)).toBe('10 clips ready, 1 failed, 1 cancelled — see the Render tab.');
  });
});

describe('what finishing clips still needs (#440)', () => {
  const S = STRINGS.FINISH_NEEDS;
  const both = { ffmpeg: true, folder: true, copy: false };

  it('names only what is missing, where each is set, and the way on', () => {
    expect(S.toast(both, 3)).toBe(
      '3 clips were captured, but not made into finished videos yet: Studio needs FFmpeg and an export folder. '
      + 'Pick your ffmpeg.exe in Configuration → Paths (Help → Setup… has a link to get one). '
      + 'Add an export folder in Configuration → Render Settings. '
      + 'Then press Scan for Takes and Start Render Batch in the Render tab. From the next batch on, Studio does this by itself.',
    );
    expect(S.toast({ ...both, folder: false }, 3)).not.toContain('export folder');
    expect(S.toast({ ...both, ffmpeg: false }, 3)).not.toContain('ffmpeg.exe');
    expect(S.status({ ...both, folder: false })).toBe('Clips not finished yet: Studio needs FFmpeg. Set it up, then use the Render tab.');
  });

  it('retries the rows Render While Capturing left failed, which a scan would not', () => {
    const text = S.toast({ ffmpeg: true, folder: false, copy: false, failedRows: true }, 2);
    expect(text).toContain('Then tick the failed rows in the Render tab, press Retry, and press Start Render Batch.');
    expect(text).not.toContain('Scan for Takes');
  });

  it('counts one clip as one', () => {
    expect(S.toast(both, 1)).toMatch(/^1 clip was captured, but not made into a finished video yet:/);
  });

  it('doesn\'t say an OBS clip kept as captured isn\'t a video, and keeps it from being re-encoded', () => {
    const copy = { ffmpeg: false, folder: true, copy: true };
    expect(S.toast(copy, 2)).toMatch(/^2 clips were captured, but not copied to an export folder yet: Studio needs an export folder\./);
    expect(S.toast(copy, 2)).toContain('tick Skip on each new row');
    expect(S.toast(copy, 2)).not.toContain('finished video');
    expect(S.status(copy)).toMatch(/^Clips not copied yet/);
  });
});

describe('scanCapToast (#531)', () => {
  it('names the bound that stopped the walk', () => {
    expect(STRINGS.MAIN.scanCapToast({ depth: true, entries: false, max_depth: 6, max_entries: 50000 })).toBe(
      'Some demos may be missing: folders more than 6 levels down were not read. Add a folder further down to scan the rest.'
    );
    expect(STRINGS.MAIN.scanCapToast({ depth: true, entries: true, max_depth: 6, max_entries: 50000 })).toContain(
      'not read, and the walk stopped after 50,000 files and folders.'
    );
  });
});

describe('AUDITOR.doneStatus', () => {
  it('counts demos inside archives apart from the loose ones (#929)', () => {
    expect(STRINGS.AUDITOR.doneStatus(3, 0, '0.0 s', 82))
      .toBe('Done in 0.0 s: 3 demos checked and 82 inside archives, 0 with copies.');
  });

  it('leaves archives out when none were looked inside', () => {
    expect(STRINGS.AUDITOR.doneStatus(1, 0, '0.4 s')).toBe('Done in 0.4 s: 1 demo checked, 0 with copies.');
  });
});

describe('networkProtocolValue (#239, #1549)', () => {
  it('says DoD Studio plays a protocol-47 demo from a converted copy', () => {
    expect(STRINGS.ANALYZER.networkProtocolValue(47)).toBe('47 (older protocol): DoD Studio converts a copy when it plays it');
  });

  it('is the bare number for any other protocol', () => {
    expect(STRINGS.ANALYZER.networkProtocolValue(48)).toBe('48');
  });
});

// The catalog is assembled from one file per area (#604); a spread would
// silently let a later area overwrite an earlier one's key.
describe('catalog areas', () => {
  it('no key is defined in two area files', async () => {
    const files = import.meta.glob('./strings/*.js', { eager: true });
    const seen = new Map();
    for (const [file, mod] of Object.entries(files)) {
      for (const area of Object.values(mod)) {
        for (const key of Object.keys(area)) {
          expect(seen.get(key), `${key} in ${file} and ${seen.get(key)}`).toBeUndefined();
          seen.set(key, file);
        }
      }
    }
    expect([...seen.keys()].sort()).toEqual(Object.keys(STRINGS).sort());
  });
});

describe('partialProblemsWarning', () => {
  it('counts the Capture Output entries that are left out', () => {
    expect(STRINGS.CAPTURE.partialProblemsWarning(1)).toBe(
      "One Capture Output entry won't be used (see the red row in the list). Capture will proceed using the rest."
    );
    expect(STRINGS.CAPTURE.partialProblemsWarning(2)).toBe(
      "Some Capture Output entries won't be used (see the red rows in the list). Capture will proceed using the rest."
    );
  });
});

describe('a sentence that ends in a clock time (#2273)', () => {
  it('ends in one full stop, in every language of Windows', () => {
    expect(STRINGS.HD.checkedAt('8:27:00 p.m.')).toBe('Checked at 8:27:00 p.m.');
    expect(STRINGS.HD.checkedAt('20:27:00')).toBe('Checked at 20:27:00.');
    const undo = (...folders) => STRINGS.DEMO_RENAME.undoTitle(2, folders, '1/1/2027, 8:27:00 p.m.');
    expect(undo()).toBe('Put back the 2 demos renamed 1/1/2027, 8:27:00 p.m.');
    expect(undo('D:\\demos')).toBe('Put back the 2 demos in D:\\demos renamed 1/1/2027, 8:27:00 p.m.');
    const crashed = (date, build) => STRINGS.CRASH_MAPS.seen(1, date, build);
    expect(crashed('2027. 01. 15.')).toBe('Seen once, last on 2027. 01. 15.');
    expect(crashed('1/15/2027', 'Anniversary')).toBe('Seen once, last on 1/15/2027, Anniversary build.');
    expect(undo('D:\\a', 'D:\\b', 'D:\\c')).toContain('in D:\\a and 2 more folders renamed');
  });
});
