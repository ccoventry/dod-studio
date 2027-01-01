// same_drive_warning.js
// The lines of the Capture and Render settings' same-drive warning (#2056),
// apart from the page so they can be tested: config_wiring.js draws them
// under each folder list. Each folder is on the drive its files land on, past
// a junction, and the newest ask for a list wins, so a slow answer never
// overwrites the lines of a later change.

import { captureFolderDrives } from './ipc_bridge.js';
import { folderDrives, sameDriveFolders } from './setup_checklist.js';
import { STRINGS } from './strings.js';

/** How many asks of each kind have started, so a slow one can tell. */
const asked = { captures: 0, clips: 0 };

/** The warning's lines for `paths`: one for each folder on the same drive as
 *  one above it, the drive being the one captureFolderDrives names for it, or
 *  the path's own letter when that call fails. `kind` is 'captures' or
 *  'clips'; each counts its own asks. Resolves null when a later ask of the
 *  same kind started before this one's drives came back, as that one draws
 *  instead. Never rejects. */
export async function sameDriveLines(paths, kind = 'captures') {
  const mine = ++asked[kind];
  const folders = await folderDrives(paths, captureFolderDrives);
  if (mine !== asked[kind]) return null;
  return sameDriveFolders(folders).map((r) => STRINGS.SETUP.sameDrive(r.path, r.drive, r.first));
}
