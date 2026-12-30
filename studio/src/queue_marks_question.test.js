import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
import { MARKS, createMarksQuestion } from './queue_marks_question.js';

const kills = [[9000, 90, 'K98'], [9300, 93, 'BAR']];
const hl = (extra) => ({ player_index: 3, target_player: 'm00cat', steam_id: '76561197972576011', kills, ...extra });
const PIECE = 'C:/demos/two_split1_armory.dem';
const written = [{ path: PIECE, index: 0 }, { path: 'C:/demos/two_split2_anzio.dem', index: 1 }];
const log = vi.fn();

/** The question for an original with highlight `old` and a queued piece with `own`, answered `answer`. */
async function ask(old, own, answer) {
  const original = { path: 'C:/demos/two.dem', tickrate: 100, streaks: [hl(old)] };
  const demos = [original, { path: PIECE, tickrate: 100, streaks: [hl(own)] }];
  const confirm = vi.fn(async () => answer);
  const question = createMarksQuestion(written, { confirm, log });
  const look = () => (demos.length < 2 ? null : { original, queued: [PIECE], rows: [demos[1], { path: written[1].path }] });
  const before = JSON.stringify(demos);
  const goAhead = await question.beforeSwap(look);
  expect(JSON.stringify(demos)).toBe(before); // asking changes no highlight
  return { question, goAhead, confirm, demos, look };
}

beforeEach(() => vi.clearAllMocks());

describe('createMarksQuestion (#1735)', () => {
  it('asks once, naming both demos and what each has on the highlight that differs', async () => {
    const { question, goAhead, confirm } = await ask({ curation: 'Skip' }, { curation: 'Keep' }, 'original');
    expect([goAhead, question.answer]).toEqual([true, MARKS.ORIGINAL]);
    expect(confirm).toHaveBeenCalledTimes(1);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe('two_split1_armory.dem was already in the queue and takes the place of two.dem. 1 highlight has a different mark, Kill Range, clip name, status or tick on each. Which do you want to use?');
    expect(options.choices.map((c) => c.id)).toEqual([MARKS.QUEUED, MARKS.ORIGINAL]);
    expect(options.choices.map((c) => c.label)).toEqual(["Use two_split1_armory.dem's", "Use two.dem's"]);
    expect(options.details).toHaveLength(1);
    expect(options.details[0].primary).toContain('m00cat');
    expect(options.details[0].secondary).toEqual(['two_split1_armory.dem: Review: Keep', 'two.dem: Review: Skip']);
    expect(log).toHaveBeenCalledWith("[queue] two_split1_armory.dem, in the queue already, and two.dem differ on 1 highlight; chose two.dem's");
  });

  it('asks nothing when the two fit together: notes to join, or marks only one has', async () => {
    const { question, goAhead, confirm } = await ask({ curation: 'Keep', notes: 'a' }, { notes: 'b', clipName: 'ace' }, 'original');
    expect([goAhead, question.answer]).toEqual([true, MARKS.QUEUED]);
    expect(confirm).not.toHaveBeenCalled();
  });

  it("asks nothing when only the status differs and the queued demo's was captured or rendered", async () => {
    for (const [old, own] of [
      [{ status: 'Pending', statusByHand: true }, { status: 'Rendered' }],
      [{ status: 'Captured' }, { status: 'Rendered' }],
      [{ status: 'Rendered', statusByHand: true }, { status: 'Captured' }],
    ]) {
      const { question, goAhead, confirm } = await ask(old, own, 'original');
      expect([goAhead, question.answer]).toEqual([true, MARKS.QUEUED]);
      expect(confirm).not.toHaveBeenCalled();
    }
  });

  it('still asks when a mark differs beside such a status, or both statuses were set by hand', async () => {
    const mark = await ask({ status: 'Captured', curation: 'Skip' }, { status: 'Rendered', curation: 'Keep' }, 'queued');
    expect(mark.confirm).toHaveBeenCalledTimes(1);
    const byHand = await ask({ status: 'Pending', statusByHand: true }, { status: 'Rendered', statusByHand: true }, 'queued');
    expect(byHand.confirm).toHaveBeenCalledTimes(1);
  });

  it('names a status set back to None by hand, so no line is empty', async () => {
    const { confirm } = await ask({ status: 'None', statusByHand: true }, { status: 'Pending', statusByHand: true }, 'queued');
    expect(confirm.mock.calls[0][1].details[0].secondary).toEqual(['two_split1_armory.dem: Status: Pending', 'two.dem: Status: None']);
  });

  it('keeps the original in place on Cancel', async () => {
    const { question, goAhead } = await ask({ curation: 'Skip' }, { curation: 'Keep' }, false);
    expect([goAhead, question.answer]).toEqual([false, MARKS.CANCEL]);
  });

  it("names the folders when the queued copy has the original's own name (#2444)", async () => {
    const original = { path: 'C:/demos/two.dem', tickrate: 100, streaks: [hl({ curation: 'Skip' })] };
    const copy = { path: 'D:/usb/two.dem', tickrate: 100, streaks: [hl({ curation: 'Keep' })] };
    const confirm = vi.fn(async () => 'queued');
    const question = createMarksQuestion([written[0]], { confirm, log });
    await question.beforeSwap(() => ({ original, queued: [copy.path], rows: [copy] }));
    const [message, options] = confirm.mock.calls[0];
    expect(message).toContain('two.dem (D:/usb) was already in the queue and takes the place of two.dem (C:/demos). ');
    expect(options.choices.map((c) => c.label)).toEqual(["Use two.dem (D:/usb)'s", "Use two.dem (C:/demos)'s"]);
    expect(options.details[0].secondary).toEqual(['two.dem (D:/usb): Review: Keep', 'two.dem (C:/demos): Review: Skip']);
  });

  it('goes ahead at once after an answer, and asks again only about another list', async () => {
    const { question, confirm, demos, look } = await ask({ curation: 'Skip' }, { curation: 'Keep' }, 'original');
    expect(question.beforeSwap(look)).toBe(true);
    demos[1].streaks[0].clipName = 'ace';
    demos[0].streaks[0].clipName = 'mine';
    expect(await question.beforeSwap(look)).toBe(true);
    expect(confirm).toHaveBeenCalledTimes(2);
    expect(question.beforeSwap(look)).toBe(true);
    // Nothing differs any more: the answer to what did doesn't count.
    demos[1].streaks[0] = hl({});
    expect(question.beforeSwap(look)).toBe(true);
    expect(question.answer).toBe(MARKS.QUEUED);
    expect(confirm).toHaveBeenCalledTimes(2);
  });

  it('is not opened with a list that changed while it waited its turn', async () => {
    const { confirm, demos } = await ask({ curation: 'Skip' }, { curation: 'Keep' }, 'queued');
    const { stillWanted } = confirm.mock.calls[0][2];
    expect(stillWanted()).toBe(true);
    demos[1].streaks[0].curation = 'Maybe';
    expect(stillWanted()).toBe(false);
  });

  it('is dropped, leaving the rest to the swap, once one of the rows left the queue', async () => {
    const { question, goAhead, confirm, demos } = await ask({ curation: 'Skip' }, { curation: 'Keep' }, null);
    expect([goAhead, question.answer]).toEqual([true, MARKS.QUEUED]);
    const { stillWanted } = confirm.mock.calls[0][2];
    expect(stillWanted()).toBe(true);
    demos.pop();
    expect(stillWanted()).toBe(false);
  });
});
