// strings/finish_needs.js: what "Finish clips automatically" (#440) says while
// FFmpeg or the export folder is missing: before a batch, in the capture
// summary strip, and after one.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';

const missingText = ({ ffmpeg, folder }) => [ffmpeg && 'FFmpeg', folder && 'an export folder'].filter(Boolean).join(' and ');

const setUpText = ({ ffmpeg, folder }) => [
  ffmpeg && 'Pick your ffmpeg.exe in Configuration → Paths (Help → Setup… has a link to get one).',
  folder && 'Add an export folder in Configuration → Render Settings.',
].filter(Boolean).join(' ');

export const FINISH_NEEDS_STRINGS = {
  // `needs` is finish_needs.js's: which of FFmpeg and the export folder is
  // missing, and `copy` for OBS clips kept as captured, which already are
  // videos and only miss the folder to be copied to.
  FINISH_NEEDS: {
    stripPart: (needs) => `Finish: needs ${missingText(needs)}`,
    status: (needs) => `Clips not ${needs.copy ? 'copied' : 'finished'} yet: Studio needs ${missingText(needs)}. Set it up, then use the Render tab.`,
    toast: (needs, clips) => {
      const captured = `${counted(clips, 'clip was', 'clips were')} captured, but not`;
      const [what, render] = needs.copy
        ? ['copied to an export folder', 'press Scan for Takes in the Render tab, tick Skip on each new row to keep it as recorded, and press Start Render Batch']
        : [`made into ${plural(clips, 'a finished video', 'finished videos')}`, 'press Scan for Takes and Start Render Batch in the Render tab'];
      return `${captured} ${what} yet: Studio needs ${missingText(needs)}. ${setUpText(needs)} Then ${render}. From the next batch on, Studio does this by itself.`;
    },
    SET_IT_UP: 'Set it up',
    LOOKING_STATUS: 'Finishing clips: looking for FFmpeg',
    lookFailedLog: (err) => `[finish] could not look for FFmpeg, so the clips are rendered as if it is there: ${err}`,
  },
};
