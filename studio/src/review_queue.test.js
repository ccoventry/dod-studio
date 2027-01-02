import { describe, it, expect } from 'vitest';
import { buildReviewQueue, countForReview, dropRepeats, applyReviewAnswer, applyReviewEdit, heldByGame, fastForwardGap, MIN_FAST_FORWARD_GAP, REVIEW_COVERS, coveredByReview, reviewDemoPaths, hltvPlayersFor, HLTV_PLAYERS, REVIEW_ORDER, reviewKills } from './review_queue.js';
import { streakUid } from './take_index.js';

const streak = (overrides = {}) => ({
  player_index: 1,
  kill_count: 3,
  start_tick: 100,
  end_tick: 300,
  kills: [[100, 10, 'K98'], [200, 12, 'K98'], [300, 15, 'Colt']],
  viewdemo_times: [40.5, 42.5, 45.5],
  ...overrides,
});

const demo = (path, streaks) => ({ path, local_player_index: 1, streaks });

describe('HLTV demos in a review (#822)', () => {
  const life = (player, index, at, extra = {}) =>
    streak({ target_player: player, player_index: index, kills: [[at, at, 'K98']], viewdemo_times: [at], kill_count: 1, ...extra });
  const hltv = {
    path: 'h.dem', is_pov: false, local_player_index: null,
    streaks: [
      life('m00cat', 4, 10),
      life('DICE | stealth', 6, 20, { steam_id: '76561197960265729', spectated: true }),
      life('gskiLL greetz', 9, 30),
    ],
  };
  const pov = demo('p.dem', [streak()]);
  const recorders = [
    { id: '76561197960265729', names: ['stealth'], label: 'stealth' },
    { id: '76561197960265730', names: ['m00cat'], label: 'm00cat' },
  ];
  const queue = (players) => buildReviewQueue([hltv, pov], ['h.dem', 'p.dem'], REVIEW_COVERS.ALL, players).highlights;

  it('plays only the chosen players, matched by SteamID or else by name, and every POV highlight', () => {
    const rows = queue(hltvPlayersFor(HLTV_PLAYERS.RECORDERS, recorders));
    expect(rows.map((h) => [h.demo, h.player])).toEqual([['h.dem', 'm00cat'], ['h.dem', 'DICE | stealth'], ['p.dem', '']]);
  });

  describe('order', () => {
    // gorilla 2:10, m00cat 2:15 (inside gorilla's clip), gorilla 3:00,
    // and Alpha at the same moment as gorilla's first.
    const mixed = {
      path: 'o.dem', is_pov: false, streaks: [
        life('m00cat', 1, 135), life('gorilla', 2, 130), life('gorilla', 2, 180), life('Alpha', 3, 130),
      ],
    };
    const played = (order) => buildReviewQueue([mixed], ['o.dem'], REVIEW_COVERS.ALL, null, order)
      .highlights.map((h) => `${h.player}@${h.kill_times[0]}`);

    it('chronological by default: a later clip starting earlier than one ends still goes by its start, ties A to Z', () => {
      expect(played(undefined)).toEqual(['Alpha@130', 'gorilla@130', 'm00cat@135', 'gorilla@180']);
      expect(played(REVIEW_ORDER.TIME)).toEqual(played(undefined));
    });

    it('by player: A to Z regardless of case, each player by time', () => {
      expect(played(REVIEW_ORDER.PLAYER)).toEqual(['Alpha@130', 'gorilla@130', 'gorilla@180', 'm00cat@135']);
    });
  });

  it('sends the camera player numbered from 1, and none for a POV demo', () => {
    const rows = queue(null);
    expect(rows.map((h) => h.spectate)).toEqual([5, 7, 10, null]);
  });

  it('the box: everyone, every recorder, or one', () => {
    expect(hltvPlayersFor(HLTV_PLAYERS.ALL, recorders)).toBeNull();
    expect(hltvPlayersFor(HLTV_PLAYERS.RECORDERS, recorders)).toEqual(recorders);
    expect(queue(hltvPlayersFor('76561197960265730', recorders)).map((h) => h.player)).toEqual(['m00cat', '']);
  });

  describe('the default: players missing their POV for this half', () => {
    const half = (match, h) => ({ match, half: h });
    const withInfo = (d, info) => Object.assign({ ...d }, { match_info: info });
    // stealth recorded this half; m00cat recorded only another one.
    const here = withInfo(hltv, half(2, 1));
    const stealthHere = withInfo(demo('s1.dem', [streak()]), half(2, 1));
    const m00catElsewhere = withInfo(demo('m2.dem', [streak()]), half(3, 2));
    const demos = [here, stealthHere, m00catElsewhere];
    const recorderOf = (d) => ({ 's1.dem': { id: '76561197960265729' }, 'm2.dem': { id: '76561197960265730' } })[d.path] || null;
    const players = (choice) =>
      buildReviewQueue(demos, ['h.dem'], REVIEW_COVERS.ALL, hltvPlayersFor(choice, recorders, { demos, recorderOf }))
        .highlights.map((h) => h.player);

    it('is what an empty box means, and leaves out whoever recorded this half', () => {
      expect(players(HLTV_PLAYERS.MISSING)).toEqual(['m00cat']);
      expect(players('')).toEqual(['m00cat']);
      expect(players(HLTV_PLAYERS.RECORDERS)).toEqual(['m00cat', 'DICE | stealth']);
    });

    it('counts what the box left out, so an empty review can say why', () => {
      const result = buildReviewQueue(demos, ['h.dem'], REVIEW_COVERS.ALL,
        hltvPlayersFor(HLTV_PLAYERS.MISSING, recorders, { demos, recorderOf }));
      expect(result.notChosen).toBe(2);
    });

    it('an HLTV demo whose half is not known reviews every recorder', () => {
      const unplaced = [withInfo(hltv, null), stealthHere, m00catElsewhere];
      const rows = buildReviewQueue(unplaced, ['h.dem'], REVIEW_COVERS.ALL,
        hltvPlayersFor(HLTV_PLAYERS.MISSING, recorders, { demos: unplaced, recorderOf })).highlights;
      expect(rows.map((h) => h.player)).toEqual(['m00cat', 'DICE | stealth']);
    });
  });
});

