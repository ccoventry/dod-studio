// analyzer_report.js
// The Demo Analyzer's report viewer: Summary / Scoreboard / Player Details /
// Team Details / Timeline / Kill Map / Rounds / Chat Log tabs (a JS port of the
// egui report_ui views). Two apps draw with it: Studio (analyzer_pane.js is the
// Tauri wiring around it) and the web analyzer (web-analyzer/www/main.js,
// #238). So neither it nor anything it imports touches Tauri or ipc_bridge.js
// (web_analyzer_shared.test.js): what differs between the two comes in through
// `startAnalyzerReport`. A class it draws is styled in analyzer_report.css or
// base.css, which both load. The payload is the full analysis::{DemoInfo,
// AnalyzerState} report from `analyze_demo_full`; names, chat and every other
// text in it come from a demo file, so they are escaped before they are drawn.

import { worldToOverview, engagementByWeapon, engagementOverall, unitsToMetres } from './kill_map.js';
import { killDistanceLookup, playerDistanceSummaries } from './kill_distance.js';
import { travelSummary } from './player_travel.js';
// Its own area's text, not the whole catalog: the web analyzer downloads this.
import { ANALYZER_STRINGS as STRINGS } from './strings/analyzer.js';
import { clockFloor as formatMMSS, durationText } from './time_format.js';
import { escapeHtml as esc } from './html.js';
import { renderFlagsTab } from './analyzer_flags.js';
import { steamIdForms, deathmsgShowOnlyLine } from './steam_ids.js';
import {
  teamColor, teamLabel, durSecs, recordingBegan, clockSpan, formatDuration, demoPlaybackSecs, formatGameTime,
  isConnected, playerClientId, mortalityLifespans, groupConsecutiveWeapons,
} from './analyzer_report_logic.js';

// What the app around the report gives it; the defaults are for one with no
// backend.
const host = {
  getWeaponDisplayNames: async () => ({}),
  loadMapOverview: async () => null,
  emptyText: null, // The catalog's, read as it is drawn: the new look words it differently.
};

/** Hands the report what its app has: `getWeaponDisplayNames()` (loc-file
 *  weapon names), `loadMapOverview(gamePath, demoPath, mapName)` (the Kill
 *  Map's image) and `emptyText` (shown while no demo is open). Anything left
 *  out keeps its default. Call once, before the first demo is shown. */
export function startAnalyzerReport(deps) {
  Object.assign(host, deps);
  host.getWeaponDisplayNames().then((names) => { weaponDisplayNames = names; });
}

/** Shows a freshly analysed demo on the active tab, with no player selected. */
export function showReport(result) {
  report = result;
  highlightedPlayerId = null;
  selectedPlayerId = null;
  renderActiveTab();
}

/** Makes the page's tab buttons (`.analyzer-subtab-btn`, the tab in
 *  `data-subtab`) switch the report's tab. Call once. */
export function initReportTabs() {
  document.querySelectorAll('.analyzer-subtab-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('.analyzer-subtab-btn').forEach((b) => b.classList.remove('active'));
      btn.classList.add('active');
      activeSubTab = btn.dataset.subtab;
      renderActiveTab();
    });
  });
}

let report = null;
let activeSubTab = 'summary';
let highlightedPlayerId = null; // shared selection: Scoreboard row <-> Player Details dropdown
let selectedPlayerId = null;
let chatFilters = {
  showMm1: true, showMm2: true, team: 'All', search: '',
  status: 'All', // 'All' | 'Alive' | 'Dead'
  showJoins: true, showTeams: true, showGameplay: true, showOtherSys: true,
};
// Kill Streaks weapon-category filter — reset whenever the selected player changes.
let disabledWeapons = new Set();

const WEAPON_CATEGORIES = [
  [STRINGS.ANALYZER.WEAPON_CATEGORY_GRENADES, ['Mk2Grenade', 'StickGrenade', 'MillsBomb']],
  [STRINGS.ANALYZER.WEAPON_CATEGORY_MELEE, ['Kabar', 'GermanKnife', 'BritishKnife', 'Spade', 'K98Bayonet', 'EnfieldBayonet', 'ButtStock']],
  [STRINGS.ANALYZER.WEAPON_CATEGORY_ALLIED, ['M1911', 'Garand', 'Springfield', 'Thompson', 'Bar', 'M1Carbine', 'Browning30Cal', 'GreaseGun', 'Bazooka', 'LeeEnfield', 'ScopedLeeEnfield', 'Sten', 'Bren', 'Webley', 'Piat', 'M1A1Carbine', 'Mortar']],
  [STRINGS.ANALYZER.AXIS_LABEL, ['Luger', 'ScopedK98', 'Stg44', 'K98', 'Mp40', 'Mg42', 'Mg34', 'Fg42', 'ScopedFg42', 'K43', 'Panzerschreck']],
];

// Populated once from get_weapon_display_names (see startAnalyzerReport) —
// the same names
// native/src/patch/scanner.rs bakes into a kill streak's timeline text, so
// this pane can no longer show a different name for the same weapon (#34).
let weaponDisplayNames = null;

// Falls back to a regex-derived approximation (e.g. "ScopedK98" -> "Scoped
// K98") only until the backend map above has loaded, or for a variant the
// loc files don't cover — never leaves the cell blank.
function weaponName(w) {
  if (!w) return STRINGS.ANALYZER.WEAPON_UNKNOWN;
  const resolved = weaponDisplayNames && weaponDisplayNames[w];
  if (resolved) return resolved;
  return String(w).replace(/([a-z0-9])([A-Z])/g, '$1 $2');
}

// A real player's SteamID in all three forms, each with a Copy button, and
// one more button for the kill-feed command that shows only them (#536).
function steamIdRowsHtml(forms) {
  const A = STRINGS.ANALYZER;
  const row = (label, value) => `
    <span class="analyzer-steam-id"><span class="text-muted">${label}</span> <code>${esc(value)}</code>
      <button type="button" class="analyzer-copy-btn" data-copy="${esc(value)}" title="${esc(A.copyValueTitle(value))}">${A.COPY_BUTTON}</button></span>`;
  const line = deathmsgShowOnlyLine(forms);
  return `
    <div class="analyzer-steam-ids">
      ${row(A.STEAM_ID64_LABEL, forms.id64)}
      ${row(A.STEAM_ID_CLASSIC_LABEL, forms.classic)}
      ${row(A.STEAM_ID3_LABEL, forms.id3)}
      <button type="button" class="analyzer-copy-btn" data-copy="${esc(line)}" title="${esc(A.copyShowOnlyTitle(line))}">${A.COPY_SHOW_ONLY_BUTTON}</button>
    </div>`;
}

// Copy buttons say "Copied" for a moment instead of raising a toast, which the
// web analyzer doesn't have.
function wireCopyButtons(root) {
  root.querySelectorAll('[data-copy]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const label = btn.textContent;
      try {
        await navigator.clipboard.writeText(btn.dataset.copy);
        btn.textContent = STRINGS.ANALYZER.COPIED_BUTTON;
      } catch (err) {
        console.error('Clipboard write failed:', err);
        btn.textContent = STRINGS.ANALYZER.COPY_FAILED_BUTTON;
      }
      setTimeout(() => { btn.textContent = label; }, 1200);
    });
  });
}

function getTeamScore(matchFn) {
  const timeline = (report.state.team_scores && report.state.team_scores.timeline) || [];
  for (let i = timeline.length - 1; i >= 0; i--) {
    if (matchFn(timeline[i][1])) return timeline[i][2];
  }
  return 0;
}

/** Draws the active tab, or `emptyText` while no demo is open. */
export function renderActiveTab() {
  const container = document.querySelector('#analyzer-tab-content');
  if (!container) return;
  if (!report) {
    container.innerHTML = `<p class="analyzer-empty">${esc(host.emptyText ?? STRINGS.ANALYZER.EMPTY_PICK_DEMO_JS_FALLBACK)}</p>`;
    return;
  }
  switch (activeSubTab) {
    case 'summary': renderSummaryTab(container); break;
    case 'scoreboard': renderScoreboardTab(container); break;
    case 'player-details': renderPlayerDetailsTab(container); break;
    case 'team-details': renderTeamDetailsTab(container); break;
    case 'timeline': renderTimelineTab(container); break;
    case 'rounds': renderRoundsTab(container); break;
    case 'kill-map': renderKillMapTab(container); break;
    case 'flags': renderFlagsTab(container, report, { esc, teamColor, teamLabel, durSecs, formatMMSS }); break;
    case 'chat': renderChatTab(container); break;
  }
}

// ── 1. Summary ────────────────────────────────────────────────────────────────

