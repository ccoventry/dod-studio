// setting_values.js
// The setting values view (#478): Capture > Commands' Show Setting Values
// button lists every setting, its value and where the value comes from. Live
// from the game while one DoD Studio started is open (every cvar, defaults
// included), else from the config files and Studio's own lists
// (native/src/game_config/values_view.rs).
//
// READ-ONLY. Nothing here changes a config file or a setting in the game.

import { settingValues } from "./ipc_bridge.js";
import { STRINGS } from "./strings.js";
import { escapeHtml } from "./html.js";
import { describeSource } from "./cfg_warnings.js";

/** The rows a filter leaves: only stated ones when `onlyStated`, and only
 *  names containing `search` (any case). */
export function visibleRows(rows, { onlyStated, search }) {
  const needle = (search || "").trim().toLowerCase();
  return (rows || []).filter(
    (r) =>
      (!onlyStated || (r.stated?.length ?? 0) > 0) &&
      (!needle || r.name.toLowerCase().includes(needle)),
  );
}

/** The heading line: where the values came from. */
export function sourceLabel(view) {
  if (view.live) return STRINGS.SETTING_VALUES.LIVE;
  return view.notLive
    ? STRINGS.SETTING_VALUES.FILES_GAME_RUNNING
    : STRINGS.SETTING_VALUES.FILES;
}

/** The lines under the heading: why a running game wasn't asked, and what
 *  the values cover. */
export function sourceNotes(view) {
  const S = STRINGS.SETTING_VALUES;
  const notes = [];
  if (!view.live && view.notLive) {
    const why = S.NOT_LIVE[view.notLive];
    notes.push(typeof why === "function" ? why(view.error || "") : why);
  }
  if (!view.gameDirFound) notes.push(S.NO_GAME_FOLDER);
  notes.push(view.live ? S.LIVE_NOTE : S.FILES_NOTE);
  return notes;
}

function valueCell(row) {
  const S = STRINGS.SETTING_VALUES;
  if (row.protected) return `<em>${escapeHtml(S.PROTECTED_VALUE)}</em>`;
  return `<code>${escapeHtml(row.value ?? "")}</code>`;
}

/** A stated value and where: only where, for a password or protected
 *  setting, whose value is never shown. */
function stated(v, row) {
  const where = describeSource(v, row.name);
  return row.protected ? where : STRINGS.CFG.stated(v.value, where);
}

/** Set by, for a row with no source for its value. */
function noSource(row) {
  const S = STRINGS.SETTING_VALUES;
  // Set at start-up, and now at no stated value.
  if (row.changedInGame) {
    return `<span class="setting-values-changed">${escapeHtml(S.CHANGED_IN_GAME)}</span>`;
  }
  let why = S.NOT_STATED;
  // A hidden value can't be matched to the sources that state it; any other
  // is stated only by a batch's commands, which haven't set it.
  if (row.stated?.length) {
    why = row.protected ? S.HIDDEN_SOURCE : S.ONLY_A_BATCH;
  }
  return `<span class="setting-values-dim">${escapeHtml(why)}</span>`;
}

function smallLine(text) {
  return `<div class="setting-values-small">${escapeHtml(text)}</div>`;
}

/**
 * The last cell. Live: what a capture batch changes the value to, then, in
 * small text, what a newly started game sets and the other stated values.
 * From files: the other stated values.
 */
function otherCell(row, live) {
  const S = STRINGS.SETTING_VALUES;
  // Every stated value but those shown elsewhere in the row, in the order
  // they run.
  const others = (row.stated || [])
    .filter(
      (v) =>
        ![row.applies, row.batchSets, row.startSets].some((s) =>
          sameStated(v, s),
        ),
    )
    .map((v) => stated(v, row));
  if (!live) return others.map(escapeHtml).join("<br>");
  let batch = "";
  if (row.batchSets) {
    const text = stated(row.batchSets, row);
    const shown = row.protected ? S.batchSetsHidden(text) : text;
    batch = `<span class="setting-values-set">${escapeHtml(shown)}</span>`;
  }
  const startText = row.protected ? S.startSetsHidden : S.startSets;
  const start = row.startSets
    ? smallLine(startText(stated(row.startSets, row)))
    : "";
  return batch + start + others.map((o) => smallLine(S.alsoStated(o))).join("");
}