describe('Review highlights queue (#623)', () => {
  it('takes only the demos asked for, in the order asked for, each demo by time (#1741)', () => {
    const late = streak({ kills: [[900, 90, 'K98']], viewdemo_times: [120], kill_count: 1 });
    const early = streak();
    const demos = [demo('a.dem', [late, early]), demo('b.dem', [streak()]), demo('c.dem', [streak()])];
    const { highlights, skipped } = buildReviewQueue(demos, ['c.dem', 'a.dem']);
    expect(skipped).toBe(0);
    expect(highlights.map((h) => [h.demo, h.kill_times[0]])).toEqual([
      ['c.dem', 40.5], ['a.dem', 40.5], ['a.dem', 120],
    ]);
  });

  it('carries the kill range from 1, the note and an earlier answer', () => {
    const s = streak({ start_index: 1, end_index: 2, notes: 'flick', curation: 'Skip' });
    const [h] = buildReviewQueue([demo('a.dem', [s])], ['a.dem']).highlights;
    expect(h).toMatchObject({ from: 2, to: 3, note: 'flick', answered: 'no', kill_times: [40.5, 42.5, 45.5] });
    expect(h.key).toBe(streakUid('a.dem', s));
  });

  it("carries each kill's victim and weapon for the game's kill list (#1140)", () => {
    const s = streak({ kills: [[10, 1, 'K98'], [20, 2, 'Colt']], viewdemo_times: [5, 6], victims: ['gskiLL'] });
    const [h] = buildReviewQueue([demo('a.dem', [s])], ['a.dem']).highlights;
    expect(h.kills).toEqual([{ victim: 'gskiLL', weapon: 'K98' }, { victim: '', weapon: 'Colt' }]);
    expect(reviewKills({})).toEqual([]);
  });

  it('leaves out highlights with no demo-player times', () => {
    const demos = [demo('a.dem', [
      streak({ kill_count: 1, kills: [[1, 1, 'K98']], viewdemo_times: [1] }),
      streak({ viewdemo_times: undefined }),
    ])];
    const { highlights, skipped } = buildReviewQueue(demos, ['a.dem']);
    expect(highlights.map((h) => h.kill_times)).toEqual([[1]]);
    expect(skipped).toBe(1);
  });
});

