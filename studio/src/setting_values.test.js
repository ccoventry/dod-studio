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
  legendHtml,
} from "./setting_values.js";
import { STRINGS } from "./strings.js";

const S = STRINGS.SETTING_VALUES;

/** The views rows are drawn for, live and from files. */
const LIVE = { live: true, defaultsOf: "preAnniversary" };
const FILES = { live: false, defaultsOf: "preAnniversary" };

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
  it("keeps every setting unless asked, and matches names in any case", () => {
    const names = (filter) => visibleRows(rows, filter).map((r) => r.name);
    expect(names({ onlyChanged: false, search: "" })).toHaveLength(4);
    expect(names({ onlyChanged: false, search: "VOL" })).toEqual(["volume"]);
    expect(visibleRows(null, { onlyChanged: false })).toEqual([]);
  });

  it("keeps only settings changed from their default when asked", () => {
    const def = { value: "1", otherBuild: null };
    const at = { value: "1", kind: "config", file: "config.cfg", line: 1 };
    const row = (name, over) => ({ ...rows[0], name, ...over });
    const all = [
      row("changed", { default: def, differsFromDefault: true }),
      row("at_default", { default: def, differsFromDefault: false }),
      row("stated_at_default", { default: def, stated: [at] }),
      // No default to compare with: kept only when something sets it.
      row("unknown", { default: null }),
      row("unknown_stated", { default: null, stated: [at] }),
      row("hidden_stated", { protected: true, value: null, stated: [at] }),
    ];
    expect(
      visibleRows(all, { onlyChanged: true, search: "" }).map((r) => r.name),
    ).toEqual(["changed", "unknown_stated", "hidden_stated"]);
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
    ).toEqual([S.NOT_LIVE.notListening, S.FILES_NOTE, S.DEFAULTS_UNKNOWN]);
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
      S.DEFAULTS_UNKNOWN,
    ]);
  });

  it("names the version of the game the defaults are of", () => {
    for (const [build, name] of [
      ["preAnniversary", "pre-Anniversary"],
      ["anniversary", "25th Anniversary"],
    ]) {
      const notes = sourceNotes({ live: true, gameDirFound: true, defaultsOf: build });
      expect(notes.at(-1)).toContain(name);
    }
  });

  it("says why the ds_ settings have no default, when the list has one", () => {
    const view = {
      live: true,
      gameDirFound: true,
      defaultsOf: "preAnniversary",
      rows: [{ name: "ds_spec_match_pov" }],
    };
    const notes = (over) => sourceNotes({ ...view, ...over });
    const why = S.STUDIO_DEFAULTS_UNKNOWN;
    expect(notes({ studioDefaultsKnown: false }).at(-1)).toBe(why);
    expect(notes({ studioDefaultsKnown: true })).not.toContain(why);
    expect(
      notes({ studioDefaultsKnown: false, rows: [{ name: "volume" }] }),
    ).not.toContain(why);
  });

  it("says what else is blue than the user's own changes", () => {
    expect(S.LEGEND_NOT_DEFAULT_TITLE).toContain("geforce.cfg");
    expect(legendHtml(LIVE).replaceAll("&#39;", "'")).toContain(
      `title="${S.LEGEND_NOT_DEFAULT_TITLE}"`,
    );
  });

  it("explains only the marks the view can have", () => {
    const live = legendHtml(LIVE);
    for (const text of [S.LEGEND_NOT_DEFAULT, S.LEGEND_CHANGED, S.LEGEND_OTHER_BUILD]) {
      expect(live).toContain(text);
    }
    expect(legendHtml(FILES)).not.toContain(S.LEGEND_CHANGED);
    expect(legendHtml({ live: true, defaultsOf: null })).not.toContain(
      S.LEGEND_OTHER_BUILD,
    );
  });
});

/** A row's five cells' HTML. */
const cells = (html) =>
  [...html.matchAll(/<td[^>]*>(.*?)<\/td>/gs)].map((m) => m[1]);
const BLUE = "setting-values-not-default";