function renderSummaryTab(container) {
  const r = report;
  const di = r.demo_info;
  const st = r.state;

  const section = (title, rows) => `
    <div class="analyzer-section">
      <h4 class="analyzer-section-title">${esc(title)}</h4>
      <table class="analyzer-kv-table"><tbody>
        ${rows.map(([label, val]) => `<tr><td class="kv-label">${esc(label)}</td><td class="kv-value">${val}</td></tr>`).join('')}
      </tbody></table>
    </div>`;

  const createdDate = new Date(r.file_created_unix_secs * 1000);
  const createdStr = isFinite(createdDate.getTime()) && r.file_created_unix_secs > 0 ? createdDate.toLocaleString() : STRINGS.ANALYZER.EMPTY_DASH;

  const gameModMap = { dod: STRINGS.ANALYZER.GAME_MOD_DOD, cstrike: STRINGS.ANALYZER.GAME_MOD_CS, valve: STRINGS.ANALYZER.GAME_MOD_HL };
  const gameMod = gameModMap[di.game_directory] || di.game_directory;

  const recordedBy = (() => {
    if (di.demo_type === 'HLTV') return st.hltv_name || STRINGS.ANALYZER.RECORDED_BY_HLTV_DEFAULT;
    const p = (st.players || []).find((p) => playerClientId(p) === st.pov_player_index);
    return p ? p.name : STRINGS.ANALYZER.RECORDED_BY_UNKNOWN;
  })();

  const matchType = (() => {
    if (!st.clan_match_detected) return STRINGS.ANALYZER.MATCH_TYPE_PUBLIC;
    const hasCompletedRound = (st.rounds || []).some((r) => !!r.Completed);
    if (!st.match_start_witnessed && !hasCompletedRound) return STRINGS.ANALYZER.MATCH_TYPE_PREGAME;
    if (st.started_late || st.ended_early) return STRINGS.ANALYZER.MATCH_TYPE_INCOMPLETE;
    return STRINGS.ANALYZER.MATCH_TYPE_FULL;
  })();

  const playbackSecs = demoPlaybackSecs(di);
  const demoDuration = playbackSecs === null ? STRINGS.ANALYZER.EMPTY_DASH : formatDuration(playbackSecs);

  const matchDuration = (() => {
    const rounds = st.rounds || [];
    if (rounds.length === 0) return STRINGS.ANALYZER.EMPTY_DASH;
    const first = rounds[0];
    const last = rounds[rounds.length - 1];
    const startTime = first.Active ? first.Active.start_time : first.Completed.start_time;
    const endTime = last.Completed ? last.Completed.end_time : st.current_time;
    return formatDuration(clockSpan(startTime, endTime, recordingBegan(st)).lengthSecs);
  })();

  container.innerHTML = `
    <div class="analyzer-summary-grid">
      ${section(STRINGS.ANALYZER.FILE_INFO_SECTION, [
        [STRINGS.ANALYZER.FILE_NAME_LABEL, esc(r.file_name)],
        // A file dropped on the web analyzer has no folder.
        ...(r.file_dir === undefined ? [] : [[STRINGS.ANALYZER.FILE_PATH_LABEL, esc(r.file_dir)]]),
        [STRINGS.ANALYZER.FILE_SIZE_LABEL, STRINGS.ANALYZER.megabytesLabel(r.file_size_mb.toFixed(2))],
        [STRINGS.ANALYZER.FILE_CREATED_LABEL, esc(createdStr)],
      ])}
      ${section(STRINGS.ANALYZER.GAME_DETAILS_SECTION, [
        [STRINGS.ANALYZER.GAME_MOD_LABEL, esc(gameMod)],
        [STRINGS.ANALYZER.MAP_NAME_LABEL, esc(di.map_name)],
        [STRINGS.ANALYZER.MAP_CHECKSUM_LABEL, esc(STRINGS.ANALYZER.mapChecksumValue(di))],
      ])}
      ${section(STRINGS.ANALYZER.SERVER_INFO_SECTION, [
        [STRINGS.ANALYZER.SERVER_NAME_LABEL, esc(st.server_name || STRINGS.ANALYZER.EMPTY_DASH)],
        [STRINGS.ANALYZER.SERVER_ADDRESS_LABEL, esc(st.server_address || STRINGS.ANALYZER.EMPTY_DASH)],
      ])}
      ${section(STRINGS.ANALYZER.DEMO_MATCH_DETAILS_SECTION, [
        [STRINGS.ANALYZER.RECORDED_BY_LABEL, esc(recordedBy)],
        [STRINGS.ANALYZER.DEMO_TYPE_LABEL, esc(di.demo_type)],
        [STRINGS.ANALYZER.MATCH_TYPE_LABEL, esc(matchType)],
        [STRINGS.ANALYZER.DEMO_DURATION_LABEL, demoDuration],
        [STRINGS.ANALYZER.MATCH_DURATION_LABEL, matchDuration],
      ])}
      ${section(STRINGS.ANALYZER.TECH_SPECS_SECTION, [
        [STRINGS.ANALYZER.DEMO_PROTOCOL_LABEL, String(di.demo_protocol)],
        [STRINGS.ANALYZER.NETWORK_PROTOCOL_LABEL, esc(STRINGS.ANALYZER.networkProtocolValue(di.network_protocol))],
        [STRINGS.ANALYZER.PEAK_ENTITIES_LABEL, Number.isInteger(di.peak_packet_entities)
          ? esc(STRINGS.ANALYZER.peakEntitiesValue(di.peak_packet_entities))
          : STRINGS.ANALYZER.EMPTY_DASH],
      ])}
    </div>`;
}

// ── 2. Scoreboard ────────────────────────────────────────────────────────────

function buildScoreboardGroups() {
  const players = report.state.players || [];
  const groups = { allies: [], axis: [], spec: [], unassigned: [] };
  players.forEach((p) => {
    if (p.team === 'Allies' || p.team === 'British') groups.allies.push(p);
    else if (p.team === 'Axis') groups.axis.push(p);
    else if (p.team === 'Spectators') groups.spec.push(p);
    else groups.unassigned.push(p);
  });
  // Score DESC, Kills DESC, Deaths ASC, Name ASC, id ASC — matches dev's ScoreboardCache sort key.
  const sortFn = (a, b) => {
    if (b.stats[0] !== a.stats[0]) return b.stats[0] - a.stats[0];
    if (b.stats[1] !== a.stats[1]) return b.stats[1] - a.stats[1];
    if (a.stats[2] !== b.stats[2]) return a.stats[2] - b.stats[2];
    const na = a.name.toLowerCase(), nb = b.name.toLowerCase();
    if (na !== nb) return na < nb ? -1 : 1;
    return (a.id || '') < (b.id || '') ? -1 : 1;
  };
  Object.values(groups).forEach((g) => g.sort(sortFn));
  const totals = (arr) => arr.reduce((acc, p) => [acc[0] + p.stats[0], acc[1] + p.stats[1], acc[2] + p.stats[2]], [0, 0, 0]);
  return {
    groups,
    totals: { allies: totals(groups.allies), axis: totals(groups.axis), spec: totals(groups.spec), unassigned: totals(groups.unassigned) },
  };
}

function renderScoreboardTab(container) {
  const st = report.state;
  const { groups, totals } = buildScoreboardGroups();
  const alliesLabel = teamLabel('Allies', st.allies_are_british);
  const alliesColor = teamColor(st.allies_are_british ? 'British' : 'Allies');

  const alliesScore = getTeamScore((t) => t === 'Allies' || t === 'British');
  const axisScore = getTeamScore((t) => t === 'Axis');
  const cmp = STRINGS.ANALYZER.compareGlyph(alliesScore, axisScore);

  let banner = '';
  if (st.started_late || st.ended_early) {
    const fmt = (d) => (d ? formatMMSS(durSecs(d)) : STRINGS.ANALYZER.CLOCK_UNKNOWN);
    let msg;
    if (st.started_late && st.ended_early) msg = STRINGS.ANALYZER.partialRecordingBoth(fmt(st.first_time_left));
    else if (st.started_late) msg = STRINGS.ANALYZER.partialRecordingStartedLate(fmt(st.first_time_left));
    else msg = STRINGS.ANALYZER.partialRecordingEndedEarly(fmt(st.last_time_left));
    banner = `<div class="analyzer-warning-banner">${esc(msg)}</div>`;
  }

  const groupBlock = (label, color, players, score, tot, key) => {
    if (players.length === 0 && (key === 'spec' || key === 'unassigned')) return '';
    const rows = players.map((p) => renderScoreboardRow(p, color)).join('');
    return `
      <tr class="scoreboard-group-header" style="color:${color};">
        <td colspan="2">${esc(STRINGS.ANALYZER.groupLabelWithCount(label, players.length))}</td>
        <td style="text-align:right;">${score}</td>
        <td style="text-align:right;">${tot[1]}</td>
        <td style="text-align:right;">${tot[2]}</td>
      </tr>
      ${rows}
      <tr class="scoreboard-spacer-row"><td colspan="5"></td></tr>`;
  };

  container.innerHTML = `
    <h3 class="analyzer-heading">${esc(STRINGS.ANALYZER.scoreboardHeading(alliesLabel, alliesScore, cmp, axisScore))}</h3>
    ${banner}
    <div class="table-wrapper">
      <table class="analyzer-table">
        <thead><tr><th>${STRINGS.ANALYZER.COL_NAME}</th><th>${STRINGS.ANALYZER.COL_CLASS}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_SCORE}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_KILLS}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_DEATHS}</th></tr></thead>
        <tbody>
          ${groupBlock(alliesLabel, alliesColor, groups.allies, alliesScore, totals.allies, 'allies')}
          ${groupBlock(STRINGS.ANALYZER.AXIS_LABEL, teamColor('Axis'), groups.axis, axisScore, totals.axis, 'axis')}
          ${groupBlock(STRINGS.ANALYZER.SPECTATORS_LABEL, teamColor('Spectators'), groups.spec, totals.spec[0], totals.spec, 'spec')}
          ${groupBlock(STRINGS.ANALYZER.UNASSIGNED_LABEL, teamColor('Unassigned'), groups.unassigned, totals.unassigned[0], totals.unassigned, 'unassigned')}
        </tbody>
      </table>
    </div>`;

  container.querySelectorAll('tr.scoreboard-player-row').forEach((tr) => {
    tr.addEventListener('click', () => {
      const id = tr.dataset.playerId;
      highlightedPlayerId = highlightedPlayerId === id ? null : id;
      // Keep the Player Details dropdown in sync so selection works both
      // ways (dropdown -> scoreboard already did via renderPlayerDetailsTab).
      if (highlightedPlayerId) selectedPlayerId = highlightedPlayerId;
      renderScoreboardTab(container);
      // The row drawn in its place keeps the click's focus, which Studio's Menu key needs.
      container.querySelector(`tr.scoreboard-player-row[data-player-id="${CSS.escape(id)}"]`)?.focus({ preventScroll: true });
    });
  });
}