/**
 * The colour of a live row's name and value: set by a config or list, changed
 * in the game, or neither. None for a hidden value stated somewhere, whose
 * source isn't known, nor from files, where every row is set.
 */
function rowColour(row, live) {
  if (!live) return "";
  if (row.applies) return "setting-values-set";
  if (row.changedInGame) return "setting-values-changed";
  if (row.protected && row.stated?.length) return "";
  return "setting-values-dim";
}

/** One table row's HTML. `live`: the values are the running game's. */
export function rowHtml(row, live) {
  const colour = rowColour(row, live);
  const td = colour ? `<td class="${colour}">` : "<td>";
  const setBy = row.applies
    ? escapeHtml(stated(row.applies, row))
    : noSource(row);
  return `<tr>${td}<code>${escapeHtml(row.name)}</code></td>${td}${valueCell(row)}</td><td>${setBy}</td><td>${otherCell(row, live)}</td></tr>`;
}

function sameStated(a, b) {
  return (
    !!a &&
    !!b &&
    a.kind === b.kind &&
    a.value === b.value &&
    (a.file ?? null) === (b.file ?? null) &&
    (a.line ?? null) === (b.line ?? null) &&
    (a.offsetSeconds ?? null) === (b.offsetSeconds ?? null)
  );
}

/**
 * Wires the button and its window. `getRequest` returns what the config
 * checks weigh (capture_pane.js's `configCheckRequest`).
 */
export function createSettingValues({ getRequest }) {
  const S = STRINGS.SETTING_VALUES;
  const button = document.querySelector("#setting-values-btn");
  const modal = document.querySelector("#setting-values-modal");
  if (!button || !modal) return { open: async () => {} };
  const status = modal.querySelector(".setting-values-source");
  const notes = modal.querySelector(".setting-values-notes");
  const body = modal.querySelector(".setting-values-body");
  const count = modal.querySelector(".setting-values-count");
  const extra = modal.querySelector(".setting-values-not-settings");
  const onlyStated = modal.querySelector("#setting-values-only-stated");
  const valueHead = modal.querySelector(".setting-values-col-value");
  const otherHead = modal.querySelector(".setting-values-col-other");
  const search = modal.querySelector("#setting-values-search");
  const refresh = modal.querySelector("#setting-values-refresh");
  const close = modal.querySelector("#setting-values-close");

  let view = null;
  let loading = false;

  function draw() {
    if (!view) return;
    const rows = visibleRows(view.rows, {
      onlyStated: onlyStated.checked,
      search: search.value,
    });
    body.innerHTML = rows.map((r) => rowHtml(r, view.live)).join("");
    count.textContent = S.shown(rows.length, view.rows.length);
    const missing = view.notSettings || [];
    extra.hidden = missing.length === 0;
    extra.textContent = missing.length ? S.notSettings(missing) : "";
  }

  function setLoading(on) {
    loading = on;
    button.disabled = on;
    refresh.disabled = on;
    if (on) {
      status.textContent = S.LOADING;
      status.classList.remove("setting-values-live");
      notes.innerHTML = "";
      body.innerHTML = "";
      count.textContent = "";
      extra.hidden = true;
    }
  }

  async function load() {
    if (loading) return;
    setLoading(true);
    const request = getRequest();
    try {
      view = await settingValues(
        request.gamePath,
        request.initCommands,
        request.customCommands,
        request.context,
      );
      status.textContent = sourceLabel(view);
      status.classList.toggle("setting-values-live", !!view.live);
      // The files view lists only stated settings, so the filter would do
      // nothing there.
      onlyStated.closest("label").hidden = !view.live;
      valueHead.textContent = view.live ? S.COLUMN_VALUE_LIVE : S.COLUMN_VALUE;
      otherHead.textContent = view.live ? S.COLUMN_BATCH : S.COLUMN_ALSO;
      notes.innerHTML = sourceNotes(view)
        .map((n) => `<div>${escapeHtml(n)}</div>`)
        .join("");
      draw();
    } catch (err) {
      view = null;
      status.textContent = S.failed(err);
    } finally {
      setLoading(false);
    }
  }

  async function open() {
    modal.style.display = "flex";
    await load();
  }

  button.addEventListener("click", () => {
    open();
  });
  refresh.addEventListener("click", () => {
    load();
  });
  close.addEventListener("click", () => {
    modal.style.display = "none";
  });
  onlyStated.addEventListener("change", draw);
  search.addEventListener("input", draw);
  return { open };
}
