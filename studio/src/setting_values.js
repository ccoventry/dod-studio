// setting_values.js
// The setting values view (#478): Capture > Commands' Show Setting Values
// button lists every setting, its value, its default (#1980) and where the
// value comes from. Live
// from the game while one DoD Studio started is open (every cvar, defaults
// included), else from the config files and Studio's own lists
// (native/src/game_config/values_view.rs).
//
// READ-ONLY. Nothing here changes a config file or a setting in the game.

import { settingValues } from "./ipc_bridge.js";
import { STRINGS } from "./strings.js";
import { placesNow } from "./place_names.js";
import { escapeHtml } from "./html.js";
import { describeSource } from "./cfg_warnings.js";

/** Whether a row stays under "only changed": its value isn't its default, or
 *  can't be compared with one and a config or list sets it. */
function mayBeChanged(row) {
  return row.default ? row.differsFromDefault : (row.stated?.length ?? 0) > 0;
}

/** The rows a filter leaves: only changed ones ([`mayBeChanged`]) when
 *  `onlyChanged`, and only names containing `search` (any case). */
export function visibleRows(rows, { onlyChanged, search }) {
  const needle = (search || "").trim().toLowerCase();
  return (rows || []).filter(
    (r) =>
      (!onlyChanged || mayBeChanged(r)) &&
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

/** The lines under the heading: why a running game wasn't asked, what the
 *  values cover, and which version of the game the defaults are of, and why the
 *  `ds_` settings have none. */
export function sourceNotes(view) {
  const S = STRINGS.SETTING_VALUES;
  const notes = [];
  if (!view.live && view.notLive) {
    const why = S.NOT_LIVE[view.notLive];
    notes.push(typeof why === "function" ? why(view.error || "") : placesNow(why));
  }
  if (!view.gameDirFound) notes.push(placesNow(S.NO_GAME_FOLDER));
  notes.push(view.live ? S.LIVE_NOTE : S.FILES_NOTE);
  if (view.defaultsOf) notes.push(S.defaultsOf(S.BUILD[view.defaultsOf]));
  // With no game folder there is no version to know; that line says why.
  else if (view.gameDirFound) notes.push(S.DEFAULTS_UNKNOWN);
  const hasStudioRow = (view.rows || []).some((r) => r.name.startsWith("ds_"));
  if (!view.studioDefaultsKnown && hasStudioRow) {
    notes.push(S.STUDIO_DEFAULTS_UNKNOWN);
  }
  return notes;
}

/** What the colours and the `*` mean, for the marks this view can have: only
 *  a running game's value can have been changed while it is open. */
export function legendHtml(view) {
  const S = STRINGS.SETTING_VALUES;
  const item = (cls, text, title = "") =>
    `<span class="${cls}" title="${escapeHtml(title)}">${escapeHtml(text)}</span>`;
  return [
    item(
      "setting-values-not-default setting-values-has-tooltip",
      S.LEGEND_NOT_DEFAULT,
      S.LEGEND_NOT_DEFAULT_TITLE,
    ),
    view.live ? item("setting-values-changed", S.LEGEND_CHANGED) : "",
    view.defaultsOf ? item("setting-values-dim", S.LEGEND_OTHER_BUILD) : "",
  ].join("");
}

function valueCell(row) {
  const S = STRINGS.SETTING_VALUES;
  if (row.protected) return `<em>${escapeHtml(S.PROTECTED_VALUE)}</em>`;
  return `<code>${escapeHtml(row.value ?? "")}</code>`;
}

/** A default as text: an empty one says so. */
function defaultText(value) {
  return value === "" ? STRINGS.SETTING_VALUES.DEFAULT_EMPTY : value;
}

/** Both versions' defaults, the pre-Anniversary one first. `build` is the
 *  one `def` is shown for. */
function bothDefaults(def, build) {
  const S = STRINGS.SETTING_VALUES;
  const [pre, post] =
    build === "anniversary"
      ? [def.otherBuild, def.value]
      : [def.value, def.otherBuild];
  return [
    S.defaultInBuild(S.BUILD.preAnniversary, defaultText(pre)),
    S.defaultInBuild(S.BUILD.anniversary, defaultText(post)),
  ].join("\n");
}

/** The Default cell: with a `*` and both values in its tooltip when the other
 *  version of the game has another default. */
function defaultCell(row, build) {
  const S = STRINGS.SETTING_VALUES;
  const def = row.default;
  if (!def) {
    let why = S.DEFAULT_NOT_KNOWN;
    if (row.protected) why = S.DEFAULT_HIDDEN;
    else if (row.onlyInOtherBuild) why = S.DEFAULT_OTHER_VERSION;
    return `<span class="setting-values-dim">${escapeHtml(why)}</span>`;
  }
  const value = `<code>${escapeHtml(defaultText(def.value))}</code>`;
  if (def.otherBuild == null) return value;
  return `<span class="setting-values-has-tooltip" title="${escapeHtml(bothDefaults(def, build))}">${value} *</span>`;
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
  if (row.default) {
    const why = row.differsFromDefault ? S.NOT_AT_DEFAULT : S.AT_DEFAULT;
    return `<span class="setting-values-dim">${escapeHtml(why)}</span>`;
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
    batch = escapeHtml(shown);
  }
  const startText = row.protected ? S.startSetsHidden : S.startSets;
  const start = row.startSets
    ? smallLine(startText(stated(row.startSets, row)))
    : "";
  return batch + start + others.map((o) => smallLine(S.alsoStated(o))).join("");
}

/**
 * One table row's HTML. `live`: the values are the running game's;
 * `defaultsOf`: the version of the game the defaults are of. The name and the
 * value are coloured when the value isn't the default.
 */
export function rowHtml(row, { live, defaultsOf } = {}) {
  const td = row.differsFromDefault
    ? '<td class="setting-values-not-default">'
    : "<td>";
  const setBy =
    (row.applies ? escapeHtml(stated(row.applies, row)) : noSource(row)) +
    (row.setByGame ? smallLine(STRINGS.SETTING_VALUES.SET_BY_GAME) : "");
  return `<tr>${td}<code>${escapeHtml(row.name)}</code></td>${td}${valueCell(row)}</td><td>${defaultCell(row, defaultsOf)}</td><td>${setBy}</td><td>${otherCell(row, live)}</td></tr>`;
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
  const legend = modal.querySelector(".setting-values-legend");
  const onlyChanged = modal.querySelector("#setting-values-only-changed");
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
      onlyChanged: onlyChanged.checked,
      search: search.value,
    });
    body.innerHTML = rows.map((r) => rowHtml(r, view)).join("");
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
      legend.innerHTML = "";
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
      valueHead.textContent = view.live ? S.COLUMN_VALUE_LIVE : S.COLUMN_VALUE;
      otherHead.textContent = view.live ? S.COLUMN_BATCH : S.COLUMN_ALSO;
      notes.innerHTML = sourceNotes(view)
        .map((n) => `<div>${escapeHtml(n)}</div>`)
        .join("");
      legend.innerHTML = legendHtml(view);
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
  onlyChanged.addEventListener("change", draw);
  search.addEventListener("input", draw);
  return { open };
}
