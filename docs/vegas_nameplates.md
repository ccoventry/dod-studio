# Nameplates in VEGAS Pro (#429)

Every highlight clip is one player's kills. This puts that player's nameplate picture (a PNG, for example their name with an outline) on its own video track above each of their clips in VEGAS Pro 21, lined up with the clip. It stays a separate event, so you can move, resize, fade or delete it per clip. VEGAS draws it at the project's resolution when it renders, so a large PNG stays sharp in a 4K render of 1440p footage.

Studio does not burn the nameplate into the clip. Burning it in, as an option for clips shared straight from Studio, is still to come (#429).

## 1. Pick a picture per player

Configuration > **Players**. Add each player (from the queue's demos, or by SteamID), then click **Pick a PNG…** in their **Nameplate** column and pick the picture. It can be anywhere on disk; Studio saves the path, not a copy, so leave the file where it is.

- A nameplate follows the player's SteamID, like **Use as**, so a player who changed names keeps one nameplate. A player added by name has no SteamID, so their Nameplate button is greyed out.
- A picture that has gone from where it was shows as `name.png (missing)`. Pick it again, or put the file back.
- × takes the nameplate off the row. The file itself stays.

## 2. Render, then export

Capture and render the highlights as usual. Then on the Render tab click **Export VEGAS EDL…** and save the EDL. Studio saves it as a `.txt` because VEGAS Pro's File > Import > EDL Text File dialog only lists `*.txt`. Studio writes two files:

- `dod_highlights.txt`: the finished renders, one after another (#110), in VEGAS's own EDL text format: a HUD-only render goes on its own video track above its clip (#1251).
- `dod_highlights.dodstudio.json`: the clip list. For each clip: its file, whose highlight it is (SteamID, the **Use as** name or else the in-game name) and that player's nameplate path.

The save dialog opens in the clips' folder (the one holding most of them, if they span several). Save the EDL there or in the folder above it, and the script finds the clip list by itself. Saving anywhere else makes it ask for the list with an Open dialog.

A clip gets no nameplate when its player has none set, when Studio doesn't know whose it is (a take captured before Studio kept track of takes, or a project that isn't loaded), or when one take holds two players' highlights.

## 3. Run the script in VEGAS

The script is [`vegas/[DoD Studio] Nameplates.cs`](../vegas/%5BDoD%20Studio%5D%20Nameplates.cs).

1. Put the clips on the timeline: File > Import > EDL Text File with the EDL (or drag the clips in yourself; the script goes by each clip's file, not its place). Studio's export is a `.txt`, so the dialog lists it. An `.edl` from another tool needs the dialog's file type switched to all files (or `*.*` typed in the file name box).
2. **Edit > Select None.** VEGAS leaves the first imported event selected, and the script works on the selected clips only when any are selected, so skipping this gives you one nameplate.
3. Tools > Scripting > **Run Script…**, and pick `[DoD Studio] Nameplates.cs`.

   To have it in the Tools > Scripting menu instead, click **Add Scripts to VEGAS…** on the Render tab, tick it and click Install ([`vegas_scripts.md`](vegas_scripts.md)). Studio copies it into your `Documents\Vegas Script Menu` folder (made if it is not there; your real Documents folder, so a OneDrive-redirected one works) and replaces an older copy of it; other scripts in that folder are left alone. Then in VEGAS use Tools > Scripting > Rescan Script Menu Folder and pick **[DoD Studio] Nameplates**. Studio tells you where it put the file. A copy an older Studio put there as `DoD Studio Nameplates.cs` shows in the window as an old copy, with a button that sends it to the Recycle Bin.
   By hand, the same thing: copy `vegas/[DoD Studio] Nameplates.cs` from the repo into that folder yourself, then rescan.

With some clips selected it does only those; with none selected, every video clip on the timeline. The box at the end says which it did.

It adds a track called **Nameplates** above every video track (so above a HUD pass laid over a clip too, which never covers it), and on it one still per clip: the player's nameplate, from the clip's start to its end, in the bottom-left corner. It fades in and out unless you pick another style (see [below](#how-a-nameplate-comes-in-and-goes-out)). A clip you slowed down or trimmed in VEGAS before running it gets a nameplate as long as it is now.

**A clip you cut into pieces gets one nameplate, not one per piece.** Events that are on the same track, play the same media file (the same entry in the clip list) and touch end to start are one clip: the nameplate runs from the first piece's start to the last piece's end. "Touch" allows a gap of up to 4 frames (`JOIN_FRAMES`, in the script's defaults) and any overlap, so a crossfade between pieces still joins them. Speed changes (ctrl-drag slow motion or fast forward) don't matter: the script compares the media, never the length or the offset. A different clip between two pieces, or a real gap, starts a new nameplate. The box at the end says how many it added and how many pieces it joined, for example "5 nameplates for 9 events." then "4 split pieces joined into the clip before them." The joining rule is `GroupPieces` in the script; `powershell -ExecutionPolicy Bypass -File vegas\tests\run.ps1` runs its tests (no VEGAS needed to run them).

**Back-to-back clips of the same player share one nameplate too.** Events on the same track that touch as above and have the same nameplate picture in the clip list (the same player), even when they are different media files, get one nameplate from the first clip's start to the last one's end, so it doesn't fade out and straight back in at the cut. Another player's clip, a clip with no nameplate, or a real gap between them starts a new nameplate. The box counts these separately: "3 clips of the same player joined into the clip before them." A run whose clips each had their own nameplate from an earlier run gets the new joined one, which replaces the old ones, like a stretched clip below. To give every clip its own fade-in instead, set `JOIN_SAME_PLAYER` to `false` in the script's defaults.

A box then says how many nameplates it added and why any clip got none.

It never saves the project. Everything it adds is one undo step: Ctrl+Z takes it all away.

Running it again reuses the **Nameplates** track (the first video track with that name) and adds a nameplate only to clips (or runs of pieces) that have none over their exact start and length, so a rerun doesn't stack duplicates. A run that sits wholly inside an existing nameplate counts as already done (so selecting only the middle clip of a joined run and rerunning adds nothing). The exception is a nameplate showing another listed player's picture: a clip of player C under player A's nameplate gets its own (#1647). A nameplate counts as another player's when its picture is listed in the clip list for players other than this clip's (by the picture's own path first, so two players' pictures that share a file name in different folders are still told apart; a picture at a path in no list is matched by file name, and one with this clip's own file name counts as its own). Who a player is comes from the clip list's SteamID, else the player's name, so two players with one name are two players and one player with two listed pictures (an old and a new one) or two spellings of the name is still one. Only a 17-digit player id or `STEAM_0:y:z` / `STEAM_1:y:z` with a non-zero account number counts as a SteamID (both spellings of one id are one player); anything else a hand-made list puts there (`BOT`, `STEAM_ID_LAN`, `0`, a space) is ignored and the name is used, so bots with different names are different players. A player given a SteamID in one clip list and only a name in another counts as two players: each one's nameplate then counts as another player's to the other. Give hand-made lists the SteamID throughout. A nameplate of a picture in no clip list, or one you made by hand (a title or text event), counts as covering, as before. A clip you stretched since, or a run whose clips each had their own nameplate before, gets a new one, and the old nameplates under it are removed, so nothing is left stacked (the box counts them; Ctrl+Z brings them back with the rest of the run). Any changes you made to an old nameplate (fades, position) go with it, since the new one starts from the script's defaults. An old nameplate is removed only when it starts inside the new one's span and ends within it (give or take the four-frame join gap), and isn't the exact fit of another clip that takes a nameplate or another listed player's nameplate (that one is kept and counted, but only while a clip of that player is still under it, whichever picture that clip is listed with; with none it is stale and is replaced). So a joined nameplate that also covers unselected clips, a crossfaded next clip's nameplate, and one that starts before the clip (as when you moved the clip later) all stay; the box counts those it kept, one line per reason (it reaches past the clip or belongs to another clip; it starts before the clip, as when you moved the clip later; it is another player's with that player's clip still under it), so you can check them. One that starts before the clip is not reported when the script added it a moment ago or when it is exactly another clip's own; an exact-fit nameplate of another clip that starts inside the span is kept and reported (the box's "overlapping" line). A plate that is replaced is never also reported as kept, whichever order the clips are processed in. A clip you trimmed shorter still sits inside its old nameplate, so it keeps it: delete that nameplate to get a fresh one. The box says how many clips already had one.

### Changing the defaults

The defaults are at the top of the script, with a comment each:

| Setting | Default | What it is |
|---|---|---|
| `NAMEPLATE_HEIGHT` | `0.20` | its height, as a share of the frame's height |
| `MARGIN` | `0.04` | the gap to the frame's edges, as a share of the frame's height |
| `CORNER` | `"BottomLeft"` | `BottomLeft`, `BottomRight`, `TopLeft` or `TopRight` |
| `IN_STYLE`, `OUT_STYLE` | `"Fade"` | how it comes in and goes out: `Fade`, `Cut` or `Slide` |
| `IN_SECONDS`, `OUT_SECONDS` | `0.25` | how long the fade or slide takes; `0` is a cut, and it never takes more than a third of a short clip |
| `JOIN_FRAMES` | `4` | how many frames apart (or overlapping) events may be and still share a nameplate |
| `JOIN_SAME_PLAYER` | `true` | back-to-back clips of the same player share one nameplate; `false` gives each clip its own |
| `TRACK_NAME` | `"Nameplates"` | the new track's name |

Edit them in any text editor and run the script again. The placement is each event's Pan/Crop, so one clip's nameplate can be moved on its own afterwards (Event Pan/Crop), or all of them at once with the track's Track Motion.

A nameplate already on the timeline keeps the look it was added with: to give it the new settings, take the earlier run back with Ctrl+Z, or delete that nameplate, before you run the script again. In **Add Scripts to VEGAS…** a copy you edited shows as Out of date, and installing over it puts the defaults back, so untick it there to keep your settings.

### How a nameplate comes in and goes out

`IN_STYLE` is for the clip's start and `OUT_STYLE` for its end, so the two can differ (#1404):

- `Fade`: fades in place.
- `Cut`: is there from the clip's first frame to its last.
- `Slide`: comes in from the side of the frame its corner is on (from the left for `BottomLeft`), and leaves the same way. It slows down as it arrives.

One nameplate over a cut clip, or over back-to-back clips of one player, comes in once and goes out once. With any other word in these two or in `CORNER`, the script says so and adds nothing.

A slide is made of Pan/Crop keyframes on the nameplate's event, which stay where they are when you change the event's length. So if a nameplate slides out and you move its end, open Event Pan/Crop and move the last two keyframes to the new end; a fade follows the event's end by itself. To move one sliding nameplate in Event Pan/Crop, change every keyframe. To have them all somewhere else, change `CORNER` or `MARGIN` and add them again: Track Motion moves the whole track, and sideways it cuts the slide off where the frame's edge was.

`vegas/tests/NameplateMergeTest.cs` covers the settings and the slide's path without VEGAS (`vegas\tests\run.ps1`), and `vegas/tests/nameplates_in_vegas.py` measures the nameplates in the pictures VEGAS shows.

## The clip list's format

For other scripts or editors. JSON, UTF-8:

```json
{
  "format": "dodstudio-clip-manifest",
  "version": 1,
  "edl": "dod_highlights.txt",
  "clips": [
    {
      "name": "m00cat_3k_anzio",
      "path": "D:\\Clips\\m00cat_3k_anzio.mov",
      "seconds": 4.2,
      "player": { "steam_id": "76561197972576011", "name": "Chris", "in_game_name": "dicE[: :]m00cat :D" },
      "nameplate": "D:\\Nameplates\\m00cat.png"
    }
  ]
}
```

- `clips` are in the EDL's order. `seconds` is the length Studio placed the clip at.
- `player` is `null` when Studio doesn't know one player for the clip; `nameplate` is `null` when there is none. `player.name` is the Use as name when one is set, else the in-game name.
- `nameplate_unsure` (#1526): written by the relink script ([`vegas_relink.md`](vegas_relink.md)) in place of `nameplate` for a clip whose file name more than one video had across rename passes, so the project's clip there may be another player's. The clip keeps its `path`; a reader gives it no nameplate. Exporting the EDL again writes a fresh list without it.
- A clip is found by its full path; else by its file name when exactly one listed clip has that name and no listed clip is in the clip's own folder (a folder moved since the list was saved). In a folder the lists know, a clip not listed by its path gets no nameplate, never another folder's clip of that name (#1526).
- The format only grows: readers ignore fields they don't know, and `version` goes up only if a field changes meaning. The writer is `studio/src/clip_manifest.js`.
