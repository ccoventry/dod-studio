# DoD Studio's VEGAS scripts

DoD Studio ships VEGAS Pro scripts for editing captured highlights. **Add Scripts to VEGAS…** on the Render tab puts the ones you pick into VEGAS's script menu, and says when a copy there is older than the one this version of Studio ships (#2067, #1928).

Compatibility: VEGAS Pro 14 or newer (the scripts use `ScriptPortal.Vegas`). Sony Vegas 13 and older can't run them. Tested on VEGAS Pro 21.

## The scripts

| Script | What it does | More |
|---|---|---|
| **DoD Studio Nameplates** | Puts each player's nameplate on a track above their clips, from the clip list **Export VEGAS EDL…** saves beside the EDL. Select the clips first, or none for every clip. | [`vegas_nameplates.md`](vegas_nameplates.md) |
| **DoD Studio Relink Clips** | Points a VEGAS project's clips at their moved or renamed videos and keeps your edit, from the list **Export VEGAS Relink List…** saves. | [`vegas_relink.md`](vegas_relink.md) |

More scripts will join this list; each gets a row here and in the window.

## Adding them to VEGAS

1. Render tab > **Add Scripts to VEGAS…** (next to **Find Moved Videos**). The window lists every script, each with a tick box and the state of its copy in your `Documents\Vegas Script Menu` folder (your real Documents folder, so a OneDrive-redirected one works):
   - **Installed**: the copy there is this version's.
   - **Out of date**: the copy there isn't this version's. An older DoD Studio put it there, or it was changed by hand. VEGAS keeps running that copy until you install this one over it.
   - **Not installed**: no copy there.
2. Tick the scripts you want (**Select all** ticks every one). The window starts with the out-of-date ones ticked, or every script the first time.
3. Click **Install**. Studio copies the ticked scripts (and their menu icons, when a script has one) into the folder, making it if it isn't there, and replaces the copies of those scripts there. Nothing else in the folder is touched: not your own scripts, and not the scripts you left unticked.
4. In VEGAS use Tools > Scripting > **Rescan Script Menu Folder**, then pick the scripts from Tools > Scripting.

When a copy in the folder is out of date or has an old copy beside it, the Render tab shows a ⚠ mark with a count next to the button. Hover over it for what it means.

## Old copies under earlier names

When a script is renamed, VEGAS still lists the copy under its old name as a script of its own, and running it runs the old version. The window lists such a copy under its script as **Old copy:** with its file name, and a **Send to Recycle Bin** button. Only that click removes it: the copy and its icon go to the Recycle Bin, where you can get them back, and nothing else is touched. Studio only ever offers this for an earlier name of one of its own scripts, never for any other file.

## By hand

Without the app, copy the `.cs` files (and any `.cs.png` icon beside them) from the repo's `vegas` folder into `Documents\Vegas Script Menu` yourself, then rescan in VEGAS. Or run a script once with Tools > Scripting > **Run Script…** and pick its `.cs` file.

## For contributors

The list of scripts is `native/src/vegas/catalogue.rs`: an id, the file name after the shared prefix, and any earlier file names. Every script's file name starts with the catalogue's one prefix (`DoD Studio ` today); a new prefix, square brackets and all (`[DoD Studio] `), is changed there, with the old one moved to its past prefixes so copies under it show as old copies. A new script is one entry there, its `.cs` (and `.cs.png`) in `vegas/`, one resource line per file in `studio/src-tauri/tauri.conf.json` (never a `*` pattern: Tauri reads one as a glob, where `[DoD Studio]` matches a single letter), and its title and description in `studio/src/strings/vegas_scripts.js`. `source-checks/tests/vegas_catalogue.rs` checks all four agree. In PowerShell, pass such a name with `-LiteralPath`, for the same reason.
