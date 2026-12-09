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

describe("a row", () => {
  it("names what set the current value, then what a batch sets, then the rest", () => {
    const html = rowHtml(rows[1]);
    const setBy = "10 (movie.cfg, line 1)";
    const batch = S.batchSets("555 (Initial Commands)");
    expect(html).toContain(setBy);
    expect(html).toContain(batch);
    expect(html).toContain("6 (config.cfg, line 3)");
    expect(html.indexOf(setBy)).toBeLessThan(html.indexOf(batch));
    // Neither is repeated under Also stated, and nothing is flagged.
    expect(html.split("555 (Initial Commands)")).toHaveLength(2);
    expect(html.split(setBy)).toHaveLength(2);
    expect(html).not.toContain(S.CHANGED_IN_GAME);
  });

  it("flags a value none of the sources set as changed in the game", () => {
    const html = rowHtml(rows[3]);
    expect(html).toContain(S.CHANGED_IN_GAME);
    // Set by gives no other reason beside it.
    for (const why of [S.NOT_STATED, S.ONLY_A_BATCH, S.HIDDEN_SOURCE]) {
      expect(html).not.toContain(why);
    }
  });

  it("says a config's value is a newly started game's, not a batch's", () => {
    const html = rowHtml(rows[3]);
    const stated = "100 (config.cfg, line 2)";
    expect(html).toContain(S.startSets(stated));
    expect(html).not.toContain(S.batchSets(stated));
    // Not repeated under Also stated.
    expect(html.split(stated)).toHaveLength(2);
  });

  it("says a setting only a batch states is at its default until then", () => {
    const initial = { value: "5", kind: "initial" };
    const html = rowHtml({ ...rows[0], stated: [initial], batchSets: initial });
    expect(html).toContain(S.ONLY_A_BATCH);
    expect(html).toContain(S.batchSets("5 (Initial Commands)"));
    expect(html).not.toContain(S.NOT_STATED);
    expect(html).not.toContain(S.CHANGED_IN_GAME);
  });

  it("never says a password your configs set is not in your configs", () => {
    const at = { value: "", kind: "config", file: "config.cfg", line: 6 };
    const live = { ...rows[2], stated: [at], applies: null, startSets: at };
    const html = rowHtml(live);
    expect(html).toContain(S.HIDDEN_SOURCE);
    expect(html).not.toContain(S.NOT_STATED);
    expect(html).toContain(S.startSetsHidden("config.cfg, line 6"));
    const initial = { value: "", kind: "initial" };
    expect(
      rowHtml({ ...live, stated: [initial], startSets: null, batchSets: initial }),
    ).toContain(S.batchSetsHidden("Initial Commands"));
    // Nobody states it: that is said.
    const unstated = { ...live, stated: [], startSets: null };
    expect(rowHtml(unstated)).not.toContain(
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
    const leaked = rowHtml({
      ...rows[2],
      value: "hunter2",
      stated: [{ value: "hunter2", kind: "initial" }],
      applies: { value: "hunter2", kind: "initial" },
      batchSets: { value: "hunter2", kind: "before", offsetSeconds: 1 },
      startSets: { value: "hunter2", kind: "config", file: "a.cfg", line: 1 },
    });
    expect(leaked).not.toContain("hunter2");
  });

  it("escapes what the game sent", () => {
    const html = rowHtml({ ...rows[0], name: "<b>x", value: "<script>" });
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<b>x");
  });
});
