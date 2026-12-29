# Relinking a VEGAS project after the clips moved (#1514)

A VEGAS project you are already editing points at each clip's file. Rename or move the clips afterwards (to sort them, or onto another drive) and VEGAS opens the project with every clip offline. Exporting a fresh EDL doesn't help: it builds a new timeline and loses the editing.

This swaps every moved or renamed clip on the existing project for its new file and keeps the edit: every event stays where it is, with its trims, speed, fades, effects and Pan/Crop, and the nameplates above stay too. It does what **Project Media > right-click > Replace** does by hand, for every clip at once.

## Steps

1. **Rename and move the clips** however you like.
2. In DoD Studio, open the project and click **Find Moved Videos** on the Render tab. It finds each video in its new place and points the project at it. Studio remembers where each one used to be.
3. **Save the project** (File > Save).
4. Click **Export VEGAS Relink List…** and save the list **beside your `.veg` project** (the script then finds it by itself; it also looks beside the clips, and asks for a list when it finds none it can use). The default name is `dod_highlights.relink.json`. Saving over the old list there is best. When it finds more than one it asks which to use (the newest is offered, every list shown with its date) and reads only that one, since an older list may be from before a later rename (#1526). The end box names every list it found but didn't read. A list made by a DoD Studio from before #1526 can't mark names two clips had: the script asks before changing anything (No, the default, stops; export the list again), and marks such a list "older format" in the which-list question.

   Clips moved before this Studio version kept old places: use **From a Project Backup…** instead and pick a copy of the project file saved before the move (Studio only reads it). Studio matches each render in the copy to the same render now and lists its old path. The list also gets the moves Studio remembered.
5. In VEGAS, **open the `.veg`**. When it says files are missing, choose to leave them offline (don't search).
6. Tools > Scripting > **[DoD Studio] Relink Clips** (after **Add Scripts to VEGAS…** on the Render tab and Tools > Scripting > Rescan Script Menu Folder; or Run Script… and pick `vegas/[DoD Studio] Relink Clips.cs`; before #2067 it was **DoD Studio Relink Clips**). VEGAS runs the copy in `Documents\Vegas Script Menu`, which a Studio update doesn't replace: after an update the Render tab marks the button when that copy is out of date, and **Add Scripts to VEGAS…** installs this version's over it ([`vegas_scripts.md`](vegas_scripts.md)). The end box names the script's revision.
7. Read the box at the end, check the clips, then **File > Save As** a new `.veg`. The script never saves; Ctrl+Z undoes every swap in one step. The box names up to 5 files per line; every name is written to `<project>.relink-report.txt` beside the `.veg` (overwritten by the next run).

### Renaming in more than one pass

**Run Find Moved Videos and save the Studio project after each rename pass, before the next one, whenever the VEGAS project was saved or got new clips in between.** Studio only knows the names it saw: a name a clip had only between two scans, saved into the `.veg`, can be mapped as another clip's, and nothing can catch it. When a later pass gives a clip a name another clip had before (R03 was one clip after the first pass and another after the second), or two clips swap names, a VEGAS clip at that name may be either video: it depends on when the project was last saved, which Studio can't know. So Studio never maps such a name (#1526). The list names it under `reused` with where each of those videos is now, Studio's toast counts them, and the script leaves those clips as they are and names them in the end box with both files, for you to check and, where one shows the wrong video, use Project Media > right-click > Replace. Every other path of those clips still maps straight to the clip's file now, so a project saved before the renames, or between them at a name only one clip had, relinks as usual. One exception: in a project saved between the passes, x at R02 belongs at R03, but the project's clip at R03 is the unsure one, so x is held too (swapping would merge x's and y's clips into one Project Media entry). Settle the R03 clip by hand, then run the script again. The same holds when a render is saved where an earlier render of another clip used to be, or over an older render of the same take: Studio never assumes the newer video replaces the older one.

### The box at the end

- how many media files were swapped, and how many already pointed at their new file;
- each media file left as it was because its name was more than one video's across the renames, with where each of them is now, a place no longer on disk marked "(not there)" (see above);
- each media file held because its new file is where another clip of the project is that was left as it was: swapping would merge the two clips into one Project Media entry, which no Replace by hand can split again. Settle the other clip first, then run the script again;
- each media file whose new place holds a file of another size than DoD Studio recorded for that video, including one already pointing at that place: it is another video, so the list is older than the last rename (lists from before #1526 have no sizes and skip this check);
- each new file that isn't there (its clip is left as it was): run Find Moved Videos again and export the list again. A clip offline at a place the list names as new is counted here too, never as already right: a stale list names the old places as new;
- each clip whose new file is a different length from the old one, with both lengths: a file that starts or ends somewhere else may no longer fit the edit's trims, so check them by eye;
- each file VEGAS couldn't swap, with its error;
- entries in Project Media used by no clip, the old ones the swaps left and any that were unused already: the script leaves them alone and never holds a swap for one. Remove them by hand (Project Media > Remove All Unused Media also removes any other unused media you kept there);
- each media file not on the list that is offline (music, images), by name;
- subclips, which the script leaves alone: a subclip follows its parent file's swap (seen in VEGAS 21), so check them after it;
- the relink lists it read and any it found but didn't read, with their dates, and a list made by an older DoD Studio (no `reused` field), which can't mark every name used by more than one video: export it again before trusting it for clips renamed more than once;
- the clip lists it updated, any with clips left off for the nameplate script (below), the script's revision and the VEGAS version;
- after any list was read, a reminder that DoD Studio only knows the names Find Moved Videos saw: a clip renamed more than once between two scans while the `.veg` was saved in between needs a check by eye.

Studio only maps a clip to the file that same render moved to. Capturing the same highlight again makes a new render, not a replacement of the older one, so Studio never swaps one for the other.

### The nameplate clip list

The script also updates the clip paths in each DoD Studio clip list (`*.dodstudio.json`, the nameplate script's) it finds beside the relink list, beside the project, in every project clip's folder and the new clips' folders, and in the folders above those (every place the nameplate script looks), so a later nameplate run works on the relinked edit. A clip there changes only where the project's own media would be swapped: one whose new file is missing or another video, or whose new file is where another clip of the list stays, keeps its path. A clip at a reused name, or one whose new file is at a reused name, keeps its `path` and has its nameplate set aside: `nameplate` becomes `nameplate_unsure`, so the nameplate script gives it no nameplate rather than another player's (the project's clip at that name may be either video, before and after you settle it), and its file name stays taken, so the nameplate script never picks another folder's clip of that name for it. The end box names each clip list with clips left off, on every run, counting those set aside by an earlier run. When every clip shows the right video and you have run this script for the last time, export the EDL again in DoD Studio for a fresh clip list, then run the nameplate script. It writes the new list in one step and keeps the old one byte for byte beside it (on a drive that can't replace a file in one step, it copies the old one first; a list it couldn't write, read-only or open elsewhere, is left as it was with no copy) (`….dodstudio.json.before-relink`, then `-2`, `-3`…). Ctrl+Z in VEGAS doesn't put these back: copy the `.before-relink` file back over the list to undo. A clip list somewhere else: move it next to the new clips (or re-export the EDL to write a fresh one).

### Older VEGAS

The script needs `Media.ReplaceWith`, which VEGAS Pro 21's scripting has (checked on 21.0.0.315). A VEGAS whose scripting lacks it shows a compile error when the script runs: relink by hand with Project Media > right-click > Replace, using the list as a guide.

## The relink list's format

For other scripts or editors. JSON, UTF-8, written by `studio/src/vegas_relink_map.js`:

```json
{
  "format": "dodstudio-relink-map",
  "version": 1,
  "moves": [
    { "from": "E:\\Unsorted\\dyelife_row11.mov", "to": "H:\\Movie\\Armory\\dyelife.mov", "why": "moved", "size_bytes": 1048576000 }
  ],
  "reused": [
    { "path": "H:\\Movie\\R03.mov", "could_be": ["H:\\Movie\\R03.mov", "H:\\Movie\\R04.mov"] }
  ]
}
```

- One line per old path that only one render ever had: it maps to where that render is now, never to a path another move starts from. Paths compare without case and with either slash.
- `why` is `moved`. A reader treats a missing or unknown `why` as a move.
- `reused` (#1526): each path more than one video had (a name reused across rename passes, two clips that swapped names, a render saved where another used to be), with `could_be`, where each of those videos is now. It is never in `moves`; a reader leaves a clip there as it is. Lists from before it lack the field; the script asks before using one, and then treats a path that is both a `from` and a `to` in that list as reused, whether it is on disk or not.
- Two lists that send the same path to different files make it reused too: the script never takes the newer list as right. Inside one list a path that is both a `from` and a `to` is reused as well, and a chain of moves is followed only from one list into another, through a file that is gone.
- `size_bytes` (#1526), when Studio knows it: the size of the video at `to`. The script swaps only when the file there has that size; a list without it skips the check.
- The format only grows: readers ignore fields they don't know, and `version` goes up only if a field changes meaning.

Studio keeps the old paths on each render in the project file (`takeRenders`, `moved_from: [...]`). Older Studio builds read and save a render's entry whole, so they keep the field.