describe('countForReview', () => {
  const marks = [undefined, 'Keep', 'Maybe', 'Skip', 'Keep'];
  const many = (offset) => marks.map((curation, i) =>
    streak({ curation, selected: i % 2 === 0, kills: [[offset + i, i, 'K98']], viewdemo_times: [i + 1], target_player: i % 2 ? 'm00cat' : 'stealth' }));
  const old = streak({ curation: 'Keep', viewdemo_times: [], kills: [[7, 7, 'K98']] });
  const demos = [
    demo('a.dem', [...many(0), old]),
    { path: 'h.dem', is_pov: false, local_player_index: null, streaks: many(100) },
    demo('c.dem', many(200)),
  ];
  const paths = demos.map((d) => d.path);
  // c.dem's highlights are copies of a.dem's.
  const skips = new Map(demos[2].streaks.map((s, i) => [streakUid('c.dem', s), streakUid('a.dem', demos[0].streaks[i])]));

  it('is what a review sends, for each mark, player choice, demo and copy', () => {
    const counts = new Set();
    for (const covers of Object.values(REVIEW_COVERS)) {
      for (const hltvPlayers of [null, [], [{ id: '1', names: ['m00cat'] }], (d) => (d.path === 'h.dem' ? null : [])]) {
        for (const asked of [[], paths, ['c.dem'], ['h.dem', 'c.dem'], ['gone.dem', 'a.dem', 'a.dem']]) {
          for (const known of [new Map(), skips]) {
            const sent = dropRepeats(buildReviewQueue(demos, asked, covers, hltvPlayers), known).highlights.length;
            expect(countForReview(demos, asked, { covers, hltvPlayers, skips: known })).toBe(sent);
            counts.add(sent);
          }
        }
      }
    }
    expect(counts.size).toBeGreaterThan(5);
  });

  it('reads marks as the review does, another copy\'s answer included', () => {
    expect(countForReview(demos, ['a.dem'], { covers: REVIEW_COVERS.UNMARKED })).toBe(1);
    expect(countForReview(demos, ['a.dem'], { covers: REVIEW_COVERS.UNMARKED, markOf: () => 'Keep' })).toBe(0);
  });
});

