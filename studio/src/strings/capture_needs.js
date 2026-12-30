// strings/capture_needs.js: what the new look's Clips page asks for as its button is
// pressed, when a folder or HLAE is missing (capture_needs.js).
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted } from '../plural.js';

const NAMES = { hl: 'Half-Life', hlae: 'HLAE', captures: 'a capture folder', renders: 'a folder for finished clips' };

/** The missing steps as a sentence names them: "HLAE and a capture folder". */
export function namesOf(keys) {
  const names = keys.map((key) => NAMES[key]);
  return names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names[0];
}

export const CAPTURE_NEEDS_STRINGS = {
  CAPTURE_NEEDS: {
    TITLE_CAPTURE: 'Before Studio can capture',
    TITLE_RENDER: 'Before Studio can render',
    ROWS: {
      hlae: { label: 'HLAE', hint: 'The program that records the game. Pick its HLAE.exe.', button: 'Browse' },
      captures: { label: 'Where captures go', hint: 'Recordings are large, so pick a drive with a lot of room.', button: 'Add a folder' },
      renders: { label: 'Where finished clips go', hint: 'The videos Studio makes from the recordings.', button: 'Add a folder' },
    },
    CANCEL: 'Cancel',
    ONLY_CAPTURE: 'Only capture',
    ONLY_CAPTURE_TITLE: 'Turns rendering off for this and later batches. The menu beside the button turns it on again.',
    captureOne: 'Capture this clip',
    render: (n) => `Render ${counted(n, 'clip', 'clips')}`,
    asksFor: (keys) => `Studio asks for ${namesOf(keys)} first.`,
    askedLog: (keys) => `Clips: asked for ${namesOf(keys)} before starting.`,
  },
};
