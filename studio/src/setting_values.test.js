import { describe, it, expect, vi } from "vitest";

vi.mock("./ipc_bridge.js", () => ({
  settingValues: vi.fn(),
  scanGameConfigs: vi.fn(),
}));

import {
  visibleRows,
  sourceLabel,
  sourceNotes,
  rowHtml,
} from "./setting_values.js";
import { STRINGS } from "./strings.js";

const S = STRINGS.SETTING_VALUES;

const rows = [
  {
    name: "volume",
    value: "0.8",
    protected: false,
    stated: [],
    applies: null,
    batchSets: null,
    changedInGame: false,
  },
  {
    name: "hud_deathnotice_time",
    value: "10",
    protected: false,
    stated: [
      { value: "6", kind: "config", file: "config.cfg", line: 3 },
      { value: "10", kind: "config", file: "movie.cfg", line: 1 },
      { value: "555", kind: "initial" },
    ],
    applies: { value: "10", kind: "config", file: "movie.cfg", line: 1 },
    batchSets: { value: "555", kind: "initial" },
    changedInGame: false,
  },
  {
    name: "password",
    value: null,
    protected: true,
    stated: [{ value: "", kind: "config", file: "config.cfg", line: 9 }],
    applies: { value: "", kind: "config", file: "config.cfg", line: 9 },
    batchSets: null,
    changedInGame: false,
  },
  {
    name: "fps_max",
    value: "250",
    protected: false,
    stated: [{ value: "100", kind: "config", file: "config.cfg", line: 2 }],
    applies: null,
    batchSets: null,
    startSets: { value: "100", kind: "config", file: "config.cfg", line: 2 },
    changedInGame: true,
  },
];

describe("the filter", () => {
  it("keeps only stated settings when asked, and matches names in any case", () => {
    expect(
      visibleRows(rows, { onlyStated: true, search: "" }).map((r) => r.name),
    ).toEqual(["hud_deathnotice_time", "password", "fps_max"]);
    expect(visibleRows(rows, { onlyStated: false, search: "" })).toHaveLength(
      4,
    );
    expect(
      visibleRows(rows, { onlyStated: false, search: "VOL" }).map(
        (r) => r.name,
      ),
    ).toEqual(["volume"]);
    expect(visibleRows(null, { onlyStated: false })).toEqual([]);
  });
});

describe("where the values came from", () => {
  it("labels live, closed-game and running-but-not-asked views apart", () => {
    expect(sourceLabel({ live: true })).toBe(S.LIVE);
    expect(sourceLabel({ live: false, notLive: null })).toBe(S.FILES);
    expect(sourceLabel({ live: false, notLive: "busy" })).toBe(
      S.FILES_GAME_RUNNING,
    );
  });

  it("says why a running game wasn't asked, and what the values cover", () => {
    expect(
      sourceNotes({ live: false, notLive: "notListening", gameDirFound: true }),
    ).toEqual([S.NOT_LIVE.notListening, S.FILES_NOTE]);
    for (const why of ["noPath", "unknownInstall", "otherInstall", "busy"]) {
      expect(typeof S.NOT_LIVE[why]).toBe("string");
      expect(
        sourceNotes({ live: false, notLive: why, gameDirFound: true })[0],
      ).toBe(S.NOT_LIVE[why]);
    }
    expect(
      sourceNotes({
        live: false,
        notLive: "failed",
        error: "pipe broke",
        gameDirFound: false,
      }),
    ).toEqual([
      S.NOT_LIVE.failed("pipe broke"),
      S.NO_GAME_FOLDER,
      S.FILES_NOTE,
    ]);
    expect(sourceNotes({ live: true, gameDirFound: true })).toEqual([
      S.LIVE_NOTE,
    ]);
  });
});

/** A row's four cells' HTML. */
const cells = (html) =>
  [...html.matchAll(/<td[^>]*>(.*?)<\/td>/gs)].map((m) => m[1]);
/** A row's name and value cells' colour classes. */
const colours = (html) =>
  [...html.matchAll(/<td class="([^"]*)">/g)].map((m) => m[1]);