describe('Review highlights answers (#623)', () => {
  const answerFor = (d, s, overrides) => ({
    demo: d.path, key: streakUid(d.path, s), verdict: 'yes', from: 2, to: 3, note: 'nice', ...overrides,
  });

  it('Yes marks Keep with the kill range and note, and leaves Status and the tick alone', () => {
    const s = streak({ status: 'None' });
    const d = demo('a.dem', [s]);
    expect(applyReviewAnswer([d], answerFor(d, s))).toBe(s);
    expect(s).toMatchObject({ curation: 'Keep', status: 'None', start_index: 1, end_index: 2, notes: 'nice' });
    expect(s.selected).toBeUndefined();
    expect(s.statusByHand).toBeUndefined();
  });

  it('Yes ticks the row only when asked to', () => {
    const s = streak();
    const d = demo('a.dem', [s]);
    applyReviewAnswer([d], answerFor(d, s), { tickYes: true });
    expect(s.selected).toBe(true);
  });

  it('No marks Skip and unticks, even with tick Yes on, and keeps a Captured status', () => {
    const s = streak({ status: 'Captured', selected: true });
    const d = demo('a.dem', [s]);
    applyReviewAnswer([d], answerFor(d, s, { verdict: 'no' }), { tickYes: true });
    expect(s).toMatchObject({ curation: 'Skip', selected: false, status: 'Captured' });
  });

  it('a mark set in either place is the answer the game is sent', () => {
    const kept = streak({ curation: 'Keep' });
    const fresh = streak({ kills: [[5, 1, 'K98'], [6, 2, 'K98'], [7, 3, 'K98']] });
    const answered = buildReviewQueue([demo('a.dem', [kept, fresh])], ['a.dem']).highlights.map((h) => h.answered);
    expect(answered).toEqual(['yes', null]);
  });

  it("a mark shown from another copy is the answer the game is sent, as the Review box counts it", () => {
    const sent = buildReviewQueue([demo('a.dem', [streak()])], ['a.dem'], REVIEW_COVERS.KEEP, null, { markOf: () => 'Keep' });
    expect(sent.highlights.map((h) => h.answered)).toEqual(['yes']);
  });

  it('Maybe marks Maybe, never ticks, and leaves an earlier tick alone (#661)', () => {
    const fresh = streak();
    const ticked = streak({ kills: [[5, 1, 'K98'], [6, 2, 'K98'], [7, 3, 'K98']], selected: true });
    const d = demo('a.dem', [fresh, ticked]);
    applyReviewAnswer([d], answerFor(d, fresh, { verdict: 'maybe' }), { tickYes: true });
    applyReviewAnswer([d], answerFor(d, ticked, { verdict: 'maybe' }), { tickYes: true });
    expect(fresh).toMatchObject({ curation: 'Maybe', notes: 'nice' });
    expect(fresh.selected).toBeUndefined();
    expect(ticked).toMatchObject({ curation: 'Maybe', selected: true });
    expect(buildReviewQueue([d], ['a.dem']).highlights.map((h) => h.answered)).toEqual(['maybe', 'maybe']);
  });

  it('a range past the kills is pulled in', () => {
    const s = streak();
    const d = demo('a.dem', [s]);
    applyReviewAnswer([d], answerFor(d, s, { from: 3, to: 9 }));
    expect([s.start_index, s.end_index]).toEqual([2, 2]);
  });

  it("the game's kill range and note form sets both and leaves the mark and tick alone (#1139)", () => {
    const s = streak({ curation: 'Maybe', selected: true, notes: 'old' });
    const d = demo('a.dem', [s]);
    const held = heldByGame(buildReviewQueue([d], ['a.dem']).highlights);
    const { verdict: _, ...edit } = answerFor(d, s, { note: 'the flick' });
    expect(applyReviewEdit([d], edit, { held })).toBe(s);
    expect(s).toMatchObject({ curation: 'Maybe', selected: true, start_index: 1, end_index: 2, notes: 'the flick' });
    expect(applyReviewEdit([d], { ...edit, key: 'nope' })).toBeNull();
  });

  it('a range narrowed in game refreshes kill count, ticks, duration and timeline (#1396)', () => {
    const s = streak();
    const d = demo('a.dem', [s]);
    const held = heldByGame(buildReviewQueue([d], ['a.dem']).highlights);
    applyReviewEdit([d], { demo: d.path, key: streakUid(d.path, s), from: 2, to: 2, note: '' }, { held });
    expect(s).toMatchObject({ kill_count: 1, start_tick: 200, end_tick: 200, duration_string: '0:00', timeline_string: 'K98' });
    applyReviewAnswer([d], answerFor(d, s, { from: 1, to: 3 }), { held });
    expect(s).toMatchObject({ kill_count: 3, start_tick: 100, end_tick: 300 });
    expect(s.timeline_string).toContain('Colt');
  });

  it('an answer that keeps the range leaves the derived fields alone (#1396)', () => {
    const s = streak({ start_index: 1, end_index: 2, kill_count: 99, start_tick: 1, end_tick: 2 });
    const d = demo('a.dem', [s]);
    applyReviewAnswer([d], answerFor(d, s));
    expect(s).toMatchObject({ kill_count: 99, start_tick: 1, end_tick: 2 });
  });

  it('an answer for a highlight no longer in the queue changes nothing', () => {
    const s = streak();
    const d = demo('a.dem', [s]);
    expect(applyReviewAnswer([d], { ...answerFor(d, s), demo: 'gone.dem' })).toBeNull();
    expect(applyReviewAnswer([d], { ...answerFor(d, s), key: 'nope' })).toBeNull();
    expect(s.curation).toBeUndefined();
  });
});

