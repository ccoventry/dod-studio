// roll_floors.js
// Says when the pre-roll or post-roll is shorter than this capture needs.
//
// The rolls used to be taste. They are load-bearing now: playback returns to
// real time one pre-roll before recording, so the audio resync, the stopsound
// flush, the decal sweep's lead and any Scheduled Command's offset all have to
// fit inside it — and anything that does not fit runs while the engine is still
// fast-forwarding with its audio buffers unflushed.
//
// Advice, not a clamp. The terms are knowable but the engine's audio guidance is
// a 2-4s range rather than a constant, and whether the decal burst itself needs
// real-time playback is unverified. A number derived partly from an unknown has
// no business overwriting what someone chose.

import { getRollFloors } from './ipc_bridge.js';
import { STRINGS } from './strings.js';
import { refreshAfterTyping } from './input_refresh.js';
import { effectiveSettings } from './project_settings.js';
import { escapeHtml } from './html.js';

/// Supplies the Scheduled Commands, which capture_pane.js owns, as the settings
/// file holds them. Read at check time rather than captured, since the list is
/// edited live.
let getCustomCommands = () => [];

function bannerEl() {
  return document.querySelector('#roll-floor-banner');
}

let checkGeneration = 0;

/** Re-check the rolls against what the current configuration needs. */
export async function refreshRollFloors() {
  const el = bannerEl();
  if (!el) return;

  const preRoll = parseFloat(document.querySelector('#config-pre-roll')?.value) || 0;
  const postRoll = parseFloat(document.querySelector('#config-post-roll')?.value) || 0;
  const decalFlush = document.querySelector('#config-decal-flush')?.checked ?? false;
  // The open project's own over the form's (#1085): what a batch runs with.
  const own = effectiveSettings({
    record_start_lead: parseFloat(document.querySelector('#config-record-start-lead')?.value) || 0,
    record_stop_trail: parseFloat(document.querySelector('#config-record-stop-trail')?.value) || 0,
    custom_commands: getCustomCommands() || [],
  });
  const customCommands = own.custom_commands
    .filter((c) => c?.command?.trim())
    .map((c) => ({
      command: c.command.trim(),
      offset_seconds: Number(c.offset_seconds) || 0,
      relation: c.relation === 'After' ? 'After' : 'Before',
    }));

  // Only the latest check's answer is drawn: typing can start one before the
  // last comes back (#535).
  const generation = ++checkGeneration;
  const report = await getRollFloors({
    preRoll,
    postRoll,
    recordStartLead: own.record_start_lead,
    recordStopTrail: own.record_stop_trail,
    decalFlush,
    customCommands,
  });
  if (!report || generation !== checkGeneration) return;

  // Each line is tooShort's own markup; the backend's binding text goes in
  // escaped, as everything put through innerHTML is (#2157).
  const problems = [];
  if (report.preRoll < report.preRollFloor) {
    problems.push(
      STRINGS.ROLLS.tooShort('Pre-roll', report.preRoll, report.preRollFloor, escapeHtml(report.preRollBinding))
    );
  }
  if (report.postRoll < report.postRollFloor) {
    problems.push(
      STRINGS.ROLLS.tooShort('Post-roll', report.postRoll, report.postRollFloor, escapeHtml(report.postRollBinding))
    );
  }

  if (problems.length === 0) {
    el.hidden = true;
    el.innerHTML = '';
    return;
  }

  el.hidden = false;
  el.style.cssText =
    'margin: 0 0 10px; padding: 10px 12px; border: 1px solid var(--warn-note-border); ' +
    'border-radius: 4px; background: var(--warn-note-bg); color: var(--warn-note-text); font-size: 12px;';
  el.innerHTML = `
    <strong>${STRINGS.ROLLS.BANNER_TITLE}</strong>
    <ul style="margin:6px 0 6px 18px; padding:0;">
      ${problems.map((p) => `<li>${p}</li>`).join('')}
    </ul>
    <div style="opacity:.8">${STRINGS.ROLLS.ADVICE}</div>`;
}

/**
 * Wire the check to everything that can move a floor: the two roll inputs, and
 * the decal flush switch (its lead is one of the terms). The Scheduled Command
 * list is the fourth term — capture_pane.js calls `refreshRollFloors` when that
 * list changes, since it owns it.
 */
export function initRollFloors(customCommandSource) {
  if (typeof customCommandSource === 'function') getCustomCommands = customCommandSource;
  ['#config-pre-roll', '#config-post-roll', '#config-decal-flush',
   '#config-record-start-lead', '#config-record-stop-trail'].forEach((sel) => {
    // Not only on 'change', which an undo (Ctrl+Z) never fires until blur (#535).
    refreshAfterTyping(document.querySelector(sel), refreshRollFloors);
  });
  refreshRollFloors();
}
