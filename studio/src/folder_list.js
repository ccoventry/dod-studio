// folder_list.js
// A list of folders on a page: added with the native picker (never typed),
// each with a Remove and an optional note beside it (free space, "Not
// connected"). The Backups tab has two (#1331).

import { addFolders } from './audit_duplicates.js';
import { pickPath } from './pick_path.js';

/**
 * @param {object} list
 *   listEl, addBtn  the `<ul>` and the Add button;
 *   field, dialogTitle  the picker's id (PICK_FIELDS) and title;
 *   text  { EMPTY, REMOVE, REMOVE_TITLE, removeLabel(folder) };
 *   getFolders()  the folders now; onChange(folders)  after an add or a remove;
 *   noteFor(folder)  { text, title, warn } beside a folder, or null.
 * @returns {{ render: Function, setLocked: Function }}
 */
export function createFolderList({
  listEl, addBtn, field, dialogTitle, text, getFolders, onChange, noteFor = () => null,
}) {
  let locked = false;

  function row(folder) {
    const li = document.createElement('li');
    const name = document.createElement('span');
    name.className = 'audit-folder-path';
    name.textContent = folder;
    li.append(name);
    const note = noteFor(folder);
    if (note) {
      const el = document.createElement('span');
      el.className = note.warn ? 'folder-note folder-note-warn' : 'folder-note';
      el.textContent = note.text;
      if (note.title) el.title = note.title;
      li.append(el);
    }
    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'audit-folder-remove';
    remove.textContent = text.REMOVE;
    remove.title = text.REMOVE_TITLE;
    remove.setAttribute('aria-label', text.removeLabel(folder));
    remove.dataset.folder = folder;
    remove.disabled = locked;
    remove.addEventListener('click', () => onChange(getFolders().filter((f) => f !== folder)));
    li.append(remove);
    return li;
  }

  function render() {
    const folders = getFolders();
    // The rows are made anew, so the one that had the focus gets it back.
    const focused = listEl.contains(document.activeElement) ? document.activeElement.dataset.folder : undefined;
    listEl.replaceChildren(...folders.map(row));
    if (!folders.length) {
      const li = document.createElement('li');
      li.className = 'text-muted';
      li.textContent = text.EMPTY;
      listEl.append(li);
    }
    addBtn.disabled = locked;
    if (focused !== undefined) {
      const again = [...listEl.querySelectorAll('button')].find((b) => b.dataset.folder === focused);
      (again ?? addBtn).focus();
    }
  }

  addBtn.addEventListener('click', async () => {
    try {
      const picked = await pickPath({ field, directory: true, multiple: true, title: dialogTitle });
      if (picked) onChange(addFolders(getFolders(), picked));
    } catch (err) {
      console.error('Error picking a folder:', err);
    }
  });

  return {
    render,
    /** Greys out Add and Remove while a job uses the folders. */
    setLocked(on) {
      locked = on;
      render();
    },
  };
}
