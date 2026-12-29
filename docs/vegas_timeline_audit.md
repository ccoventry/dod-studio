# Audit a VEGAS timeline before rendering (#2067)

**[DoD Studio] Timeline Audit** looks through a VEGAS Pro project for the mistakes that are easy to miss until the render is done: a few black frames, a clip without its nameplate, sound that has slipped. It lists them and takes you to each one. It never saves the project, and changes nothing in it but the markers you ask for.

## Steps

1. Add the script to VEGAS once: Render tab > **Add Scripts to VEGAS…** ([`vegas_scripts.md`](vegas_scripts.md)).
2. In VEGAS, open the project and run Tools > Scripting > **[DoD Studio] Timeline Audit**.
3. Under **Tracks with footage**, tick the tracks your clips are on. The first time it guesses: nameplates, tracks with a name like HUD, Overlay or Title, and tracks whose clips lie on top of other clips (a HUD pass) start unticked. Your ticks are remembered for the project. Give your tracks names: when you add or remove a track with no name, or with another's name, the tracks named alike are guessed again, and the window says so.
4. Tick what to check (everything, to begin with) and click **Check**.
5. Pick a result and click **Go to**, or double-click it. The window closes, since VEGAS can't be used while it is open; the cursor is on the place, and the clips it is about are selected.
6. Fix it and run the script again. It checks again by itself and picks the next result.

**Ignore this one** hides a result from now on, also after its clips have moved. It comes back when the clip is trimmed or changed, when its sound slips further, and when one of several results exactly like it is fixed. **show them again**, above the list, brings every ignored result back. **Mark problems on the timeline** closes the window and puts a marker starting `[Audit]` at each problem, to step through with Ctrl+Right Arrow; doing it again replaces those markers, and Ctrl+Z undoes it. What is probably on purpose gets no marker.

## The checks

A clip here is an event that plays a video file on a ticked track. A title, a solid colour or a picture isn't one. Muted clips, and clips on a muted track, are left out of the nameplate, loop and sync checks.

| Check | What it lists |
|---|---|
| **Gaps** | A frame or more where nothing shows, from the start of the movie to the end of its last picture. |
| **Nameplates** | A clip with no nameplate over it, and each part of one without; a nameplate of another player; a nameplate with no clip under it, or that runs on past its clip. |
| **Loops** | A clip stretched a frame or more past the end of its file's video, which VEGAS starts again from the beginning (also when the sound goes on), or one whose start was pulled back past its file's, which shows the video's end first. Speed changes and velocity curves are followed. |
| **Sync** | A clip whose sound is more than a frame off its picture, or runs at another speed. **Go to** lands where it starts to be off. |
| **Missing media** | A file VEGAS can't find, on any track, once per file. |
| **Slivers** | A gap or a bit of clip under 2 frames, which shows as a flash. One hidden under a clip on a track above isn't listed. |
| **Muted or soloed** | A muted track, a soloed one that silences or hides others, and muted clips. Sound tracks count too. |

What fills a gap:

- Anything on a ticked track, but for a HUD-only render from Studio's clip list, which is see-through.
- A title or other generated media on any track, when it stands by itself, like a title card between two clips. Letterbox bars, a vignette or a caption that lies over the clips fills nothing: it would still be black under them.
- Nothing else. A HUD pass or a nameplate over a hole doesn't hide it.

Black at the very start, and black right after a clip that fades out, are at the bottom under **Probably on purpose**.

### Nameplates

A nameplate is any event on an unticked track with "nameplate" in its name, such as the **Nameplates** track the [nameplate script](vegas_nameplates.md) makes. A project without one isn't using nameplates: the check says so once and lists no clips. Up to 4 frames off is fine at each place, as in that script. Where two clips overlap, the nameplate has to be the upper one's.

Whose nameplate it should be comes from the clip list Studio saves beside a VEGAS EDL (`.dodstudio.json`), looked for in the clips' folders and the folders above them. Without a list, or for a nameplate picture that is in no list, only whether there is one is checked.

### Sync

The sound that belongs with a clip is the one of the same file over the same time, first of all the one grouped with it. The two are compared at every frame both play, so sound that starts before the picture or runs on after it is fine, and so is sound cut into pieces to follow a velocity curve (2 frames off is allowed there). To fix a clip, use VEGAS's own right-click > Synchronize after **Go to**: a script can't run it.

Sound you moved on purpose, onto a beat, is listed too. Ignore it, or untick the check.

## What it saves

- `<project>.audit.txt` beside the project: the ticked tracks and the ignored results. Delete it to start over. A project you never saved has none, so nothing is remembered for it.
- `%APPDATA%\dod-studio\vegas\timeline_audit.txt`: which checks you ticked, for every project.

## What it doesn't see

- A track or a clip made invisible in another way than Mute: opacity or composite level at 0, a mask, a mute envelope.
- Black inside a video file.
- A clip whose picture is covered only in part, such as one under a picture-in-picture: it counts as hidden, so its nameplate isn't checked there.
- A clip with its Loop switch off that runs past its end, which holds its last frame.
- Image sequences, which it takes for pictures.

## For contributors

`vegas/tests/TimelineAuditTest.cs` covers the checks, the guess and what is remembered without VEGAS (`vegas\tests\run.ps1`), and `vegas/tests/timeline_audit_in_vegas.py` runs the script inside VEGAS on timelines it builds in an empty project, and holds the results against the frames VEGAS shows (it needs `kill_markers_in_vegas.py`, from #2384). `ReadMovie` turns the timeline into plain classes, and everything the checks do works on those. A new check is a function and one line in `CHECKS`; its id is in users' files, so it never changes.