function renderScoreboardRow(p, color) {
  const isSelected = highlightedPlayerId === p.id;
  const isPov = report.state.pov_player_index !== null && report.state.pov_player_index !== undefined && playerClientId(p) === report.state.pov_player_index;
  const povBadge = isPov ? ' 🎥' : '';
  const reconnBadge = p.has_reconnected ? ` <span title="${STRINGS.ANALYZER.RECONNECTED_TITLE}" style="color:#ffb74d;">🔄</span>` : '';
  const preDemoBadge = p.has_pre_demo_activity ? ` <span title="${STRINGS.ANALYZER.PRE_DEMO_ACTIVITY_TITLE}" style="color:#ffb74d;">*</span>` : '';
  const rowColor = isSelected ? '#ffffff' : color;
  return `
    <tr class="scoreboard-player-row" tabindex="-1" data-player-id="${esc(p.id)}" data-player-name="${esc(p.name)}" style="color:${rowColor};cursor:pointer;${isSelected ? 'background:rgba(255,255,255,0.08);' : ''}">
      <td>${esc(p.name)}${povBadge}${reconnBadge}${preDemoBadge}</td>
      <td>${esc(p.class || STRINGS.ANALYZER.UNKNOWN_CLASS)}</td>
      <td style="text-align:right;">${p.stats[0]}</td>
      <td style="text-align:right;">${p.stats[1]}</td>
      <td style="text-align:right;">${p.stats[2]}</td>
    </tr>`;
}

// ── 3. Player Details ────────────────────────────────────────────────────────

function renderPlayerDetailsTab(container) {
  const players = (report.state.players || []).slice().sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  if (players.length === 0) {
    container.innerHTML = `<p class="analyzer-empty">${STRINGS.ANALYZER.NO_PLAYERS_FOUND}</p>`;
    return;
  }
  const previousSelectedId = selectedPlayerId;
  let selectedId = selectedPlayerId;
  if (!selectedId || !players.find((p) => p.id === selectedId)) {
    selectedId = highlightedPlayerId && players.find((p) => p.id === highlightedPlayerId) ? highlightedPlayerId : players[0].id;
  }
  selectedPlayerId = selectedId;
  // Any change in the effective selected player (dropdown, scoreboard click,
  // or a kill-streak victim jump) clears the per-player weapon filter state.
  if (selectedId !== previousSelectedId) disabledWeapons = new Set();

  const options = players.map((p) => `<option value="${esc(p.id)}" ${p.id === selectedId ? 'selected' : ''}>${esc(p.name)}</option>`).join('');

  container.innerHTML = `
    <div class="analyzer-toolbar">
      <label>${STRINGS.ANALYZER.PLAYER_LABEL}</label>
      <select id="player-details-select">${options}</select>
    </div>
    <div id="player-details-body"></div>`;

  container.querySelector('#player-details-select').addEventListener('change', (e) => {
    selectedPlayerId = e.target.value;
    highlightedPlayerId = selectedPlayerId;
    disabledWeapons = new Set();
    renderPlayerDetailsBody(container, players.find((p) => p.id === selectedPlayerId));
  });

  renderPlayerDetailsBody(container, players.find((p) => p.id === selectedId));
}

// ── Engagement distance (#448) ───────────────────────────────────────────────

function distanceCell(units) {
  if (typeof units !== 'number') return `<td class="text-muted" style="text-align:right;" title="${esc(STRINGS.ANALYZER.DISTANCE_UNKNOWN_TITLE)}"></td>`;
  return `<td style="text-align:right;">${esc(STRINGS.ANALYZER.metres(unitsToMetres(units)))}</td>`;
}

function averageDistanceCell(summary) {
  if (!summary || summary.average === null) return distanceCell(null);
  // "n of m kills" only when some kills have no position: with every kill
  // measured it just repeats the Kills column.
  const note = summary.measured < summary.total
    ? ` <span class="text-muted" style="font-size:0.85em;">(${esc(STRINGS.ANALYZER.distanceMeasured(summary.measured, summary.total))})</span>`
    : '';
  return `<td style="text-align:right;" title="${esc(STRINGS.ANALYZER.DISTANCE_AVERAGE_NOTE)}">${esc(STRINGS.ANALYZER.metres(unitsToMetres(summary.average)))}${note}</td>`;
}

