# From a highlight to a clip in VEGAS: the whole path

How a captured highlight becomes a clip on a VEGAS Pro 21 timeline today, what each step costs, and what the step-back review of this area checked (`step_back_reviews.md`, 2026-12-07), so the next review starts from here. The render codec measurements behind it are `intermediate_codec_comparison.md` (#1816, on PR #1855 until it merges; its numbers are provisional until that PR's review ends).

## The path today

| Step | Who | Where it is built |
|---|---|---|
| 1. Capture: HLAE pipes frames to FFmpeg, Ut Video lossless, usually 300 fps at 2560x1440; a take is `video.avi` + `sound.wav` | Studio | `direct_to_video_capture.md`, `native/src/capture_engine/` |
| 2. Render: each take re-encoded for editing (default ProRes 422 through `prores_ks`), when a batch finishes (#440) or while capturing | Studio | `native/src/hlcr/renderer.rs`, `config.rs`, `studio/src/finish_clips.js` |
| 3. Name: the finished file is named from the Clip Name Template (#441) | Studio | `studio/src/clip_name.js`, `placeholder_catalogue.js` |
| 4. Export: Export VEGAS EDL… writes the EDL and the clip list; Add Scripts to VEGAS copies the scripts | one click each | `vegas_nameplates.md` |
| 5. Import: File > Import > EDL Text File, Edit > Select None, run DoD Studio Nameplates; group video with audio by hand (#1298) | by hand in VEGAS | `vegas_nameplates.md` |
| 6. Edit: 300 fps clips in a project VEGAS caps at 240 fps; slow motion by ctrl-drag (at 5x slow every captured frame is shown); motion blur at normal speed with the Frame Blend plugin, which works only as a Media FX (#1048) | by hand in VEGAS | |
| 7. Clips renamed or moved mid-edit: Find Moved Videos, Export VEGAS Relink List…, the Relink Clips script | by hand, helped | `vegas_relink.md` (#1514) |

## What it costs (measured)

- **The render is the long wait.** In the owner's activity logs from 2026-11-01 to 2026-12-07, 572 of 580 render batches were ProRes 422 at 300 fps. `prores_ks` 422 renders in about 11x the footage's length with three renders at once (#1816); single batches of 52 clips took over 14 hours. `prores_aw` does the same profile in about 3.9x (#1854) and HEVC or H.264 on NVENC at constant QP 15 in about 3x (#1853), both scoring closer to the lossless capture than `prores_ks`.
- **File size spreads a movie over drives.** Ut Video takes are about 85 GB per minute of 1440p 300 fps footage, ProRes 422 (`prores_ks`) renders 20.5 GB, NVENC at constant QP 15 2.6-3.1 GB (#1816). The WSOD25 movie's takes were read from six drives, and its clips were later renamed and moved onto one, which is what the relink (#1514) was built for.
- **Renaming after the render forces a relink.** The Clip Name Template has no round placeholder, so a movie whose clips are named in round order is renamed by hand after the render, and every rename mid-edit is a relink.
- **The VEGAS hand steps are minutes per movie**, small next to the render's hours. The bridge could do them (#1533), but it needs the extension installed and signed.
- **VEGAS can't take the capture as it is.** A stock VEGAS 21 does not import Ut Video, HuffYUV, MagicYUV, or CineForm and DNxHR in `.mov`. The codecs it imports decode at roughly 70-170 frames a second, enough for slow-motion playback at 60p, never the 300 that real-time Frame Blend at normal speed would need, whichever codec is picked (#1816).
- **Per-render time and size are not in the activity log**, only batch totals, so the per-clip render cost comes from the #1816 bench, not from real use.

## What the 2026-12-07 review checked

| Option | Verdict | Why |
|---|---|---|
| Render to NVENC at constant QP 15 instead of ProRes | Switch, waiting on the owner (#1853) | Measured by #1816: about a quarter of the render time, an eighth of the size, closer to lossless |
| ProRes through `prores_aw` | Switch where there is no NVIDIA GPU (#1854) | Measured by #1816: a third of the time, higher quality, 1.5x the size |
| Capture straight to NVENC through HLAE's pipe, no render | Spike proposed | Would remove the render and the 85 GB per minute takes; whether capture keeps up at 1440p 300 fps, and the stream-copy finish, are unmeasured. It gives up the lossless master, and HUD alpha passes stay on Ut Video |
| Ut Video straight into VEGAS | Turned down | Needs a codec installed in Windows, and at 85 GB per minute a movie doesn't fit one drive |
| A pre-blended 60 fps render beside the 300 fps one (#1039) | Not now | The owner mixes slow motion and normal speed within one clip, which the Media FX plugin follows and a separate file does not |
| Studio builds the VEGAS project through the bridge (#1533) | Not now | Saves minutes per movie; the extension install and signing are undecided |
