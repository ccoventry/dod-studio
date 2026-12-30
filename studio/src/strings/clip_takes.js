// strings/clip_takes.js: the app's text for an open clip's takes and renders on the new
// look's Clips page (clip_takes_rows.js, clip_takes_table.js). What it shares with
// Highlight Details' list is CAPTURE_HISTORY's, in highlights.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted } from '../plural.js';

export const CLIP_TAKES_STRINGS = {
  CLIP_TAKES: {
    TITLE: 'Takes and renders',
    takes: (n) => counted(n, 'take', 'takes'),
    videos: (n) => counted(n, 'video', 'videos'),
    // The columns
    NAME: 'Name',
    DATE: 'Date',
    MADE_WITH: 'Made with',
    STATUS: 'Status',
    fps: (fps) => `${fps} fps`,
    // A take from before Studio kept its date, or its settings.
    NOT_SAVED: 'Not saved',
    // A take's status
    RENDERED: 'Rendered',
    NOT_RENDERED: 'Not rendered',
    TAKE_GONE: 'Take deleted',
    FOLDER_NOT_SAVED: 'Folder not saved',
    CHECKING: 'Checking…',
    NOT_CHECKED: 'Not checked',
    RENDER_AGAIN_TITLE: 'Makes a new video. The old one stays.',
    // A render that failed or was cut off has no file to name.
    NO_VIDEO: 'No video',
    VIDEO_GONE: 'Moved or deleted',
    KEPT: 'Kept as captured',
  },
};