function renderPlayerDetailsBody(tabContainer, p) {
  const body = tabContainer.querySelector('#player-details-body');
  if (!body) return;
  if (!p) { body.innerHTML = ''; return; }

  const color = teamColor(p.team);
  const kd = p.stats[2] > 0 ? p.stats[1] / p.stats[2] : p.stats[1];
  const lifespans = mortalityLifespans(p.mortality);
  const avgLife = lifespans.length ? lifespans.reduce((a, b) => a + b, 0) / lifespans.length : 0;
  const minLife = lifespans.length ? Math.min(...lifespans) : 0;
  const maxLife = lifespans.length ? Math.max(...lifespans) : 0;

  const connected = isConnected(p);
  const clientId = playerClientId(p);
  const steamForms = steamIdForms(p.id);

  const weaponRows = Object.entries(p.weapon_breakdown || {}).sort((a, b) => b[1][0] - a[1][0] || a[0].localeCompare(b[0]));
  const distances = playerDistanceSummaries(report.state.kill_positions, p.id);
  const travel = travelSummary(p.travel);
  const totalKills = weaponRows.reduce((s, [, v]) => s + v[0], 0) || 1;

  body.innerHTML = `
    <div class="analyzer-hero-card" style="border-color:${color}66;">
      <div class="flex-between">
        <div>
          <div class="analyzer-hero-name">${esc(p.name)}</div>
          <div class="analyzer-hero-sub" style="color:${color};">${esc((teamLabel(p.team, report.state.allies_are_british) || STRINGS.ANALYZER.UNASSIGNED_LABEL).toUpperCase())}${p.class ? ` &nbsp;|&nbsp; ${esc(p.class.toUpperCase())}` : ''}</div>
        </div>
        <div class="analyzer-hero-links">
          ${steamForms ? `<a href="https://www.legit-proof.com/search?q=${esc(steamForms.classic)}" target="_blank" rel="noopener" title="${STRINGS.ANALYZER.LEGIT_PROOF_LINK_TITLE}">${STRINGS.ANALYZER.LEGIT_PROOF_TEXT}</a> / <a href="https://steamcommunity.com/profiles/${esc(p.id)}" target="_blank" rel="noopener">${STRINGS.ANALYZER.STEAM_PROFILE_TEXT}</a>` : `<span class="text-muted">${STRINGS.ANALYZER.NO_STEAM_ID}</span>`}
        </div>
      </div>
      <div class="analyzer-hero-status">
        ${steamForms ? '' : `<span>${STRINGS.ANALYZER.STEAM_ID_LABEL}<code>${esc(p.id || STRINGS.ANALYZER.EMPTY_DASH)}</code></span>`}
        <span style="color:${connected ? '#4caf50' : '#888'};">${connected ? STRINGS.ANALYZER.connectedSlot(clientId) : STRINGS.ANALYZER.DISCONNECTED}</span>
        ${p.has_reconnected ? `<span style="color:#ffb74d;">${STRINGS.ANALYZER.RECONNECTED_MID_DEMO}</span>` : ''}
        ${p.has_pre_demo_activity ? `<span style="color:#ffb74d;">${STRINGS.ANALYZER.PRE_EXISTING_STATS}</span>` : ''}
      </div>
      ${steamForms ? steamIdRowsHtml(steamForms) : ''}
    </div>

    <div class="analyzer-stat-cards">
      <div class="analyzer-stat-card"><div class="stat-title">${STRINGS.ANALYZER.MATCH_SCORE_TITLE}</div><div class="stat-value">${p.stats[0]}</div></div>
      <div class="analyzer-stat-card"><div class="stat-title">${STRINGS.ANALYZER.KILLS_TITLE}</div><div class="stat-value">${p.stats[1]}</div></div>
      <div class="analyzer-stat-card"><div class="stat-title">${STRINGS.ANALYZER.DEATHS_TITLE}</div><div class="stat-value">${p.stats[2]}</div><div class="stat-badge" style="color:${kd >= 1 ? '#22c55e' : '#ef4444'};">${kd.toFixed(2)} ${STRINGS.ANALYZER.KD_BADGE_LABEL}</div></div>
      <div class="analyzer-stat-card"><div class="stat-title">${STRINGS.ANALYZER.AVG_LIFESPAN_TITLE}</div><div class="stat-value">${durationText(avgLife)}</div><div class="stat-badge text-muted">${STRINGS.ANALYZER.minMaxBadge(durationText(minLife), durationText(maxLife))}</div></div>
      <div class="analyzer-stat-card" title="${esc(STRINGS.ANALYZER.DISTANCE_AVERAGE_NOTE)}"><div class="stat-title">${STRINGS.ANALYZER.AVG_DISTANCE_TITLE}</div><div class="stat-value">${distances.all.average === null ? STRINGS.ANALYZER.EMPTY_DASH : esc(STRINGS.ANALYZER.metres(unitsToMetres(distances.all.average)))}</div><div class="stat-badge text-muted">${esc(STRINGS.ANALYZER.distanceMeasured(distances.all.measured, distances.all.total))}</div></div>
      <div class="analyzer-stat-card" title="${esc(STRINGS.ANALYZER.TRAVEL_NOTE)}"><div class="stat-title">${STRINGS.ANALYZER.TRAVEL_TITLE}</div><div class="stat-value">${travel ? esc(STRINGS.ANALYZER.travelValue(travel.metres)) : STRINGS.ANALYZER.EMPTY_DASH}</div><div class="stat-badge text-muted">${travel ? esc(STRINGS.ANALYZER.travelFollowed(durationText(travel.seconds))) : ''}</div></div>
    </div>

    <div class="analyzer-stacked-sections">
      <div>
        <h4 class="analyzer-section-title">${STRINGS.ANALYZER.WEAPON_BREAKDOWN_TITLE}</h4>
        <div class="table-wrapper" style="max-height:320px;">
          <table class="analyzer-table">
            <thead><tr><th>${STRINGS.ANALYZER.COL_WEAPON}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_KILLS}</th><th>${STRINGS.ANALYZER.COL_PCT_TOTAL}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_TEAM_KILLS}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_AVG_DISTANCE}</th></tr></thead>
            <tbody>
              ${weaponRows.map(([w, [k, tk]]) => `
                <tr>
                  <td>${esc(weaponName(w))}</td>
                  <td style="text-align:right;">${k}</td>
                  <td><div class="analyzer-progress"><div class="analyzer-progress-fill" style="width:${(k / totalKills * 100).toFixed(1)}%;"></div></div><span class="analyzer-progress-label">${(k / totalKills * 100).toFixed(1)}%</span></td>
                  <td style="text-align:right;">${tk}</td>
                  ${averageDistanceCell(distances.byWeapon.get(w))}
                </tr>`).join('') || `<tr><td colspan="5" class="table-empty">${STRINGS.ANALYZER.NO_WEAPON_DATA}</td></tr>`}
            </tbody>
          </table>
        </div>
      </div>
      <div>
        <h4 class="analyzer-section-title">${STRINGS.ANALYZER.KILL_STREAKS_TITLE}</h4>
        <div id="killstreak-weapon-filters" class="analyzer-weapon-filters"></div>
        <div id="killstreak-table-wrap"></div>
      </div>
    </div>`;

  wireCopyButtons(body);
  renderKillStreaksSection(p);
}

function renderKillStreaksSection(p) {
  const filtersEl = document.querySelector('#killstreak-weapon-filters');
  const tableEl = document.querySelector('#killstreak-table-wrap');
  if (!filtersEl || !tableEl) return;

  const allWeapons = new Set();
  (p.kill_streaks || []).forEach((s) => (s.kills || []).forEach((k) => allWeapons.add(k[1])));

  renderWeaponFilterCategories(filtersEl, allWeapons, p);
  renderKillStreaksTable(tableEl, p);
}

function renderWeaponFilterCategories(el, allWeapons, p) {
  const categorized = new Set(WEAPON_CATEGORIES.flatMap(([, ws]) => ws));
  const other = [...allWeapons].filter((w) => !categorized.has(w)).sort((a, b) => weaponName(a).localeCompare(weaponName(b)));
  const groups = [...WEAPON_CATEGORIES, ...(other.length ? [[STRINGS.ANALYZER.WEAPON_CATEGORY_OTHER, other]] : [])]
    .map(([label, ws]) => [label, ws.filter((w) => allWeapons.has(w))])
    .filter(([, ws]) => ws.length > 0);

  if (groups.length === 0) { el.innerHTML = ''; return; }

  el.innerHTML = groups.map(([label, ws]) => {
    const allEnabled = ws.every((w) => !disabledWeapons.has(w));
    return `
      <div class="weapon-filter-group">
        <button type="button" class="weapon-filter-toggle-all" title="${allEnabled ? STRINGS.ANALYZER.HIDE_ALL_TITLE : STRINGS.ANALYZER.SHOW_ALL_TITLE}" data-weapons="${esc(ws.join(','))}">[${esc(label)}]</button>
        ${ws.map((w) => `<label><input type="checkbox" class="weapon-filter-cb" data-weapon="${esc(w)}" ${!disabledWeapons.has(w) ? 'checked' : ''} /> ${esc(weaponName(w))}</label>`).join('')}
      </div>`;
  }).join('');

  el.querySelectorAll('.weapon-filter-toggle-all').forEach((btn) => {
    btn.addEventListener('click', () => {
      const ws = btn.dataset.weapons.split(',');
      const allEnabled = ws.every((w) => !disabledWeapons.has(w));
      ws.forEach((w) => (allEnabled ? disabledWeapons.add(w) : disabledWeapons.delete(w)));
      renderKillStreaksSection(p);
    });
  });
  el.querySelectorAll('.weapon-filter-cb').forEach((cb) => {
    cb.addEventListener('change', () => {
      const w = cb.dataset.weapon;
      if (cb.checked) disabledWeapons.delete(w); else disabledWeapons.add(w);
      renderKillStreaksSection(p);
    });
  });
}

