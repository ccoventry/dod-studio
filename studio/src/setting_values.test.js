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
    changedSinceConfigs: false,
  },
  {
    name: "hud_deathnotice_time",
    value: "10",
    protected: false,
    stated: [
      { value: "6", kind: "config", file: "config.cfg", line: 3 },
      { value: "555", kind: "initial" },
    ],
    applies: { value: "555", kind: "initial" },
    changedSinceConfigs: true,
  },
  {
    name: "password",
    value: null,
    protected: true,
    stated: [],
    applies: null,
    changedSinceConfigs: false,
  },
];

describe("the filter", () => {
  it("keeps only stated settings when asked, and matches names in any case", () => {
    expect(
      visibleRows(rows, { onlyStated: true, search: "" }).map((r) => r.name),
    ).toEqual(["hud_deathnotice_time"]);
    expect(visibleRows(rows, { onlyStated: false, search: "" })).toHaveLength(
      3,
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
  it("names the source that applies, lists the others, and flags a value changed in game", () => {
    const html = rowHtml(rows[1]);
    expect(html).toContain("555 (Initial Commands)");
    expect(html).toContain("6 (config.cfg, line 3)");
    expect(html).toContain(S.CHANGED_SINCE_CONFIGS);
    // The applying value is not repeated under Also stated.
    expect(html.split("555 (Initial Commands)")).toHaveLength(2);
  });

  it("says a setting nobody states keeps its default", () => {
    expect(rowHtml(rows[0])).toContain(S.NOT_STATED);
  });

  it("never shows a password's value", () => {
    expect(rowHtml(rows[2])).toContain(S.PROTECTED_VALUE);
  });

  it("escapes what the game sent", () => {
    const html = rowHtml({ ...rows[0], name: "<b>x", value: "<script>" });
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<b>x");
  });
});
