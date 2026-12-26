# From a highlight to a clip in VEGAS: the whole path

How a captured highlight becomes a clip on a VEGAS Pro 21 timeline today, what each step costs, and what the step-back review of this area checked (`step_back_reviews.md`, 2026-12-07), so the next review starts from here. The render codec measurements behind it are [intermediate_codec_comparison.md](intermediate_codec_comparison.md) (#1816).

## The path today

| Step | Who | Where it is built |
|---|---|---|
| 1. Capture: HLAE pipes frames to FFmpeg, Ut Video lossless, usually 300 fps at 2560x1440; a take is `video.avi` + `sound.wav` | Studio | `direct_to_video_capture.md`, `native/src/capture_engine/` |
| 2. Render: each take re-encoded for editing (default ProRes 422, through `prores_aw` since #1854; `prores_ks` before), when a batch finishes (#440) or while capturing | Studio | `native/src/hlcr/renderer.rs`, `config.rs`, `studio/src/finish_clips.js` |
| 3. Name: the finished file is named from the Clip Name Template (#441) | Studio | `studio/src/clip_name.js`, `placeholder_catalogue.js` |
| 4. Export: Export VEGAS EDL… writes the EDL and the clip list; Add Scripts to VEGAS… copies the scripts you tick | one click each | `vegas_nameplates.md`, `vegas_scripts.md` |
| 5. Import: File > Import > EDL Text File, Edit > Select None, run [DoD Studio] Nameplates; group video with audio by hand (#1298) | by hand in VEGAS | `vegas_nameplates.md` |
| 6. Edit: 300 fps clips in a project VEGAS caps at 240 fps; slow motion by ctrl-drag (at 5x slow every captured frame is shown); motion blur at normal speed with the Frame Blend plugin, which works only as a Media FX (#1048); a blur that follows each event's speed needs a subclip per event, which `blend_by_speed` in the closed R&D PR #1117 automates | by hand in VEGAS | |
| 7. Clips renamed or moved mid-edit: Find Moved Videos, Export VEGAS Relink List…, the Relink Clips script | by hand, helped | `vegas_relink.md` (#1514) |

## The kill times a clip carries

Studio writes where each kill is in the video beside the clip's ID (#1442), for a VEGAS script that marks them on the timeline (part of #2067).

- **Where they come from.** The batch's plan for the take (`TakePlan`, #1084) places each kill of the highlight's Kill Range in seconds of demo time from the recording's first frame, with its headshot and weapon (`builder/planned_kills.rs`); a kill outside the range that is still in the picture isn't one of them. `TakePlan::video_secs` turns that into a place in the video: fast-forwarded gaps (#831) and OBS's lead-in (#2357) counted, and for HLAE that a gap starts and ends about a frame and a half late (`as_recorded_at`), which takes 0.06 s off the video per gap at 4x and 60 fps. For OBS that isn't counted, since the game's own frame rate decides it: a kill after three such gaps can come up to 0.1 s before its time. Either way a gap set faster than 4x is planned at 4x, the fastest the demo player goes. The render keeps every frame of the take, so take time is video time. Expect a frame or two of the demo either way: kill times are rounded to the demo's frames, and recording starts the frame after its command.
- **What is written.** One text, `v1/12.400/4.510,hs,K98/9.200,,MP40`: the video's length in seconds (empty for an OBS video, whose frames Studio doesn't count), then per kill its seconds in the video, `hs` for a headshot (nothing when it wasn't one or the demo can't tell), and the weapon (`native/src/hlcr/kill_times.rs`). The length lets a reader tell a file that another program cut and that kept the tag. A change of shape gets a new version prefix, since scripts already installed read it.
- **Inside the file** for MOV and MP4 renders (ProRes, DNxHR, H.264, HEVC, the HUD pass): the metadata key `dodstudio_kills`, next to `dodstudio_clip`. It goes wherever the file goes.
- **In Studio's app data** for files that can't hold it: AVI renders, MKV from a Custom codec, and OBS videos, both the one in the take folder and a Skip copy (neither is re-encoded). One small file per video, `%APPDATA%\dod-studio\clip_kills\<hash>.txt`, named by a hash of the video's first and last MB (`clip_id/fingerprint.rs`, `kill_list.rs`). It survives a rename or a move, and works only on the PC Studio runs on.
- **Which clips get none**, since a marker in the wrong place is worse than no marker. The activity log says which and why, per render, and for an OBS batch per video (a patched batch says it once, when it starts):
  - a take captured before this;
  - a take more than a quarter second off its planned length, or one Last Batch calls short (the log then says the take has none saved, or came up short): it may have started late, and then every kill sits that much too late in it. An OBS video's own length isn't checked, the game's side of the recording is;
  - an OBS take whose recording started a quarter second or more earlier or later than planned (the game's wait for OBS timed out or its go-ahead came late, an older hook DLL doesn't wait, or the highlight is in the demo's first seconds), or may have, because OBS took more than about 0.15 s to say it was recording;
  - an OBS take from a patched batch. Only the hook's batch (Seek Between Clips) holds the game until OBS records (#1109);
  - one whose Initial or Scheduled Commands change `sys_timescale` or `dem_speed`, in an alias too. A config they `exec` isn't read for it;
  - a render with a Custom codec whose arguments cut or retime the video (`-ss`, `setpts` and the like);
  - a Rough Cut join: it is several clips in one file.

## What it costs (measured)

The render figures come from #1816's bench: three clips on one map on one PC (see that doc's Scope); read them as "on these clips".

- **The render is the long wait.** In the owner's activity logs from 2026-11-01 to 2026-12-07, 572 of 580 render batches were ProRes 422 at 300 fps. Since #1854, ProRes renders through `prores_aw`: 422 in about 3.9x the footage's length with three renders at once, where `prores_ks` took about 10.7x (#1816). On the WSOD25 movie, one render run alongside two capture batches took 14 h 18 min and rendered 52 clips, while the Windows drive's keep-free margin skipped 150 others that day. `prores_aw` 422 scores higher on every measure than `prores_ks` HQ. HEVC or H.264 on NVENC at constant QP 15, or at `-cq 15` with the level and ceiling raised (#1853), renders in about 2.8-3.1x and is closer to the lossless capture than `prores_ks` HQ on luma VMAF and PSNR; ProRes keeps slightly more chroma (4:2:2 against NVENC's 4:2:0) and `prores_ks` HQ a slightly higher SSIM.
- **File size spreads a movie over drives.** Ut Video takes are about 85 GB per minute of 1440p 300 fps footage, ProRes 422 renders about 30 GB through `prores_aw` (20.5 GB through `prores_ks`, before #1854), NVENC at constant QP 15 about 3-5 GB, more for a busy clip (2.6-3.1 GB on #1816's clips). The WSOD25 movie's renders read their takes from six drives, and its clips were later renamed and moved onto one, which is what the relink (#1514) was built for.
- **Renaming after the render forces a relink.** The Clip Name Template has no round placeholder, so a movie whose clips are named in round order is renamed by hand after the render, and every rename mid-edit is a relink.
- **The VEGAS hand steps are minutes per movie**, small next to the render's hours. The bridge could do them (#1533), but it needs the extension installed and signed.
- **VEGAS can't take the capture as it is.** VEGAS 21 on the test PC did not import Ut Video, HuffYUV, MagicYUV, or CineForm and DNxHR in `.mov`. The codecs it imports decode at roughly 70-170 frames a second, enough for slow-motion playback at 60p, never the 300 that real-time Frame Blend at normal speed would need, whichever codec is picked (#1816).
- **Each render's time, size, footage length and ratio are on its `[render-take-finished]` line** since #1864 (with the codec; a Custom codec adds `args=<hash>` of its FFmpeg arguments, and the first render with them in each day's log also writes a `[render] custom codec args=<hash>: <arguments>` line, #1886), and the batch's end line adds totals. The figures above still come from the #1816 bench; real use will add to them from the log. A take with no frame count (OBS MP4/MKV), a video take with neither a recorded rate nor a batch rate (a take rendered while its capture batch runs is logged at the batch's capture rate, #2010), or a render that kept segments an earlier stopped render finished (the `reusing segment(s)` line says so; the renderer reports it, #2006), logs no footage or ratio. The batch's `wall=` counts the time a Render While Capturing batch waits for takes.

## What the 2026-12-07 review checked

| Option | Verdict | Why |
|---|---|---|
| Render to NVENC at constant QP 15 (or `-cq 15` with the level and ceiling raised) instead of ProRes | Switched (#1853): both NVENC choices render at constant QP 15, and HEVC NVENC is a choice; ProRes 422 stays the default | Measured by #1816: a quarter to a third of the render time, a seventh to an eighth of the size, closer to lossless on luma VMAF and PSNR (ProRes keeps slightly more chroma) |
| ProRes through `prores_aw` | Switched (#1854): every ProRes choice renders through `prores_aw`; the HUD stream's 4444 with alpha stays on `prores_ks` | Measured by #1816: about a third of the time, higher than `prores_ks` HQ on every measure, 1.5x the size |
| Capture straight to NVENC through HLAE's pipe, no render | Spike run (#1863, [nvenc_direct_capture.md](nvenc_direct_capture.md)), on one PC, three demos on one map, 1440p, takes on a SATA SSD: at `-preset p6` the capture keeps Ut Video's pace on the pooled clips but was slower on one PRE clip; at `-preset p4` it was no slower than Ut Video on the pooled clips (one run, a separate launch; how much faster is not established) | Removes the render and the 85 GB per minute takes. Measured by #1863: every frame in the file, within 0.07 VMAF of the render on the same frames, and a stream-copy finish of under 0.5 s per 6 s clip (6.6-78 s per 60 s clip). Not yet measured: picture against sound in a take, VEGAS import of p4 files, takes on NVMe. It gives up the lossless master, and HUD alpha passes stay on Ut Video |
| Ut Video straight into VEGAS | Turned down | Would need a codec installed in Windows (untested); at 85 GB per minute the WSOD25 takes did not fit one drive |
| A pre-blended 60 fps render beside the 300 fps one (#1039) | Not now | The owner mixes slow motion and normal speed within one clip; the Frame Blend Media FX with a subclip per event (`blend_by_speed`, #1117) handles that, a separate file does not |
| Studio builds the VEGAS project through the bridge (#1533) | Not now | Saves minutes per movie; the extension install and signing are undecided |

## The spike as planned: capture straight to NVENC

Run as #1863; results in [nvenc_direct_capture.md](nvenc_direct_capture.md), which also says why its
noise-floor test could not rank encoders. HLAE's capture is not real time, so "keep up" and "dropped
frames" in the plan below mean capture time and repeated frames: a slow encoder makes a capture take
longer and loses no frame.

**"[R&D] Capture straight to HEVC NVENC and skip the render step: does HLAE keep up at 1440p 300 fps?"** Time box 3 h. On the {$T} Brain account, on both the pre-Anniversary and the 25th Anniversary install, each reported on its own.

- **Clips:** #1816's three (`solifotw-ryanemo`, `solifotw-baush2`, `solifotw-stamp2`), 2560x1440, `mirv_movie_fps 300`, plus one clip of 60 s or more for dropped frames and sound sync.
- **Runs, per install, in one sitting:** capture with Ut Video twice and with `hevc_nvenc -preset p6 -tune hq -rc constqp -qp 15` once (through `mirv_movie_ffmpeg`), then finish the NVENC take with a stream-copy mux of `sound.wav`. Ut Video run 2 scored against run 1 is the noise floor (two captures of the same moment are not bit-identical). Render Ut Video run 1 to HEVC qp 15 as the reference.
- **Pass:** the direct capture's VMAF against Ut Video run 1 is within the noise floor of the reference render's; the capture is no slower than the Ut Video captures; every frame is in the file (frames = clip length x 300, none doubled); the 60 s clip's sound stays in sync; VEGAS 21 imports the file.
- **Pass** leads to a Switch issue: an "NVENC, no render" capture choice with a stream-copy finish, Ut Video kept as the lossless choice and for HUD passes. **Fail** keeps the render step, on #1853's settings.