describe('What a review covers (#661)', () => {
  const marked = (curation, at) => streak({ kills: [[at, 1, 'K98']], viewdemo_times: [at], kill_count: 1, curation });
  const d = demo('a.dem', [marked('Keep', 10), marked(undefined, 20), marked('Maybe', 30), marked('Skip', 40)]);
  const times = (covers) => buildReviewQueue([d], ['a.dem'], covers).highlights.map((h) => h.kill_times[0]);

  it('All plays every highlight, whatever its mark', () => {
    expect(times(REVIEW_COVERS.ALL)).toEqual([10, 20, 30, 40]);
    expect(times(undefined)).toEqual([10, 20, 30, 40]);
  });

  it('each mark, or no mark, picks just those rows', () => {
    expect(times(REVIEW_COVERS.UNMARKED)).toEqual([20]);
    expect(times(REVIEW_COVERS.KEEP)).toEqual([10]);
    expect(times(REVIEW_COVERS.MAYBE)).toEqual([30]);
    expect(times(REVIEW_COVERS.SKIP)).toEqual([40]);
  });

  it('ticked demos win; with none ticked, the shown demos are reviewed', () => {
    expect(reviewDemoPaths(['b.dem'], ['a.dem', 'b.dem'])).toEqual(['b.dem']);
    expect(reviewDemoPaths([], ['a.dem', 'b.dem'])).toEqual(['a.dem', 'b.dem']);
    expect(reviewDemoPaths(undefined, undefined)).toEqual([]);
  });

  it('Ticked plays just the highlights ticked for capture, whatever their mark', () => {
    const t = (curation, at, selected) => ({ ...marked(curation, at), selected });
    const ticked = demo('b.dem', [t('Keep', 10, true), t('Keep', 20, false), t(undefined, 30, true), t('Skip', 40)]);
    const rows = buildReviewQueue([ticked], ['b.dem'], REVIEW_COVERS.TICKED).highlights;
    expect(rows.map((h) => h.kill_times[0])).toEqual([10, 30]);
    expect(coveredByReview({ selected: true }, REVIEW_COVERS.TICKED)).toBe(true);
    expect(coveredByReview({ curation: 'Keep' }, REVIEW_COVERS.TICKED)).toBe(false);
  });

  it('coveredByReview agrees with the queue', () => {
    expect(coveredByReview({ curation: 'Maybe' }, REVIEW_COVERS.MAYBE)).toBe(true);
    expect(coveredByReview({ curation: 'Maybe' }, REVIEW_COVERS.UNMARKED)).toBe(false);
    expect(coveredByReview({}, REVIEW_COVERS.UNMARKED)).toBe(true);
    expect(coveredByReview({ curation: 'Skip' }, 'something new')).toBe(true);
  });
});

describe('Review highlights fast-forward setting (#665)', () => {
  it('sends nothing when the box is off', () => {
    expect(fastForwardGap(false, '8')).toBeNull();
  });

  it('sends the seconds typed, held to 7..120', () => {
    expect(fastForwardGap(true, '12')).toBe(12);
    expect(fastForwardGap(true, '3')).toBe(MIN_FAST_FORWARD_GAP);
    expect(fastForwardGap(true, '999')).toBe(120);
  });

  it('falls back to 8 for a blank or unreadable box', () => {
    expect(fastForwardGap(true, '')).toBe(8);
    expect(fastForwardGap(true, undefined)).toBe(8);
    expect(fastForwardGap(true, 'abc')).toBe(8);
  });
});

describe('applyReviewEdit leaves a row without a note without one (#1590)', () => {
  it('writes no empty note onto a highlight that never had one, and clears one that did', () => {
    const s = streak();
    const d = demo('a.dem', [s]);
    const edit = { demo: d.path, key: streakUid(d.path, s), from: 1, to: 3 };
    applyReviewEdit([d], { ...edit, note: '' });
    expect('notes' in s).toBe(false);
    s.notes = 'typed';
    const held = heldByGame(buildReviewQueue([d], ['a.dem']).highlights);
    applyReviewEdit([d], { ...edit, note: undefined }, { held });
    expect(s.notes).toBe('');
  });
});

