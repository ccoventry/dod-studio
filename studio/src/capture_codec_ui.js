// capture_codec_ui.js
// The Capture Codec picker on Configuration's Output Format tab: its hint, what
// a take in the picked codec is billed at, and the notice when a batch records
// in Ut Video after all (#1863). What a finished recording is lives in
// finished_recording.js, free of the page.

import { nvencBytesPerSecond, obsBytesPerSecond } from './capture_estimate.js';
import { recordsFinished } from './finished_recording.js';
import { numberField } from './number_field.js';

const picked = () => document.querySelector('#config-capture-codec')?.value;

/** The hint under Capture Codec: what recording finished clips means while
 *  HEVC (NVENC) is picked, else what is known of the lossless codecs. */
export function applyCaptureCodecUI() {
  const nvenc = picked() === 'hevc_nvenc';
  const show = (id, on) => {
    const hint = document.querySelector(id);
    if (hint) hint.style.display = on ? '' : 'none';
  };
  show('#capture-codec-nvenc-hint', nvenc);
  show('#capture-codec-lossless-hint', !nvenc);
}

/** What `recordsFinished` asks about the setup on the page. `lists` is
 *  `getCommandsState()`'s Initial and Scheduled Commands. */
export function codecSetup(mode, lists) {
  const commands = [...lists.init_commands, ...lists.custom_commands.map((c) => c.command)];
  return { mode, codec: picked(), commands };
}

/** Whether a batch started now records its clips finished, for the page's own
 *  settings. `lists` as `codecSetup`'s. */
export function pageRecordsFinished(lists) {
  return recordsFinished(codecSetup(document.querySelector('#config-capture-mode')?.value, lists));
}

/** What a second of a take is billed at, for the takes billed by their length
 *  rather than their frames: OBS's at its quality's rate (#1096), and one
 *  recorded in HEVC (NVENC) (#1863). `undefined` for any other. */
export function takeBytesPerSecond(setup, { width, height, captureFps }) {
  if (setup.mode === 'obs') {
    const quality = document.querySelector('#config-obs-recording-quality')?.value;
    const obsFps = numberField('#config-obs-capture-fps', 120, { integer: true, positive: true });
    return obsBytesPerSecond(quality, width, height, obsFps);
  }
  return recordsFinished(setup) ? nvencBytesPerSecond(width, height, captureFps) : undefined;
}

// The capture pane's setup can run again; one listener is enough.
let started = false;
// The notice on screen, about the batch that is running or ran last.
let notice = null;

/** Takes the last batch's notice down. */
export function clearCodecNotice() {
  notice?.remove();
  notice = null;
}

/** Says so when a batch set to HEVC (NVENC) records in Ut Video: the text is
 *  the backend's, which knows the setting that asked for it. `toast` gives the
 *  toast it put up. */
export function startCodecNotice({ listen, toast }) {
  if (started) return;
  started = true;
  listen('capture_codec_changed', (event) => {
    clearCodecNotice();
    notice = toast(event.payload) ?? null;
  })
    .catch((err) => console.error('Failed to register the capture codec listener:', err));
}
