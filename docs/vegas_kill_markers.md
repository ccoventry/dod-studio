# Kill markers in VEGAS (#2067)

**[DoD Studio] Kill Markers** puts a marker on a VEGAS Pro timeline at every kill in your DoD Studio clips, so cuts, slow motion and music can be lined up with the kills without scrubbing for them. A marker reads `Kill 1 of 4`, or `HS kill 2 of 4` for a headshot.

There is no list to export. Studio saves where the kills are with each clip it makes ([`capture_to_vegas_path.md`](capture_to_vegas_path.md), "The kill times a clip carries").

## Steps

1. Add the script to VEGAS once: Render tab > **Add Scripts to VEGAS…** ([`vegas_scripts.md`](vegas_scripts.md)).
2. In VEGAS, put your clips on the timeline and edit as usual. To mark only some clips, select them; with none selected the script does every clip.
3. Tools > Scripting > **[DoD Studio] Kill Markers**. A small window says what it will do. Tick **Add the weapon** for labels like `HS kill 2 of 4, K98`; it starts off.
4. Click **OK**. The box at the end says how many markers were added, and which clips were skipped and why (the first five names for each reason).

The script never saves the project. Ctrl+Z undoes the whole run in one step.

## Where the markers go

- **Trimmed clips** get markers only for the kills still in them, and each kill keeps its number in the whole clip: a clip cut down to its last two kills shows `3 of 4` and `4 of 4`.
- **Slow motion** (Ctrl-drag, a playback rate or a velocity curve) is followed: the marker sits where the kill plays. A curve that plays a kill more than once, back and forth, gets a marker the first time.
- **A looped clip** (dragged out past its end) is marked on its first pass only. A kill that plays only after the clip starts over gets no marker.
- **Subclips** are marked for the kills in their part of the video. A reversed one is skipped.
- **A HUD video over its clip**, or a second capture of the same highlight right on top of it, doesn't double the markers.
- **On an OBS video** a marker can sit a few frames off its kill, usually a frame or two early: OBS doesn't start on an exact frame of the game.
- **Two kills on the same frame** (one bullet, two kills) get markers one frame apart, since VEGAS keeps one marker a frame. A kill where you already have a marker goes on the next frame too.

Markers belong to the timeline, not to the clip. After moving, trimming or retiming clips, run the script again.

## Running it again

A new run first removes the markers an earlier run made, so nothing doubles. It tells them by their exact label (`Kill 2 of 4`, `HS kill 2 of 4`, with or without a weapon's name after a comma) and touches no other marker, so a marker of yours typed exactly like one of those counts as the script's. To keep one through the next run, add a note to its label: `HS kill 2 of 4, sync here` stays.

With nothing selected, a run also clears markers left where clips used to be, so do that after moving clips. With clips selected, it replaces only those clips' markers. Markers over a clip whose kill times can't be read now (its drive is unplugged) stay, and the end box counts them, unless one of the clips being marked could have the same label.

## Which clips have kill times

| Clip | Where its kill times are | Works on another PC |
|---|---|---|
| MOV or MP4 rendered by Studio | inside the file | yes |
| AVI or other render | in Studio's data on the PC that made it, found by the video's content, so renaming or moving the clip is fine | no |
| Video OBS recorded for Studio | the same, in Studio's data | no |

A clip is skipped when:

- **it has no kill times saved.** It was captured before Studio saved them, it isn't a Studio clip, or it is an AVI, an MKV or an OBS video from another PC. Capture an old clip again to get them. A few takes never get any, because their kills can't be placed for sure: [`capture_to_vegas_path.md`](capture_to_vegas_path.md) lists them.
- **another program changed it.** A clip cut or re-encoded outside Studio is a different video: most programs drop the kill times. When one keeps them, the script tells by the video's length, but not for an OBS clip, or when less than half a second was cut: then the markers are wrong. Trim in VEGAS instead.
- **the file couldn't be opened**, for example on an unplugged drive.
- **it is played backwards** (VEGAS's Reverse).

## For contributors

The script reads the `dodstudio_kills` key of a MOV or MP4 and otherwise the file in `%APPDATA%\dod-studio\clip_kills` named by the video's hash. Both are written by `native/src/hlcr/kill_times.rs` and `kill_list.rs`, and `capture_to_vegas_path.md` has the format. A change to the format takes a new version word there, which older copies of the script name as from a newer Studio rather than misread. `vegas/tests/KillMarkersTest.cs` covers the reading, placing and labels without VEGAS (`vegas\tests\run.ps1`). `vegas/tests/kill_markers_in_vegas.py` runs the script inside VEGAS on timelines of its own, and checks which frame is under each marker.
