// file_menu.js
// The right-click menu of a file or a folder that a page names (#1111): a
// take, a finished video, Blender's results, a saved overview, the folders in
// Configuration. A page marks what it shows with `markFile`.

import { copyText } from './copy_text.js';
import { logFrontendEvent, playVideo, revealInExplorer } from './ipc_bridge.js';
import { fileNameOf, shownPath } from './path_display.js';
import { startRowMenu } from './row_menu.js';
import { STRINGS } from './strings.js';

const S = STRINGS.FILE_MENU;

// What play_video takes: native's VIDEO_EXTENSIONS (hlcr/clip_id/relink.rs).
const VIDEO = /\.(mov|mp4|avi|mkv|m4v)$/i;

/** Marks `node` as the row of the file or folder at `path`; no path, no menu. A row
 *  with no button in it says `isTabStop`, so the keys can reach its menu. */
export function markFile(node, path, { isTabStop = false } = {}) {
  if (path) node.dataset.filePath = path;
  else delete node.dataset.filePath;
  if (path && isTabStop) node.tabIndex = 0;
  else if (isTabStop) node.removeAttribute('tabindex');
}

/** The items for the file or folder at `path`; only a video can be played. */
export function fileMenuItems(path, { play, reveal, copy }) {
  return [
    VIDEO.test(path) && { label: S.PLAY, title: S.PLAY_TITLE, onSelect: () => play(path) },
    { label: S.SHOW_IN_FOLDER, onSelect: () => reveal(path) },
    { label: STRINGS.CONTEXT_MENU.COPY_PATH, onSelect: () => copy(path) },
  ];
}

/* The IPC wrappers already toast and log a failure. */
const act = {
  play: (path) => playVideo(path).catch(() => {}), // play_video.rs logs it
  reveal: (path) => revealInExplorer(path)
    .then(() => logFrontendEvent(STRINGS.CONTEXT_MENU.openFolderLog(path)))
    .catch(() => {}), // it already toasts and logs the failure
  copy: (path) => copyText(path, STRINGS.CONTEXT_MENU.WHAT_PATH, S.copiedLog(path)),
};

const menuOf = (path) => {
  const shown = shownPath(path);
  return { label: STRINGS.CONTEXT_MENU.label(fileNameOf(shown) || shown), items: fileMenuItems(shown, act) };
};

/** Gives what `markFile` marked in `container`, or `container` itself, its menu. */
export function startFileMenu(container) {
  startRowMenu(container, '[data-file-path]', ({ dataset: { filePath } }) => (filePath ? menuOf(filePath) : null));
}

/** The same for a list_editor.js list of folders: a row's folder is what its box
 *  says now. The box itself keeps its own right click, which is about its text. */
export function startFolderListMenu(container) {
  startRowMenu(container, '.list-editor-row', (row) => {
    const path = row.querySelector('.list-editor-field').value.trim();
    return path ? menuOf(path) : null;
  });
}