describe("a row", () => {
  it("keeps what set the current value apart from what a batch changes it to", () => {
    const html = rowHtml(rows[1], LIVE);
    const setBy = "10 (movie.cfg, line 1)";
    const [, , , setByCell, batchCell] = cells(html);
    expect(setByCell).toBe(setBy);
    expect(batchCell.startsWith("555 (Initial Commands)<div")).toBe(true);
    expect(batchCell).toContain(S.alsoStated("6 (config.cfg, line 3)"));
    // Neither is repeated as also stated, and nothing is flagged.
    expect(html.split("555 (Initial Commands)")).toHaveLength(2);
    expect(html.split(setBy)).toHaveLength(2);
    expect(html).not.toContain(S.CHANGED_IN_GAME);
  });

  it("colours the name and the value only when the value isn't the default", () => {
    const def = { value: "0.7", otherBuild: null };
    for (const view of [LIVE, FILES]) {
      const changed = rowHtml({ ...rows[0], default: def, differsFromDefault: true }, view);
      expect(changed.split(BLUE)).toHaveLength(3);
      expect(cells(changed)[2]).toBe("<code>0.7</code>");
      const same = rowHtml({ ...rows[0], default: def, differsFromDefault: false }, view);
      expect(same).not.toContain(BLUE);
    }
  });

  it("says a default isn't known, or isn't shown for a hidden value, and colours neither", () => {
    const unknown = rowHtml({ ...rows[0], default: null, differsFromDefault: false }, LIVE);
    expect(cells(unknown)[2]).toContain(S.DEFAULT_NOT_KNOWN);
    expect(unknown).not.toContain(BLUE);
    const hidden = rowHtml({ ...rows[2], default: null, differsFromDefault: false }, LIVE);
    expect(cells(hidden)[2]).toContain(S.DEFAULT_HIDDEN);
    expect(hidden).not.toContain(BLUE);
  });

  it("says a setting isn't in this version of the game", () => {
    const row = { ...rows[0], default: null, onlyInOtherBuild: true };
    expect(cells(rowHtml(row, FILES))[2]).toContain(S.DEFAULT_OTHER_VERSION);
    expect(rowHtml(row, FILES)).not.toContain(S.DEFAULT_NOT_KNOWN);
  });

  it("says the game replaces what a config sets, beside the config", () => {
    const at = { value: "0.7", kind: "config", file: "config.cfg", line: 1 };
    const row = { ...rows[0], stated: [at], applies: at, setByGame: true };
    const setBy = cells(rowHtml(row, FILES))[3];
    expect(setBy).toContain("0.7 (config.cfg, line 1)");
    expect(setBy).toContain(S.SET_BY_GAME);
  });

  it("marks a default the other version has another of, with both in the tooltip", () => {
    const tooltip = 'title="pre-Anniversary: 2.5\n25th Anniversary: 2.2"';
    const pre = { ...rows[0], default: { value: "2.5", otherBuild: "2.2" } };
    const post = { ...rows[0], default: { value: "2.2", otherBuild: "2.5" } };
    const inPre = cells(rowHtml(pre, LIVE))[2];
    expect(inPre).toContain("<code>2.5</code> *");
    expect(inPre).toContain(tooltip);
    const inPost = cells(rowHtml(post, { live: true, defaultsOf: "anniversary" }))[2];
    expect(inPost).toContain("<code>2.2</code> *");
    expect(inPost).toContain(tooltip);
    const alike = { ...rows[0], default: { value: "", otherBuild: null } };
    expect(cells(rowHtml(alike, LIVE))[2]).toBe(`<code>${S.DEFAULT_EMPTY}</code>`);
  });

  it("says whether a value nobody states is the default, once that is known", () => {
    const def = { value: "0.8", otherBuild: null };
    const setBy = (over) => cells(rowHtml({ ...rows[0], ...over }, LIVE))[3].replaceAll("&#39;", "'");
    expect(setBy({ default: def, differsFromDefault: false })).toContain(`>${S.AT_DEFAULT}<`);
    expect(setBy({ default: def, differsFromDefault: true })).toContain(S.NOT_AT_DEFAULT);
    expect(setBy({ default: null })).toContain(S.NOT_STATED);
  });

  it("lists only the other stated values from files, unlabelled", () => {
    const [a, b, c] = ["1", "2", "3"].map((value, i) => ({
      value, kind: "config", file: "config.cfg", line: i + 1,
    }));
    const row = { ...rows[0], value: "3", stated: [a, b, c], applies: c };
    expect(cells(rowHtml(row, FILES))[4]).toBe(
      "1 (config.cfg, line 1)<br>2 (config.cfg, line 2)",
    );
  });

  it("gives the batch cell no value when a batch changes nothing", () => {
    const at = { value: "1", kind: "config", file: "config.cfg", line: 1 };
    const row = { ...rows[0], stated: [at], applies: at };
    expect(cells(rowHtml(row, LIVE))[4]).toBe("");
    // A batch command at the game's own value, or one that runs after the
    // highlight, is only listed.
    for (const also of [
      { value: "1", kind: "initial" },
      { value: "5", kind: "after", offsetSeconds: 1 },
    ]) {
      const cell = cells(rowHtml({ ...row, stated: [at, also] }, LIVE))[4];
      expect(cell.startsWith('<div class="setting-values-small">')).toBe(true);
      expect(cell).toContain(`${also.value} (`);
    }
  });

  it("flags a value none of the sources set as changed in the game", () => {
    const html = rowHtml(rows[3], LIVE);
    expect(cells(html)[1]).not.toContain(S.CHANGED_IN_GAME);
    expect(html.replaceAll("&#39;", "'")).toContain(S.CHANGED_IN_GAME);
    // Set by gives no other reason beside it.
    for (const why of [S.NOT_STATED, S.ONLY_A_BATCH, S.HIDDEN_SOURCE]) {
      expect(html).not.toContain(why);
    }
  });

  it("says a config's value is a newly started game's, not a batch's", () => {
    const html = rowHtml(rows[3], LIVE);
    const stated = "100 (config.cfg, line 2)";
    // In small text, with no batch value before it.
    expect(cells(html)[4]).toBe(
      `<div class="setting-values-small">${S.startSets(stated)}</div>`,
    );
    // Not repeated as also stated.
    expect(html.split(stated)).toHaveLength(2);
  });

  it("says a setting only a batch states is at its default until then", () => {
    const initial = { value: "5", kind: "initial" };
    const html = rowHtml({ ...rows[0], stated: [initial], batchSets: initial }, LIVE);
    expect(cells(html)[3]).toContain(S.ONLY_A_BATCH);
    expect(cells(html)[4]).toBe("5 (Initial Commands)");
    expect(html).not.toContain(S.NOT_STATED);
    expect(html).not.toContain(S.CHANGED_IN_GAME);
  });

  it("never says a password your configs set is not in your configs", () => {
    const at = { value: "", kind: "config", file: "config.cfg", line: 6 };
    const live = { ...rows[2], stated: [at], applies: null, startSets: at };
    const html = rowHtml(live, LIVE);
    expect(html).toContain(S.HIDDEN_SOURCE);
    expect(html).not.toContain(S.NOT_STATED);
    expect(html).toContain(S.startSetsHidden("config.cfg, line 6"));
    const initial = { value: "", kind: "initial" };
    const inBatch = { ...live, stated: [initial], startSets: null, batchSets: initial };
    expect(cells(rowHtml(inBatch, LIVE))[4]).toBe("Set by Initial Commands");
    // Nobody states it: that is said.
    const unstated = { ...live, stated: [], startSets: null };
    expect(rowHtml(unstated, LIVE)).not.toContain(
      S.HIDDEN_SOURCE,
    );
  });

  it("draws a value with a double quote and an ampersand in one row", () => {
    const html = rowHtml({ ...rows[0], value: 'a"b&c' });
    expect(html).toContain("<td><code>a&quot;b&amp;c</code></td>");
    expect(html.split("<tr>")).toHaveLength(2);
    expect(html.split("<td>")).toHaveLength(6);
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
    for (const view of [LIVE, FILES]) {
      expect(rowHtml(leaking, view)).not.toContain("hunter2");
    }
  });

  it("escapes what the game sent", () => {
    const html = rowHtml({ ...rows[0], name: "<b>x", value: "<script>" });
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<b>x");
  });
});