describe('what an answer leaves as Studio has it: the game answers from its own copy', () => {
  /** A review of one highlight with `work` on it, and what the game sends for it: `typed` is what was changed in the game. */
  function reviewOf(work) {
    const s = streak(work);
    const d = demo('a.dem', [s]);
    const { highlights } = buildReviewQueue([d], ['a.dem']);
    const held = heldByGame(highlights);
    const [{ key, from, to, note }] = highlights;
    // native/src/review_queue.rs's field, then the game's clean_note.
    const sent = { demo: 'a.dem', key, from, to, note: [...note.replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ').trim()].slice(0, 500).join('') };
    return {
      s,
      answer: (typed) => applyReviewAnswer([d], { ...Object.assign(sent, typed), verdict: 'yes' }, { held }),
      save: (typed) => applyReviewEdit([d], Object.assign(sent, typed), { held }),
    };
  }

  it('a note typed in Studio since', () => {
    const { s, answer } = reviewOf({});
    s.notes = 'use the slow one';
    answer();
    expect(s).toMatchObject({ curation: 'Keep', notes: 'use the slow one' });
  });

  it('a Kill Range changed in Studio since', () => {
    const { s, answer } = reviewOf({});
    Object.assign(s, { start_index: 1, end_index: 1 });
    answer();
    expect([s.start_index, s.end_index]).toEqual([1, 1]);
  });

  it('the line breaks and the end of a long note', () => {
    const notes = `intro\nslow-mo on kill 3\n${'x'.repeat(600)}`;
    const { s, answer } = reviewOf({ notes });
    answer();
    expect(s.notes).toBe(notes);
  });

  it('but not what was changed in the game, which comes later', () => {
    const { s, save, answer } = reviewOf({ notes: 'old', start_index: 0, end_index: 1 });
    save({ note: 'new', from: 2, to: 3 });
    expect(s).toMatchObject({ notes: 'new', start_index: 1, end_index: 2 });
    save({ note: '', from: 1 });
    expect(s).toMatchObject({ notes: '', start_index: 0, end_index: 2 });
    // And a change here after that stays again.
    s.notes = 'once more';
    answer();
    expect(s.notes).toBe('once more');
  });

  it('both notes, when it was changed on both sides', () => {
    const { s, answer } = reviewOf({ notes: 'old' });
    s.notes = 'from Studio';
    answer({ note: 'from the game' });
    expect(s.notes).toBe('from Studio / from the game');
  });

  it('a note joined once takes the newest from the game in place of its own part', () => {
    const { s, save } = reviewOf({ notes: 'old' });
    s.notes = 'from Studio';
    for (const [note, now] of [['g1', 'from Studio / g1'], ['g2', 'from Studio / g2'], ['', 'from Studio'], ['g3', 'from Studio / g3']]) {
      save({ note });
      expect(s.notes).toBe(now);
    }
  });

  it('the end of a note longer than the game keeps, when it is changed there', () => {
    const { s, save } = reviewOf({ notes: `${'x'.repeat(600)} the end` });
    save({ note: 'short' });
    expect(s.notes).toBe(`short${'x'.repeat(100)} the end`);
    save({ note: 'shorter' });
    expect(s.notes).toBe(`shorter${'x'.repeat(100)} the end`);
    save({ note: '' });
    expect(s.notes).toBe('');
  });

  it('the space or line break where a long note is cut, when it is changed there', () => {
    for (const gap of [' ', '\n', ' \n ']) {
      const { s, save } = reviewOf({ notes: `${'x'.repeat(500 - gap.length)}${gap}next ` });
      save({ note: 'xx last' });
      expect(s.notes).toBe(`xx last${gap}next `);
    }
    const { s, save } = reviewOf({ notes: 'short ' });
    save({ note: 'shorter' });
    expect(s.notes).toBe('shorter');
  });

  it('the note the game sends too, typed there and in Studio with a line break', () => {
    const { s, save } = reviewOf({});
    s.notes = 'A\nsecond line';
    save({ note: 'A second line' });
    expect(s.notes).toBe('A\nsecond line');
  });

  it('the line breaks of a note the game sends back with nothing known of it', () => {
    const s = streak({ notes: 'two\nlines' });
    const d = demo('a.dem', [s]);
    applyReviewAnswer([d], { demo: 'a.dem', key: streakUid('a.dem', s), verdict: 'yes', from: 1, to: 3, note: 'two lines' });
    expect(s.notes).toBe('two\nlines');
  });

  describe('from an earlier review, while Studio was closed', () => {
    /** The review's highlight with `work`, `here` changed in Studio since and `there` in the game. */
    function late(work, here, there) {
      const s = streak(work);
      const d = demo('a.dem', [s]);
      const held = new Map(JSON.parse(JSON.stringify([...heldByGame(buildReviewQueue([d], ['a.dem']).highlights, [d])])));
      const [[key, { from, to, note }]] = held;
      const stayed = new Set();
      Object.assign(s, here);
      const answer = (more) => applyReviewAnswer([d], { demo: 'a.dem', key, verdict: 'no', from, to, note, ...there, ...more }, { tickYes: true, held, stayed });
      answer();
      return { s, stayed, answer };
    }

    it('an untouched Kill Range and note leave the newer ones', () => {
      const { s, stayed } = late({ start_index: 1, end_index: 2, notes: 'first try' }, { start_index: 0, end_index: 2, notes: 'rewritten' });
      expect(s).toMatchObject({ curation: 'Skip', start_index: 0, end_index: 2, notes: 'rewritten' });
      expect(stayed.size).toBe(0);
    });

    it('a Kill Range widened, and a note replaced or cleared, in the game are written', () => {
      const work = { start_index: 1, end_index: 2, notes: 'old' };
      for (const note of ['new', '']) expect(late(work, {}, { from: 1, to: 3, note }).s).toMatchObject({ start_index: 0, end_index: 2, notes: note });
    });

    it('a newer Review mark stays with its tick, and is told of', () => {
      const { s, stayed } = late({}, { curation: 'Keep', selected: true });
      expect(s).toMatchObject({ curation: 'Keep', selected: true });
      expect(stayed.size).toBe(1);
      expect(late({ curation: 'Keep' }, { curation: undefined }, { verdict: 'yes' }).s.selected).toBeUndefined();
      expect(late({}, { curation: 'Skip' }).stayed.size).toBe(0);
    });

    it('a second answer there takes the place of the first', () => {
      const { s, stayed, answer } = late({}, {});
      answer({ verdict: 'yes' });
      expect(s).toMatchObject({ curation: 'Keep', selected: true });
      expect(stayed.size).toBe(0);
    });

    it('a Kill Range changed on both sides stays as it is here', () => {
      const { s, stayed } = late({ start_index: 0, end_index: 1 }, { start_index: 1, end_index: 1 }, { from: 2, to: 3 });
      expect(s).toMatchObject({ start_index: 1, end_index: 1 });
      expect(stayed.size).toBe(1);
    });
  });

  it('of a highlight answered while Studio was closed: an empty note and every kill say nothing', () => {
    const s = streak({ notes: 'mine', start_index: 1, end_index: 1 });
    const d = demo('a.dem', [s]);
    const late = { demo: 'a.dem', key: streakUid('a.dem', s), verdict: 'yes', from: 1, to: 3, note: '' };
    const held = new Map();
    applyReviewAnswer([d], late);
    expect(s).toMatchObject({ curation: 'Keep', notes: 'mine', start_index: 1, end_index: 1 });
    applyReviewAnswer([d], { ...late, from: 2, note: 'the flick' }, { held });
    expect(s).toMatchObject({ notes: 'mine / the flick', start_index: 1, end_index: 2 });
    applyReviewAnswer([d], { ...late, from: 2, note: 'the last flick' }, { held });
    expect(s.notes).toBe('mine / the last flick');
  });
});

describe('what the game box shows for a highlight (#1601)', () => {
  const rows = (demos) => buildReviewQueue(demos, demos.map((d) => d.path), REVIEW_COVERS.ALL).highlights;

  it('names the player of a POV highlight too, not only an HLTV one', () => {
    const pov = demo('p.dem', [streak({ target_player: 'm00cat' })]);
    expect(rows([pov]).map((h) => h.player)).toEqual(['m00cat']);
  });

  it('falls back to the recorder of a POV demo for a highlight saved without a player', () => {
    const pov = { ...demo('p.dem', [streak()]), recorder_name: 'dyelife' };
    expect(rows([pov]).map((h) => h.player)).toEqual(['dyelife']);
    // An HLTV highlight never takes a recorder's name.
    const hltv = { path: 'h.dem', is_pov: false, local_player_index: null, recorder_name: 'dyelife', streaks: [streak()] };
    expect(rows([hltv]).map((h) => h.player)).toEqual(['']);
  });

  it("sends each kill's time in the recording, the times a Highlight Details card's duration uses", () => {
    const [row] = rows([demo('p.dem', [streak()])]);
    expect(row.kill_seconds).toEqual([10, 12, 15]);
    expect(row.kill_times).toEqual([40.5, 42.5, 45.5]);
  });

  it('sends no recording times unless every kill has one, so a bad kill cannot fail the queue', () => {
    const bad = [
      [[100, 10, 'K98'], [200]],
      [[100, 10, 'K98'], [200, 'x', 'K98']],
      [[100, 10, 'K98'], [200, null, 'K98']],
    ];
    bad.forEach((kills) => {
      const [row] = rows([demo('p.dem', [streak({ kills, viewdemo_times: [40.5, 42.5] })])]);
      expect(row.kill_seconds).toEqual([]);
      // What goes over IPC: no null for Rust's Vec<f64> to refuse.
      expect(JSON.stringify(row.kill_seconds)).toBe('[]');
    });
  });
});