describe("a row", () => {
  it("keeps what set the current value apart from what a batch changes it to", () => {
    const html = rowHtml(rows[1], true);
    const setBy = "10 (movie.cfg, line 1)";
    const [, , setByCell, batchCell] = cells(html);
    expect(setByCell).toBe(setBy);
    expect(
      batchCell.startsWith(
        '<span class="setting-values-set">555 (Initial Commands)</span><div',
      ),
    ).toBe(true);
    expect(batchCell).toContain(S.alsoStated("6 (config.cfg, line 3)"));
    // Neither is repeated as also stated, and nothing is flagged.
    expect(html.split("555 (Initial Commands)")).toHaveLength(2);
    expect(html.split(setBy)).toHaveLength(2);
    expect(html).not.toContain(S.CHANGED_IN_GAME);
  });

  it("lists only the other stated values from files, unlabelled", () => {
    const [a, b, c] = ["1", "2", "3"].map((value, i) => ({
      value, kind: "config", file: "config.cfg", line: i + 1,
    }));
    const row = { ...rows[0], value: "3", stated: [a, b, c], applies: c };
    expect(cells(rowHtml(row, false))[3]).toBe(
      "1 (config.cfg, line 1)<br>2 (config.cfg, line 2)",
    );
  });

  it("colours a live row by what set its value, and no row from files", () => {
    const twice = (c) => [c, c];
    expect(colours(rowHtml(rows[1], true))).toEqual(twice("setting-values-set"));
    expect(colours(rowHtml(rows[3], true))).toEqual(
      twice("setting-values-changed"),
    );
    expect(colours(rowHtml(rows[0], true))).toEqual(twice("setting-values-dim"));
    for (const row of rows) expect(colours(rowHtml(row, false))).toEqual([]);
  });

  it("gives the batch cell no value when a batch changes nothing", () => {
    const at = { value: "1", kind: "config", file: "config.cfg", line: 1 };
    const row = { ...rows[0], stated: [at], applies: at };
    expect(cells(rowHtml(row, true))[3]).toBe("");
    // A batch command at the game's own value, or one that runs after the
    // highlight, is only listed.
    for (const also of [
      { value: "1", kind: "initial" },
      { value: "5", kind: "after", offsetSeconds: 1 },
    ]) {
      const cell = cells(rowHtml({ ...row, stated: [at, also] }, true))[3];
      expect(cell.startsWith('<div class="setting-values-small">')).toBe(true);
      expect(cell).toContain(`${also.value} (`);
    }
  });

  it("flags a value none of the sources set as changed in the game", () => {
    const html = rowHtml(rows[3], true);
    expect(cells(html)[1]).not.toContain(S.CHANGED_IN_GAME);
    expect(html.replaceAll("&#39;", "'")).toContain(S.CHANGED_IN_GAME);
    // Set by gives no other reason beside it.
    for (const why of [S.NOT_STATED, S.ONLY_A_BATCH, S.HIDDEN_SOURCE]) {
      expect(html).not.toContain(why);
    }
  });

  it("says a config's value is a newly started game's, not a batch's", () => {
    const html = rowHtml(rows[3], true);
    const stated = "100 (config.cfg, line 2)";
    // In small text, with no batch value before it.
    expect(cells(html)[3]).toBe(
      `<div class="setting-values-small">${S.startSets(stated)}</div>`,
    );
    // Not repeated as also stated.
    expect(html.split(stated)).toHaveLength(2);
  });

  it("says a setting only a batch states is at its default until then", () => {
    const initial = { value: "5", kind: "initial" };
    const html = rowHtml({ ...rows[0], stated: [initial], batchSets: initial }, true);
    expect(cells(html)[2]).toContain(S.ONLY_A_BATCH);
    expect(cells(html)[3]).toBe(
      '<span class="setting-values-set">5 (Initial Commands)</span>',
    );
    // At its default now, so grey; only the batch's value is blue.
    expect(colours(html)).toEqual(["setting-values-dim", "setting-values-dim"]);
    expect(html).not.toContain(S.NOT_STATED);
    expect(html).not.toContain(S.CHANGED_IN_GAME);
  });

  it("never says a password your configs set is not in your configs", () => {
    const at = { value: "", kind: "config", file: "config.cfg", line: 6 };
    const live = { ...rows[2], stated: [at], applies: null, startSets: at };
    const html = rowHtml(live, true);
    expect(html).toContain(S.HIDDEN_SOURCE);
    expect(html).not.toContain(S.NOT_STATED);
    expect(html).toContain(S.startSetsHidden("config.cfg, line 6"));
    const initial = { value: "", kind: "initial" };
    const inBatch = { ...live, stated: [initial], startSets: null, batchSets: initial };
    expect(cells(rowHtml(inBatch, true))[3]).toBe(
      '<span class="setting-values-set">Set by Initial Commands</span>',
    );
    // Its source isn't known, so no colour claims one.
    expect(colours(html)).toEqual([]);
    // Nobody states it: that is said.
    const unstated = { ...live, stated: [], startSets: null };
    expect(rowHtml(unstated, true)).not.toContain(
      S.HIDDEN_SOURCE,
    );
  });

  it("draws a value with a double quote and an ampersand in one row", () => {
    const html = rowHtml({ ...rows[0], value: 'a"b&c' });
    expect(html).toContain("<td><code>a&quot;b&amp;c</code></td>");
    expect(html.split("<tr>")).toHaveLength(2);
    expect(html.split("<td>")).toHaveLength(5);
    expect(html).not.toContain('a"b&c');
  });

  it("names DoD Studio's in-game settings as a source", () => {
    const html = rowHtml({
      ...rows[0],
      stated: [{ value: "1", kind: "studioSettings", line: 4 }],
      applies: { value: "1", kind: "studioSettings", line: 4 },
    });
    expect(html).toContain("1 (DoD Studio's in-game settings, line 4)");
  });

  it("says a setting nobody states keeps its default", () => {
    expect(rowHtml(rows[0])).toContain(S.NOT_STATED);
  });

  it("never shows a password's value, only where it is set", () => {
    const html = rowHtml(rows[2]);
    expect(html).toContain(S.PROTECTED_VALUE);
    expect(html).toContain("config.cfg, line 9");
    // No "value (source)" pair: an empty value would read " (config.cfg...".
    expect(html).not.toContain(" (config.cfg, line 9)");
    // Even a value that slipped through is not drawn.
    const leaking = {
      ...rows[2],
      value: "hunter2",
      stated: [
        { value: "hunter2", kind: "initial" },
        { value: "hunter2", kind: "config", file: "b.cfg", line: 2 },
      ],
      applies: { value: "hunter2", kind: "initial" },
      batchSets: { value: "hunter2", kind: "before", offsetSeconds: 1 },
      startSets: { value: "hunter2", kind: "config", file: "a.cfg", line: 1 },
    };
    for (const live of [true, false]) {
      expect(rowHtml(leaking, live)).not.toContain("hunter2");
    }
  });

  it("escapes what the game sent", () => {
    const html = rowHtml({ ...rows[0], name: "<b>x", value: "<script>" });
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<b>x");
  });
});
