import { describe, it, expect, vi } from 'vitest';
import { STRINGS } from './strings.js';
import { alreadySplitNote, damageNotice, renderDamageBanner, sizeText } from './analyzer_damage.js';

describe('damageNotice', () => {
  it('says where a damaged demo stopped being read, and why', () => {
    const report = {
      demo_info: {
        damage: {
          read_up_to_secs: 125.9,
          frame_index: 7,
          byte_offset: 1000,
          bytes_unread: 15 * 1024 * 1024,
          reason: 'message length too long: 70000',
        },
      },
    };
    expect(damageNotice(report)).toBe(
      'Damaged demo: read up to 2:05. The rest of the file (15.0 MB) doesn\'t parse '
      + '(message length too long: 70000), so everything here stops at 2:05.',
    );
  });

  it('says a file cut off before its end plays up to the cut, from the check or from nothing left unread (#1983)', () => {
    const damage = { read_up_to_secs: 410.2, bytes_unread: 20, reason: 'the file ends partway through a frame' };
    const expected = "Damaged demo: cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console.";
    expect(damageNotice({ demo_info: { damage } }, { cutOff: true })).toBe(expected);
    expect(damageNotice({ demo_info: { damage: { ...damage, bytes_unread: 0 } } })).toBe(expected);
    expect(damageNotice({ demo_info: { damage } })).not.toContain('cut off at');
    // The analysis's reason, as now and with the longer words an earlier build saved.
    for (const reason of ['the file was cut off before its end', 'the file was cut off before its end and its directory is missing: viewdemo plays it']) {
      expect(damageNotice({ demo_info: { damage: { ...damage, reason } } })).toBe(expected);
    }
  });

  it('says a full copy can bring back the end the file lacks, for a cut and for a gap ahead of it', () => {
    for (const cutOff of [true, false]) {
      const report = { demo_info: { damage: { read_up_to_secs: 410.2, bytes_unread: 20, reason: 'x' } } };
      expect(damageNotice(report, { cutOff, missingEnd: true })).toBe(damageNotice(report, { cutOff }) + STRINGS.REPAIR.MISSING_END);
    }
  });

  it('is null for a demo that read to the end, and for an older cache entry', () => {
    expect(damageNotice({ demo_info: { damage: null } })).toBeNull();
    expect(damageNotice({ demo_info: {} })).toBeNull();
    expect(damageNotice(null)).toBeNull();
  });
});

describe('renderDamageBanner while the queue repairs the same demo (#1735)', () => {
  const report = { file_path: 'C:/demos/bad.dem', demo_info: { damage: { read_up_to_secs: 10, bytes_unread: 5, reason: 'x' } }, state: { signon_maps: ['dod_anzio'] } };
  const banner = () => ({ dataset: {}, innerHTML: '', hidden: true, querySelector: () => null, querySelectorAll: () => [] });

  it('says so with no button, also once a check asked for the notice drawn before it answers', async () => {
    let answer;
    const asked = new Promise((resolve) => { answer = resolve; });
    const repairable = { last: () => null, lastMaps: () => null, checkMaps: () => asked };
    const status = { last: () => null, check: vi.fn() };
    const el = banner();
    renderDamageBanner(el, report, vi.fn(), vi.fn(), { repairable, status });
    expect(el.innerHTML).toContain(STRINGS.REPAIR.ANALYZER_BUTTON);
    renderDamageBanner(el, report, vi.fn(), vi.fn(), { repairable, status, queueBusy: true });
    expect(el.innerHTML).not.toContain('<button');
    expect(el.innerHTML).toContain(STRINGS.REPAIR.ANALYZER_QUEUE_BUSY);
    answer(['dod_anzio', 'dod_flash']);
    await asked;
    await Promise.resolve();
    expect(el.innerHTML).not.toContain('<button');
    expect(status.check).not.toHaveBeenCalled();
  });
});

describe('alreadySplitNote', () => {
  const MAPS = ['dod_anzio', 'dod_pandemic_aim', 'dod_thunder2_b5a'];
  const SPLIT = { split: true, files: ['m1_h2_repaired_split1_anzio.dem', 'm1_h2_repaired_split3_thunder2_b5a.dem'] };

  it('says a demo damaged before its level change was repaired and split, naming the pieces', () => {
    // The analysis stops at the damage, so it knows one map; the repair
    // check's scan found the other two.
    expect(alreadySplitNote(['dod_anzio'], MAPS, SPLIT)).toEqual({
      text: 'Already repaired and split into its 3 maps (dod_anzio, dod_pandemic_aim, dod_thunder2_b5a) next to it.',
      title: 'Split next to it into: m1_h2_repaired_split1_anzio.dem, m1_h2_repaired_split3_thunder2_b5a.dem',
    });
  });

  it('adds nothing when the multi-map notice above already says it was split', () => {
    expect(alreadySplitNote(['dod_anzio', 'dod_pandemic_aim'], MAPS, SPLIT)).toBeNull();
  });

  it('adds nothing until the maps are split', () => {
    expect(alreadySplitNote(['dod_anzio'], MAPS, { split: false, files: [] })).toBeNull();
    expect(alreadySplitNote(['dod_anzio'], MAPS, null)).toBeNull();
  });
});

describe('sizeText', () => {
  it('reads in KB under a megabyte and in MB from one', () => {
    expect(sizeText(633)).toBe('1 KB');
    expect(sizeText(1500)).toBe('2 KB');
    expect(sizeText(1024 * 1024)).toBe('1.0 MB');
  });
});