function renderKillStreaksTable(container, p) {
  const streaks = (p.kill_streaks || [])
    .map((s) => ({ ...s, kills: (s.kills || []).filter((k) => !disabledWeapons.has(k[1])) }))
    .filter((s) => s.kills.length > 0);
  if (streaks.length === 0) {
    container.innerHTML = `<p class="analyzer-empty">${STRINGS.ANALYZER.NO_KILL_STREAKS}</p>`;
    return;
  }

  const distanceOf = killDistanceLookup(report.state.kill_positions);
  const rows = streaks.map((s, idx) => {
    const kills = s.kills;
    const startSecs = durSecs(kills[0][0].viewdemo_offset);
    const endSecs = durSecs(kills[kills.length - 1][0].viewdemo_offset);
    const durationSecs = Math.max(0, endSecs - startSecs);
    const weaponSummary = groupConsecutiveWeapons(kills.map((k) => weaponName(k[1])));

    const sub = kills.map((k, i) => {
      const victim = (report.state.players || []).find((pl) => pl.id === k[2]);
      const victimName = victim ? victim.name : k[2];
      const victimColor = victim ? teamColor(victim.team) : '#7ec8e3';
      const delta = i === 0 ? STRINGS.ANALYZER.EMPTY_DASH : `+${formatMMSS(durSecs(k[0].viewdemo_offset) - durSecs(kills[i - 1][0].viewdemo_offset))}`;
      return `<tr class="killstreak-subrow"><td></td><td class="text-muted">${esc(delta)}</td><td colspan="2" style="font-size:0.85em;">${esc(weaponName(k[1]))} &#9876; <span class="killstreak-victim" data-victim-id="${esc(k[2])}" style="color:${victimColor};cursor:pointer;">${esc(victimName)}</span></td>${distanceCell(distanceOf(p.id, k[2], k[0]))}</tr>`;
    }).join('');

    return `
      <tr class="killstreak-row">
        <td>${idx + 1}</td>
        <td>${kills.length}</td>
        <td>${formatGameTime(startSecs)}</td>
        <td>${durationText(durationSecs)}</td>
        <td></td>
      </tr>
      <tr><td></td><td colspan="4" style="font-size:0.85em;color:#aaa;">${esc(weaponSummary)}</td></tr>
      ${sub}`;
  }).join('');

  container.innerHTML = `
    <div class="table-wrapper" style="max-height:320px;">
      <table class="analyzer-table">
        <thead><tr><th>${STRINGS.ANALYZER.COL_WAVE}</th><th>${STRINGS.ANALYZER.COL_KILLS}</th><th>${STRINGS.ANALYZER.COL_TIME}</th><th>${STRINGS.ANALYZER.COL_DURATION}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_DISTANCE}</th></tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;

  container.querySelectorAll('.killstreak-victim').forEach((el) => {
    el.addEventListener('click', () => {
      const vid = el.dataset.victimId;
      if (!(report.state.players || []).find((pl) => pl.id === vid)) return;
      selectedPlayerId = vid;
      highlightedPlayerId = vid;
      renderPlayerDetailsTab(document.querySelector('#analyzer-tab-content'));
    });
  });
}

// ── 4. Team Details ──────────────────────────────────────────────────────────

function renderTeamDetailsTab(container) {
  const st = report.state;
  const players = st.players || [];
  const alliesLabel = teamLabel('Allies', st.allies_are_british);
  const alliesColor = teamColor(st.allies_are_british ? 'British' : 'Allies');
  const axisColor = teamColor('Axis');

  const alliesPlayers = players.filter((p) => p.team === 'Allies' || p.team === 'British');
  const axisPlayers = players.filter((p) => p.team === 'Axis');

  const sumStat = (arr, idx) => arr.reduce((s, p) => s + p.stats[idx], 0);
  const alliesScore = getTeamScore((t) => t === 'Allies' || t === 'British');
  const axisScore = getTeamScore((t) => t === 'Axis');
  const alliesKills = sumStat(alliesPlayers, 1), axisKills = sumStat(axisPlayers, 1);
  const alliesDeaths = sumStat(alliesPlayers, 2), axisDeaths = sumStat(axisPlayers, 2);
  const kdOrKills = (k, d) => (d > 0 ? (k / d).toFixed(2) : String(k));

  const overviewRow = (label, allies, axis) => `<tr><td class="kv-label">${esc(label)}</td><td style="text-align:right;">${allies}</td><td style="text-align:right;">${axis}</td></tr>`;

  container.innerHTML = `
    <h3 class="analyzer-heading">${STRINGS.ANALYZER.TEAM_DETAILS_HEADING}</h3>
    <h4 class="analyzer-section-title">${STRINGS.ANALYZER.MATCH_OVERVIEW_TITLE}</h4>
    <table class="analyzer-kv-table" style="max-width:520px;">
      <thead><tr><th></th><th style="text-align:right;color:${alliesColor};">${esc(alliesLabel)}</th><th style="text-align:right;color:${axisColor};">${STRINGS.ANALYZER.AXIS_LABEL}</th></tr></thead>
      <tbody>
        ${overviewRow(STRINGS.ANALYZER.ROUND_SCORE_LABEL, alliesScore, axisScore)}
        ${overviewRow(STRINGS.ANALYZER.TOTAL_KILLS_LABEL, alliesKills, axisKills)}
        ${overviewRow(STRINGS.ANALYZER.TOTAL_DEATHS_LABEL, alliesDeaths, axisDeaths)}
        ${overviewRow(STRINGS.ANALYZER.TEAM_KD_LABEL, kdOrKills(alliesKills, alliesDeaths), kdOrKills(axisKills, axisDeaths))}
        ${overviewRow(STRINGS.ANALYZER.ACTIVE_PLAYERS_LABEL, alliesPlayers.length, axisPlayers.length)}
      </tbody>
    </table>

    <h4 class="analyzer-section-title" style="margin-top:16px;">${STRINGS.ANALYZER.TEAM_WEAPON_PERFORMANCE_TITLE}</h4>
    ${renderTeamWeaponSections(players, st.allies_are_british)}`;
}

// Dev groups weapon breakdowns by the player's raw `team` value (Allies vs.
// British kept separate, not merged) so a mid-match side-label switch shows
// as two sections instead of silently combining into one.
function renderTeamWeaponSections(players, alliesAreBritish) {
  const alliesPlayers = players.filter((p) => p.team === 'Allies');
  const britishPlayers = players.filter((p) => p.team === 'British');
  const axisPlayers = players.filter((p) => p.team === 'Axis');

  const alliesColor = teamColor('Allies');
  const britishColor = teamColor('British');
  const axisColor = teamColor('Axis');

  const sections = [];
  // Matches dev exactly: show the Allies/US section unless there's British
  // data present with no pure-Allies data at all.
  if (alliesPlayers.length > 0 || britishPlayers.length === 0) {
    const label = alliesAreBritish ? STRINGS.ANALYZER.ALLIES_US_LABEL : STRINGS.ANALYZER.ALLIES_LABEL;
    sections.push(`<details open class="analyzer-collapsible"><summary style="color:${alliesColor};">${esc(label)}</summary>${weaponBreakdownTable(alliesPlayers)}</details>`);
  }
  if (britishPlayers.length > 0) {
    sections.push(`<details open class="analyzer-collapsible"><summary style="color:${britishColor};">${STRINGS.ANALYZER.BRITISH_LABEL}</summary>${weaponBreakdownTable(britishPlayers)}</details>`);
  }
  sections.push(`<details open class="analyzer-collapsible"><summary style="color:${axisColor};">${STRINGS.ANALYZER.AXIS_LABEL}</summary>${weaponBreakdownTable(axisPlayers)}</details>`);
  return sections.join('');
}

function weaponBreakdownTable(arr) {
  const agg = {};
  arr.forEach((p) => Object.entries(p.weapon_breakdown || {}).forEach(([w, [k, tk]]) => {
    if (!agg[w]) agg[w] = [0, 0];
    agg[w][0] += k; agg[w][1] += tk;
  }));
  const rows = Object.entries(agg).sort((a, b) => b[1][0] - a[1][0] || a[0].localeCompare(b[0]));
  if (rows.length === 0) return `<p class="analyzer-empty">${STRINGS.ANALYZER.NO_WEAPON_DATA}</p>`;
  const totalKills = rows.reduce((s, [, v]) => s + v[0], 0) || 1;
  const totalTk = rows.reduce((s, [, v]) => s + v[1], 0) || 1;
  return `
    <div class="table-wrapper">
      <table class="analyzer-table">
        <thead><tr><th>${STRINGS.ANALYZER.COL_WEAPON}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_KILLS}</th><th>${STRINGS.ANALYZER.COL_PCT_TOTAL}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_TEAM_KILLS}</th><th>${STRINGS.ANALYZER.COL_PCT_TOTAL}</th></tr></thead>
        <tbody>
          ${rows.map(([w, [k, tk]]) => `
            <tr>
              <td>${esc(weaponName(w))}</td>
              <td style="text-align:right;">${k}</td>
              <td><div class="analyzer-progress"><div class="analyzer-progress-fill" style="width:${(k / totalKills * 100).toFixed(1)}%;"></div></div><span class="analyzer-progress-label">${(k / totalKills * 100).toFixed(1)}%</span></td>
              <td style="text-align:right;">${tk}</td>
              <td><div class="analyzer-progress"><div class="analyzer-progress-fill" style="width:${(tk / totalTk * 100).toFixed(1)}%;background:#e57373;"></div></div><span class="analyzer-progress-label">${(tk / totalTk * 100).toFixed(1)}%</span></td>
            </tr>`).join('')}
        </tbody>
      </table>
    </div>`;
}

// ── 5. Timeline ───────────────────────────────────────────────────────────────

function renderTimelineTab(container) {
  const st = report.state;
  const alliesLabel = teamLabel('Allies', st.allies_are_british);
  const alliesColor = teamColor(st.allies_are_british ? 'British' : 'Allies');
  const axisColor = teamColor('Axis');

  container.innerHTML = `
    <h3 class="analyzer-heading">${STRINGS.ANALYZER.TEAM_SCORE_TIMELINE_TITLE}</h3>
    <div class="analyzer-timeline-legend">
      <span><span class="legend-swatch" style="background:${alliesColor};"></span>${esc(alliesLabel)}</span>
      <span><span class="legend-swatch" style="background:${axisColor};"></span>${STRINGS.ANALYZER.AXIS_LABEL}</span>
    </div>
    <div style="position:relative;">
      <canvas id="analyzer-timeline-canvas" style="width:100%;height:340px;background:#121212;border:1px solid #333;border-radius:2px;"></canvas>
      <div id="analyzer-timeline-tooltip" class="analyzer-timeline-tooltip" style="display:none;"></div>
    </div>`;

  const timeline = (st.team_scores && st.team_scores.timeline) || [];
  const alliesSeries = timeline.filter(([, t]) => t === 'Allies' || t === 'British').map(([time, , score]) => [durSecs(time.viewdemo_offset), score]);
  const axisSeries = timeline.filter(([, t]) => t === 'Axis').map(([time, , score]) => [durSecs(time.viewdemo_offset), score]);

  const canvas = container.querySelector('#analyzer-timeline-canvas');
  const tooltip = container.querySelector('#analyzer-timeline-tooltip');
  let points = [];
  const draw = () => {
    points = drawTimelineChart(canvas, alliesSeries, axisSeries, alliesColor, axisColor, alliesLabel, STRINGS.ANALYZER.AXIS_LABEL);
  };
  draw();
  initTimelineTooltip(canvas, tooltip, () => points);

  // The chart is drawn for one width: at another it is stretched, and the
  // mouse no longer meets the points where they were drawn.
  const resized = new ResizeObserver(() => {
    if (!canvas.isConnected) { resized.disconnect(); return; } // Another tab or demo took its place.
    if (canvas.clientWidth === 0 || canvas.clientWidth === canvas.width) return; // Hidden, or as drawn.
    draw();
    tooltip.style.display = 'none';
  });
  resized.observe(canvas);
}

function drawTimelineChart(canvas, seriesA, seriesB, colorA, colorB, labelA, labelB) {
  if (!canvas) return [];
  const width = canvas.clientWidth || 600;
  const height = canvas.clientHeight || 340;
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  ctx.fillStyle = '#121212';
  ctx.fillRect(0, 0, width, height);

  let allPoints = [...seriesA, ...seriesB];
  if (allPoints.length === 0) {
    ctx.fillStyle = '#666';
    ctx.font = '12px sans-serif';
    ctx.textAlign = 'center';
    ctx.fillText(STRINGS.ANALYZER.NO_TEAM_SCORE_EVENTS, width / 2, height / 2);
    return [];
  }

  // Rebase so the earliest plotted point reads as 0:00. For a clan match this
  // is already the moment the real match went live -- clan-match detection
  // clears team_scores (and kill streaks, rounds, etc.) at that point, so
  // nothing from warmup ever reaches this data. Without the rebase, that
  // point's own absolute demo-clock offset (which can be many minutes in)
  // left most of the chart blank instead of using the space for real data.
  const rebaseBy = Math.min(...allPoints.map((p) => p[0]));
  seriesA = seriesA.map(([x, y]) => [x - rebaseBy, y]);
  seriesB = seriesB.map(([x, y]) => [x - rebaseBy, y]);
  allPoints = [...seriesA, ...seriesB];

  const padding = 36;
  const maxX = Math.max(...allPoints.map((p) => p[0]), 1);
  const maxY = Math.max(...allPoints.map((p) => p[1]), 1);
  const minY = Math.min(0, ...allPoints.map((p) => p[1]));

  const xAt = (x) => padding + (x / maxX) * (width - padding * 2);
  const yAt = (y) => height - padding - ((y - minY) / (maxY - minY || 1)) * (height - padding * 2);

  ctx.strokeStyle = '#333';
  ctx.beginPath();
  ctx.moveTo(padding, height - padding);
  ctx.lineTo(width - padding, height - padding);
  ctx.moveTo(padding, padding);
  ctx.lineTo(padding, height - padding);
  ctx.stroke();

  ctx.fillStyle = '#888';
  ctx.font = '10px monospace';
  ctx.textAlign = 'left';
  ctx.fillText(STRINGS.ANALYZER.TIMELINE_START_LABEL, padding - 4, height - padding + 14);
  ctx.textAlign = 'right';
  ctx.fillText(formatMMSS(maxX), width - padding, height - padding + 14);
  ctx.fillText(String(maxY), padding - 6, padding + 4);

  const hitPoints = [];
  const drawSeries = (series, color, label) => {
    if (series.length === 0) return;
    ctx.strokeStyle = color;
    ctx.lineWidth = 2;
    ctx.beginPath();
    series.forEach(([x, y], i) => {
      const px = xAt(x), py = yAt(y);
      if (i === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
    });
    ctx.stroke();
    ctx.fillStyle = color;
    series.forEach(([x, y]) => {
      const px = xAt(x), py = yAt(y);
      ctx.beginPath();
      ctx.arc(px, py, 2.5, 0, Math.PI * 2);
      ctx.fill();
      hitPoints.push({ px, py, x, y, rawX: x + rebaseBy, color, label });
    });
  };
  drawSeries(seriesA, colorA, labelA);
  drawSeries(seriesB, colorB, labelB);
  return hitPoints;
}

// Dev's egui_plot had a built-in hover tooltip (label_formatter); the canvas
// reimplementation needs its own nearest-point hit test. `getPoints` gives the
// points of the chart as last drawn.
function initTimelineTooltip(canvas, tooltip, getPoints) {
  if (!canvas || !tooltip) return;
  const HIT_RADIUS_PX = 14;
  canvas.addEventListener('mousemove', (e) => {
    const rect = canvas.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    let nearest = null;
    let nearestDist = HIT_RADIUS_PX;
    for (const p of getPoints()) {
      const d = Math.hypot(p.px - mx, p.py - my);
      if (d < nearestDist) { nearest = p; nearestDist = d; }
    }
    if (nearest) {
      tooltip.style.display = 'block';
      tooltip.style.left = `${Math.min(nearest.px + 12, canvas.clientWidth - 170)}px`;
      tooltip.style.top = `${Math.max(nearest.py - 46, 0)}px`;
      tooltip.innerHTML = `<strong>${esc(STRINGS.ANALYZER.TIMELINE_TOOLTIP_ELAPSED_LABEL)}</strong> ${esc(formatMMSS(nearest.x))}<br>`
        + `<strong>${esc(STRINGS.ANALYZER.TIMELINE_TOOLTIP_TIMESTAMP_LABEL)}</strong> ${esc(formatGameTime(nearest.rawX))}<br>`
        + `<span style="color:${nearest.color};"><strong>${esc(nearest.label)}:</strong> ${nearest.y}</span>`;
    } else {
      tooltip.style.display = 'none';
    }
  });
  canvas.addEventListener('mouseleave', () => { tooltip.style.display = 'none'; });
}

// ── Kill Map (#448) ───────────────────────────────────────────────────────────

// One overview lookup per demo, shared by every visit to the tab: it reads and
// base64-encodes an image, so it is not redone on each render.
let overviewLookup = { key: null, promise: null };

function overviewForReport(r) {
  const key = `${r.file_path}|${r.demo_info.map_name}`;
  if (overviewLookup.key !== key) {
    const gamePath = document.querySelector('#hl-path-input')?.value?.trim() || '';
    overviewLookup = { key, promise: host.loadMapOverview(gamePath, r.file_path, r.demo_info.map_name) };
  }
  return overviewLookup.promise;
}

function renderKillMapTab(container) {
  const r = report;
  const st = r.state;
  const kills = st.kill_positions || [];
  const isPov = r.demo_info.demo_type !== 'HLTV';

  container.innerHTML = `
    <h3 class="analyzer-heading">${esc(STRINGS.ANALYZER.KILL_MAP_TITLE)}</h3>
    ${isPov ? `<p class="analyzer-note">${esc(STRINGS.ANALYZER.KILL_MAP_POV_NOTE)}</p>` : ''}
    <div id="analyzer-killmap-area"><p class="analyzer-empty">${esc(STRINGS.ANALYZER.KILL_MAP_LOADING)}</p></div>
    <h3 class="analyzer-heading">${esc(STRINGS.ANALYZER.ENGAGEMENT_TITLE)}</h3>
    <p class="analyzer-note">${esc(STRINGS.ANALYZER.ENGAGEMENT_EXPLAINER)}</p>
    ${engagementTable(kills)}`;

  if (kills.length === 0) {
    container.querySelector('#analyzer-killmap-area').innerHTML = `<p class="analyzer-empty">${esc(STRINGS.ANALYZER.KILL_MAP_NO_KILLS)}</p>`;
    return;
  }

  overviewForReport(r).then((overview) => {
    // The user may have moved on while the image loaded.
    if (report !== r || activeSubTab !== 'kill-map') return;
    const area = container.querySelector('#analyzer-killmap-area');
    if (!area) return;
    if (!overview) {
      area.innerHTML = `<p class="analyzer-empty">${esc(STRINGS.ANALYZER.killMapNoOverview(r.demo_info.map_name))}</p>`;
      return;
    }
    drawKillMap(area, overview, kills, st);
  });
}

function drawKillMap(area, overview, kills, st) {
  const names = new Map((st.players || []).map((p) => [p.id, p.name]));
  const nameOf = (id) => (id && names.get(id)) || STRINGS.ANALYZER.KILL_MAP_UNKNOWN_PLAYER;
  const alliesTeam = st.allies_are_british ? 'British' : 'Allies';
  const placed = kills.filter((k) => k.victim_origin);

  area.innerHTML = `
    <div class="analyzer-timeline-legend">
      <span><span class="legend-swatch" style="background:${teamColor(alliesTeam)};"></span>${esc(STRINGS.ANALYZER.killMapDiedLegend(teamLabel(alliesTeam, st.allies_are_british)))}</span>
      <span><span class="legend-swatch" style="background:${teamColor('Axis')};"></span>${esc(STRINGS.ANALYZER.killMapDiedLegend(STRINGS.ANALYZER.AXIS_LABEL))}</span>
      <span>${esc(STRINGS.ANALYZER.killMapCoverage(placed.length, kills.length))}</span>
    </div>
    <div class="analyzer-killmap">
      <img alt="${esc(STRINGS.ANALYZER.KILL_MAP_TITLE)}" />
      <div class="analyzer-timeline-tooltip" style="display:none;"></div>
    </div>`;

  const wrap = area.querySelector('.analyzer-killmap');
  const img = wrap.querySelector('img');
  const tooltip = wrap.querySelector('.analyzer-timeline-tooltip');
  img.addEventListener('load', () => {
    // The SVG uses the image's own pixels as its coordinates, so markers stay
    // on their spot at any size the image is shown.
    const w = img.naturalWidth || 1024;
    const h = img.naturalHeight || 768;
    const radius = Math.max(4, w / 180);
    const circles = placed.map((k, i) => {
      const { u, v } = worldToOverview(k.victim_origin, overview.placement);
      return `<circle data-i="${i}" cx="${(u * w).toFixed(1)}" cy="${(v * h).toFixed(1)}" r="${radius.toFixed(1)}" fill="${teamColor(k.victim_team)}" />`;
    }).join('');
    wrap.insertAdjacentHTML('beforeend', `<svg viewBox="0 0 ${w} ${h}">${circles}</svg>`);

    const svg = wrap.querySelector('svg');
    svg.addEventListener('mouseover', (e) => {
      const i = e.target?.dataset?.i;
      if (i === undefined) return;
      const k = placed[Number(i)];
      const killer = k.killer ? nameOf(k.killer) : null;
      const rows = [`<strong>${esc(STRINGS.ANALYZER.killMapTooltip(nameOf(k.victim), killer, weaponName(k.weapon)))}</strong>${k.teamkill ? ` (${esc(STRINGS.ANALYZER.KILL_MAP_TEAMKILL_TAG)})` : ''}`];
      if (typeof k.distance === 'number') {
        rows.push(`${esc(STRINGS.ANALYZER.KILL_MAP_TOOLTIP_DISTANCE_LABEL)} ${esc(STRINGS.ANALYZER.metres(unitsToMetres(k.distance)))}`);
      }
      rows.push(`${esc(STRINGS.ANALYZER.KILL_MAP_TOOLTIP_TIME_LABEL)} ${esc(formatGameTime(durSecs(k.time.viewdemo_offset)))}`);
      tooltip.innerHTML = rows.join('<br>');
      const box = wrap.getBoundingClientRect();
      const dot = e.target.getBoundingClientRect();
      tooltip.style.display = 'block';
      tooltip.style.left = `${Math.min(dot.right - box.left + 8, box.width - 220)}px`;
      tooltip.style.top = `${Math.max(dot.top - box.top - 10, 0)}px`;
    });
    svg.addEventListener('mouseout', (e) => {
      if (e.target?.dataset?.i !== undefined) tooltip.style.display = 'none';
    });
  }, { once: true });
  img.src = overview.image_data_url;
}

function engagementTable(kills) {
  const rows = engagementByWeapon(kills);
  const overall = engagementOverall(kills);
  if (!overall) return `<p class="analyzer-empty">${esc(STRINGS.ANALYZER.NO_ENGAGEMENT_DATA)}</p>`;
  const m = (units) => esc(STRINGS.ANALYZER.metres(unitsToMetres(units)));
  const row = (label, r, bold) => `
    <tr${bold ? ' style="font-weight:600;"' : ''}>
      <td>${esc(label)}</td>
      <td style="text-align:right;">${r.count}</td>
      <td style="text-align:right;">${m(r.average)}</td>
      <td style="text-align:right;">${m(r.longest)}</td>
    </tr>`;
  return `
    <div class="table-wrapper">
      <table class="analyzer-table">
        <thead><tr><th>${STRINGS.ANALYZER.COL_WEAPON}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_KILLS_MEASURED}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_AVERAGE_DISTANCE}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_LONGEST_DISTANCE}</th></tr></thead>
        <tbody>
          ${rows.map((r) => row(weaponName(r.weapon), r, false)).join('')}
          ${row(STRINGS.ANALYZER.ALL_WEAPONS_LABEL, overall, true)}
        </tbody>
      </table>
    </div>`;
}

// ── 6. Rounds ─────────────────────────────────────────────────────────────────

function renderRoundsTab(container) {
  const rounds = report.state.rounds || [];
  const completed = rounds.filter((r) => r.Completed).map((r) => r.Completed);
  const began = recordingBegan(report.state);
  let matchDurationSecs = 0;

  const rows = completed.map((r, i) => {
    const { startSecs, lengthSecs: roundDurSecs } = clockSpan(r.start_time, r.end_time, began);
    matchDurationSecs += roundDurSecs;

    let winnerCell = '', killsCell = '', color = '#ffffff';
    if (r.winner_stats) {
      const [team, kills] = r.winner_stats;
      color = teamColor(team === 'Allies' && report.state.allies_are_british ? 'British' : team);
      winnerCell = esc(teamLabel(team, report.state.allies_are_british));
      killsCell = String(kills);
    }
    return `
      <tr>
        <td><div style="width:10px;height:10px;border-radius:2px;background:${color};"></div></td>
        <td>${i + 1}</td>
        <td>${formatDuration(startSecs)}</td>
        <td>${formatDuration(roundDurSecs)}</td>
        <td>${winnerCell}</td>
        <td style="text-align:right;">${killsCell}</td>
      </tr>`;
  }).join('');

  container.innerHTML = `
    <h3 class="analyzer-heading">${STRINGS.ANALYZER.ROUNDS_TITLE}</h3>
    <div class="table-wrapper">
      <table class="analyzer-table">
        <thead><tr><th></th><th>${STRINGS.ANALYZER.COL_ROUND_NUM}</th><th>${STRINGS.ANALYZER.COL_START_TIME}</th><th>${STRINGS.ANALYZER.COL_DURATION}</th><th>${STRINGS.ANALYZER.COL_WINNER}</th><th style="text-align:right;">${STRINGS.ANALYZER.COL_KILLS_BY_WINNER}</th></tr></thead>
        <tbody>
          ${rows || `<tr><td colspan="6" class="table-empty">${STRINGS.ANALYZER.NO_COMPLETED_ROUNDS}</td></tr>`}
          <tr class="analyzer-total-row"><td></td><td></td><td></td><td>${formatDuration(matchDurationSecs)}</td><td></td><td></td></tr>
        </tbody>
      </table>
    </div>`;
}

// ── 7. Chat Log ───────────────────────────────────────────────────────────────

// Categorizes a System chat message the same way dev's chat.rs does, from
// its raw system_token string — used to drive the 4 system-log checkboxes.
function systemMessageCategory(m) {
  if (!m.system_token) return 'other';
  const t = m.system_token.toLowerCase();
  if (t.includes('connect') || t.includes('join_game') || t.includes('joined_game') || t.includes('kick') || t.includes('disconnect')) return 'join_leave';
  if (t.includes('joined_team') || t.includes('team')) return 'team_change';
  if (t.includes('score') || t.includes('capture') || t.includes('cap') || t.includes('reinforce')) return 'gameplay';
  return 'other';
}

const SYSTEM_KEYWORD_STYLES = [
  { patterns: ['allies', 'allied'], color: '#228b22' },
  { patterns: ['axis'], color: '#b22222' },
  { patterns: ['spectators', 'spectator', 'spec'], color: '#dddd00' },
];

// Colors team-name keywords inline within an already-translated system
// message, matching dev's earliest-match scan in render_system_message.
function colorSystemMessage(text) {
  const baseColor = '#b4dcdc';
  let remainder = text;
  let out = '';
  while (remainder.length > 0) {
    const lower = remainder.toLowerCase();
    let earliest = null;
    for (const style of SYSTEM_KEYWORD_STYLES) {
      for (const pattern of style.patterns) {
        const idx = lower.indexOf(pattern);
        if (idx !== -1 && (!earliest || idx < earliest.idx)) {
          earliest = { idx, len: pattern.length, color: style.color };
        }
      }
    }
    if (!earliest) {
      out += `<span style="color:${baseColor};font-style:italic;">${esc(remainder)}</span>`;
      break;
    }
    if (earliest.idx > 0) {
      out += `<span style="color:${baseColor};font-style:italic;">${esc(remainder.slice(0, earliest.idx))}</span>`;
    }
    out += `<span style="color:${earliest.color};font-style:italic;">${esc(remainder.slice(earliest.idx, earliest.idx + earliest.len))}</span>`;
    remainder = remainder.slice(earliest.idx + earliest.len);
  }
  return out;
}

function renderChatTab(container) {
  container.innerHTML = `
    <h3 class="analyzer-heading">${STRINGS.ANALYZER.CHAT_HEADING}</h3>
    <div class="analyzer-toolbar" style="flex-wrap:wrap;gap:10px;">
      <button type="button" id="chat-select-all">${STRINGS.ANALYZER.SELECT_ALL_BUTTON}</button>
      <button type="button" id="chat-clear-all">${STRINGS.ANALYZER.CLEAR_ALL_BUTTON}</button>
    </div>
    <div class="analyzer-toolbar" style="flex-wrap:wrap;gap:10px;">
      <label><input type="checkbox" id="chat-filter-mm1" ${chatFilters.showMm1 ? 'checked' : ''}/> ${STRINGS.ANALYZER.ALL_CHAT_LABEL}</label>
      <label><input type="checkbox" id="chat-filter-mm2" ${chatFilters.showMm2 ? 'checked' : ''}/> ${STRINGS.ANALYZER.TEAM_CHAT_LABEL}</label>
      <span class="text-muted">|</span>
      <label><input type="radio" name="chat-status" id="chat-status-all" ${chatFilters.status === 'All' ? 'checked' : ''}/> ${STRINGS.ANALYZER.STATUS_ALL}</label>
      <label><input type="radio" name="chat-status" id="chat-status-alive" ${chatFilters.status === 'Alive' ? 'checked' : ''}/> ${STRINGS.ANALYZER.STATUS_ALIVE}</label>
      <label><input type="radio" name="chat-status" id="chat-status-dead" ${chatFilters.status === 'Dead' ? 'checked' : ''}/> ${STRINGS.ANALYZER.STATUS_DEAD}</label>
    </div>
    <div class="analyzer-toolbar" style="flex-wrap:wrap;gap:10px;">
      <label>${STRINGS.ANALYZER.TEAM_LABEL}
        <select id="chat-filter-team">
          ${[
            ['All', STRINGS.ANALYZER.TYPE_ALL],
            ['Allies', STRINGS.ANALYZER.ALLIES_LABEL],
            ['British', STRINGS.ANALYZER.BRITISH_LABEL],
            ['Axis', STRINGS.ANALYZER.AXIS_LABEL],
            ['Spectators', STRINGS.ANALYZER.SPECTATORS_LABEL],
          ].map(([value, label]) => `<option value="${value}" ${chatFilters.team === value ? 'selected' : ''}>${label}</option>`).join('')}
        </select>
      </label>
    </div>
    <div class="analyzer-toolbar" style="flex-wrap:wrap;gap:10px;">
      <span class="text-muted">${STRINGS.ANALYZER.SYSTEM_LOGS_LABEL}</span>
      <label><input type="checkbox" id="chat-filter-joins" ${chatFilters.showJoins ? 'checked' : ''}/> ${STRINGS.ANALYZER.JOINS_LEAVES_LABEL}</label>
      <label><input type="checkbox" id="chat-filter-teams" ${chatFilters.showTeams ? 'checked' : ''}/> ${STRINGS.ANALYZER.TEAM_CHANGES_LABEL}</label>
      <label><input type="checkbox" id="chat-filter-gameplay" ${chatFilters.showGameplay ? 'checked' : ''}/> ${STRINGS.ANALYZER.GAMEPLAY_LABEL}</label>
      <label><input type="checkbox" id="chat-filter-othersys" ${chatFilters.showOtherSys ? 'checked' : ''}/> ${STRINGS.ANALYZER.OTHER_SYSTEM_LABEL}</label>
      <input type="text" id="chat-filter-search" placeholder="${STRINGS.ANALYZER.SEARCH_SENDER_TEXT_PLACEHOLDER}" value="${esc(chatFilters.search)}" style="flex:1;min-width:150px;" />
    </div>
    <div id="chat-log-list" class="analyzer-chat-log"></div>`;

  container.querySelector('#chat-select-all').addEventListener('click', () => {
    Object.assign(chatFilters, { showMm1: true, showMm2: true, status: 'All', team: 'All', showJoins: true, showTeams: true, showGameplay: true, showOtherSys: true });
    renderChatTab(container);
  });
  container.querySelector('#chat-clear-all').addEventListener('click', () => {
    Object.assign(chatFilters, { showMm1: false, showMm2: false, showJoins: false, showTeams: false, showGameplay: false, showOtherSys: false });
    renderChatTab(container);
  });

  container.querySelector('#chat-filter-mm1').addEventListener('change', (e) => { chatFilters.showMm1 = e.target.checked; renderChatLogList(); });
  container.querySelector('#chat-filter-mm2').addEventListener('change', (e) => { chatFilters.showMm2 = e.target.checked; renderChatLogList(); });
  container.querySelector('#chat-status-all').addEventListener('change', () => { chatFilters.status = 'All'; renderChatLogList(); });
  container.querySelector('#chat-status-alive').addEventListener('change', () => { chatFilters.status = 'Alive'; renderChatLogList(); });
  container.querySelector('#chat-status-dead').addEventListener('change', () => { chatFilters.status = 'Dead'; renderChatLogList(); });
  container.querySelector('#chat-filter-team').addEventListener('change', (e) => { chatFilters.team = e.target.value; renderChatLogList(); });
  container.querySelector('#chat-filter-joins').addEventListener('change', (e) => { chatFilters.showJoins = e.target.checked; renderChatLogList(); });
  container.querySelector('#chat-filter-teams').addEventListener('change', (e) => { chatFilters.showTeams = e.target.checked; renderChatLogList(); });
  container.querySelector('#chat-filter-gameplay').addEventListener('change', (e) => { chatFilters.showGameplay = e.target.checked; renderChatLogList(); });
  container.querySelector('#chat-filter-othersys').addEventListener('change', (e) => { chatFilters.showOtherSys = e.target.checked; renderChatLogList(); });
  container.querySelector('#chat-filter-search').addEventListener('input', (e) => { chatFilters.search = e.target.value; renderChatLogList(); });

  renderChatLogList();
}

function renderChatLogList() {
  const listEl = document.querySelector('#chat-log-list');
  if (!listEl) return;
  const messages = report.state.chat_messages || [];
  const search = chatFilters.search.toLowerCase();

  const filtered = messages.filter((m) => {
    if (m.chat_type === 'System') {
      const cat = systemMessageCategory(m);
      if (cat === 'join_leave' && !chatFilters.showJoins) return false;
      if (cat === 'team_change' && !chatFilters.showTeams) return false;
      if (cat === 'gameplay' && !chatFilters.showGameplay) return false;
      if (cat === 'other' && !chatFilters.showOtherSys) return false;
    } else {
      if (m.chat_type === 'Mm1' && !chatFilters.showMm1) return false;
      if (m.chat_type === 'Mm2' && !chatFilters.showMm2) return false;
      if (chatFilters.status === 'Alive' && m.sender_dead) return false;
      if (chatFilters.status === 'Dead' && !m.sender_dead) return false;
      if (chatFilters.team !== 'All') {
        const t = m.sender_team;
        const matchesTeam = t === chatFilters.team
          || (chatFilters.team === 'Allies' && t === 'British')
          || (chatFilters.team === 'British' && t === 'Allies');
        if (!matchesTeam) return false;
      }
    }
    if (search) {
      const hay = `${m.sender_name || ''} ${m.text || ''}`.toLowerCase();
      if (!hay.includes(search)) return false;
    }
    return true;
  });

  if (filtered.length === 0) {
    listEl.innerHTML = `<p class="analyzer-empty">${STRINGS.ANALYZER.NO_MESSAGES_MATCH_FILTERS}</p>`;
    return;
  }

  listEl.innerHTML = filtered.map((m) => {
    const time = formatGameTime(durSecs(m.time.viewdemo_offset));
    const deadBadge = m.sender_dead ? `<span style="color:#dc3232;">${STRINGS.ANALYZER.CHAT_DEAD_BADGE}</span> ` : '';
    let body;
    if (m.chat_type === 'System') {
      body = `<span style="color:#c89650;">${STRINGS.ANALYZER.CHAT_SYSTEM_TAG}</span> ${colorSystemMessage(m.text)}`;
    } else {
      const teamBadge = m.chat_type === 'Mm2' ? `<span style="color:${teamColor(m.sender_team)};">${STRINGS.ANALYZER.CHAT_TEAM_BADGE}</span> ` : '';
      body = `${teamBadge}<span style="color:${teamColor(m.sender_team)};font-weight:600;">${esc(m.sender_name || STRINGS.ANALYZER.CHAT_SENDER_UNKNOWN)}:</span> ${esc(m.text)}`;
    }
    return `<div class="analyzer-chat-row" tabindex="-1"><span class="chat-timestamp">[${time}]</span> ${deadBadge}${body}</div>`;
  }).join('');
}
