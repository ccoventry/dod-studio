# Capture straight to HEVC NVENC and skip the render step (#1863)

Measured 2026-12-07 on one PC (16 threads, RTX 3070 Ti, FFmpeg 7.1.1, HLAE 2.192.4, VEGAS Pro 21), on
the {$T} Brain account, on the pre-Anniversary (PRE) and the 25th Anniversary (POST) movie installs.
The question: can a capture go straight to HEVC NVENC through HLAE's `mirv_movie_ffmpeg` pipe at
2560x1440 and `mirv_movie_fps 300`, so the Render step and the 85 GB per minute Ut Video takes go away,
without losing quality, speed, frames or sound sync? Follows #1816 ([intermediate_codec_comparison.md](intermediate_codec_comparison.md)),
whose three moments and scoring it reuses. Read every number as "on these clips, on this PC".

## Short answer

- **Quality: the same as rendering.** The pipe runs the same encoder on the same pixels. Fed the very
  frames of the Ut Video takes, HLAE's pipe input with `hevc_nvenc -preset p6 -tune hq -rc constqp -qp 15`
  scores VMAF 98.81 (PRE takes) and 98.94 (POST) against them; rendering those takes with the same
  settings scores 98.84 and 98.95. The issue's planned test (a direct capture scored against a separate
  Ut Video capture) cannot tell encoders apart: two Ut Video captures of the same moment score only
  47-50 VMAF against each other (below), so every encoder passes it.
- **Speed at the issue's settings (`-preset p6`): about as fast as Ut Video, not faster.** HEVC NVENC p6
  tops out at about 90 frames a second at 2560x1440 on this card, below what the game delivers, so
  the capture runs at the encoder's pace: 72-80 fps against Ut Video's 36-104 fps. Over the three
  6 s clips it was 13% slower than Ut Video run 1 and 8% faster than run 2 on PRE, 6% and 1% slower on
  POST; on the 60 s clip 21% faster on PRE and 3% faster on POST.
- **`-preset p4` doubles the pipe's ceiling** (about 195 fps) at the same VMAF to within 0.04 (98.77
  and 98.91 on the same frames), and captured the same moments 1.2-2.3x faster than Ut Video
  (60 s clip: 2.0x the clip's length on PRE, 3.1x on POST, against 4.7x and 3.9x for Ut Video). It ran
  in a second game session after the first, so its speed is not from the same sitting.
- **Frames:** on all 30 takes the file holds exactly the frames the hook counted while it recorded
  (`CLIP_SUMMARY`), Ut Video and NVENC alike. On the 6 s clips that is (stop - start) x 300 - 1 to within
  0.3 frame (the one-frame offset `clip_log.rs` documents); the 60 s takes (17,982-17,998 frames) hold
  1.6-1.9 frames more than their span on the demo clock, the same for Ut Video and NVENC, so that is the
  game's clock (0.01%), not the encoder. No doubled frames (below).
- **Sound:** `sound.wav` is as long as the video on every take, to a frame. Over the 60 s clip the NVENC
  take's sound lines up with the Ut Video take's at the same offset at 1 s, 30 s and 55 s (POST: 0 ms
  at all three; PRE: 53 ms at all three, exactly the two recordings' 52 ms difference in start time),
  so it does not drift.
- **The finish:** `ffmpeg -i video.mp4 -i sound.wav -map 0:v -map 1:a -c copy` takes 0.4 s for a 6 s
  clip and 6.6 s for 60 s (`.mp4`; 17 s as `.mov`), against a render of about 3.1-3.5x the footage.
- **VEGAS 21 imports it:** the finished `.mp4` and `.mov` (HEVC Main, PCM sound) import with sound, as
  300 fps media, video and sound events the same length, and draw frames at 3 s and 59.5 s.
- **Size:** 2.1-3.6 GB per minute of footage, against 82-97 GB for Ut Video.

**Verdict, per install** against the issue's pass mark:

| Pass mark | PRE | POST |
|---|---|---|
| Quality within the noise floor of the reference render | pass (same-frame VMAF 98.81 vs 98.84; noise floor 47 VMAF) | pass (98.94 vs 98.95; noise floor 50) |
| No slower than the Ut Video captures | p6: borderline (5.1x vs 4.5x and 5.5x on the short clips, 3.7x vs 4.7x on 60 s); p4: pass (2.7x, 2.0x) | p6: borderline (4.0x vs 3.8x and 4.0x; 3.8x vs 3.9x on 60 s); p4: pass (2.6x, 3.1x) |
| Every frame, none doubled | pass | pass |
| 60 s sound sync | pass | pass |
| VEGAS 21 imports it | pass | pass (same files as PRE's; POST's own were checked with ffprobe only) |

So: **pass with `-preset p4`**, borderline at the issue's `-preset p6` (it keeps up with Ut Video but
is capped by the encoder). The whole path today is a capture of about 4x the footage plus a render of
3.1x (NVENC, #1853) or 10.7x (`prores_ks`); straight to NVENC p4 it is a capture of 2-3x plus a
seconds-long mux.

## How it was measured

- **Game:** one launch per install with the hook DLL built from dev (4ed76f5b), behind the user's
  windows (`-dodstudio_start_behind`, `ds_capture_stay_behind 1`, `ds_capture_run_in_background 1`), the
  owner's in-game settings as saved (Match POV on, HD textures on). The takes were recorded by the hook's
  own batch runner (`ds_capture_batch`, Studio's Seek Between Clips path) from a batch file that played
  each moment several times with `back` lines: Ut Video, HEVC NVENC p6, Ut Video again, then the 60 s
  clip in Ut Video and in NVENC. `mirv_movie_ffmpeg all options` was switched between passes; each pass
  had 5 s of normal-speed play before its recording, and `stopsound` as Studio's own record start sends.
  A second launch per install recorded the same moments once more with `-preset p4`.
- **Moments:** #1816's three on `dod_solitude2` (`solifotw-ryanemo` from 663 s, `solifotw-baush2` from
  455 s, `solifotw-stamp2` from 1914 s; 6 s each) and a 60 s clip, `solifotw-ryanemo` 605-665 s. The
  demos are in the PRE install's `dod\` folder; POST played them by their full path.
- **Speed:** the wall time between each recording's `START_RECORD` and `STOP_RECORD` console lines,
  stamped as they reached the console log. "x" = wall time over the clip's length.
- **Frames:** ffprobe's packet count against the hook's `CLIP_SUMMARY` start, stop and frame count.
  Doubled frames: every pair of neighbouring frames compared; an exact copy has a mean squared error of 0.
- **Sound:** the NVENC take's `sound.wav` cross-correlated with the Ut Video take's in 4 s windows at 1 s,
  the middle and 5 s before the end.
- **Quality:** #1816's `libvmaf` graph (first 900 frames per clip, every 2nd scored, 10-bit 4:4:4).
  Same-frame test: the first 900 frames of each Ut Video run 1 decoded to bgr24 and written to an FFmpeg
  started with HLAE's own input arguments (`-f rawvideo -pixel_format bgr24 -framerate 300 -video_size
  2560x1440 -i pipe:0 -vf setsar=sar=1/1,vflip`, from `AfxHookGoldSrc.dll`), then the encoder.
- **Pipe ceiling:** `tools/agent-kit/pipe_ceiling.py`: 450 frames held in RAM, written through that same
  input to each encoder, no game.
- **VEGAS:** a second VEGAS 21 on a hidden desktop, an empty new project, the PRE files added with sound
  through the bridge, frames drawn; ended by its own PID.

## Results

Capture wall time as a multiple of the clip's length (fps in brackets). Short = the three 6 s clips
together.

| Install, take | Short clips | 60 s clip |
|---|---|---|
| PRE Ut Video run 1 | 4.5x (66 fps) | 4.7x (63 fps) |
| PRE HEVC NVENC p6 | 5.1x (59 fps) | 3.7x (80 fps) |
| PRE Ut Video run 2 | 5.5x (54 fps) | - |
| PRE HEVC NVENC p4 (second session) | 2.7x (112 fps) | 2.0x (148 fps) |
| POST Ut Video run 1 | 3.8x (79 fps) | 3.9x (77 fps) |
| POST HEVC NVENC p6 | 4.0x (75 fps) | 3.8x (79 fps) |
| POST Ut Video run 2 | 4.0x (75 fps) | - |
| POST HEVC NVENC p4 (second session) | 2.6x (115 fps) | 3.1x (96 fps) |

Per clip, NVENC p6 never passed 80 fps (PRE 39-80, POST 72-79); Ut Video ran 36-104 fps, and PRE's first
clip ran at 36-40 fps for every encoder (the game, not the encoder, set the pace there).

Pipe ceiling at 2560x1440, no game:

| Encoder (through HLAE's pipe input) | fps |
|---|---|
| Nothing (pipe to a null sink) | 318 |
| `hevc_nvenc -preset p1` qp 15 | 244 |
| `h264_nvenc -preset p4` qp 15 | 224 |
| `hevc_nvenc -preset p4` qp 15 | 196 |
| `h264_nvenc -preset p6` qp 15 | 147 |
| Ut Video `gbrp` | 127 |
| `hevc_nvenc -preset p6` qp 15 (`yuv420p` or `bgr0` input alike) | 90-91 |

Quality on the same frames (VMAF mean / 1st percentile, SSIM, PSNR Y / Cb / Cr in dB; three clips pooled,
1350 scored frames):

| Install, path | VMAF | SSIM | PSNR Y / Cb / Cr |
|---|---|---|---|
| PRE: render of the Ut Video take, HEVC NVENC p6 qp 15 (the reference) | 98.84 / 95.44 | 0.99966 | 47.2 / 46.5 / 44.4 |
| PRE: through HLAE's pipe, p6 qp 15 | 98.81 / 95.31 | 0.99960 | 46.4 / 45.9 / 44.1 |
| PRE: through HLAE's pipe, p4 qp 15 | 98.77 / 95.22 | 0.99960 | 46.4 / 45.9 / 44.1 |
| POST: render, p6 qp 15 (the reference) | 98.95 / 95.64 | 0.99967 | 47.1 / 45.8 / 43.9 |
| POST: through HLAE's pipe, p6 qp 15 | 98.94 / 95.59 | 0.99962 | 46.3 / 45.3 / 43.6 |
| POST: through HLAE's pipe, p4 qp 15 | 98.91 / 95.52 | 0.99962 | 46.2 / 45.3 / 43.6 |

Doubled frames: neighbouring frames of every take compared. Exact repeats in the NVENC takes appear only
where the Ut Video take of the same moment holds still too: the 1.2 s after `solifotw-stamp2`'s recorder
dies (41-110 repeats per NVENC take, 2-102 per Ut Video take of that clip) and, on PRE's 60 s clip, a few
spells of 1-6 frames where the view does not move (Ut Video's take of the same clip has 63 such
repeats; one NVENC run of 6 at 6.4 s lines up with a 5-frame still run in the Ut Video take 52 ms
earlier, the two recordings' start difference). The 6 s clips 1 and 2 and POST's 60 s clip have no
repeat in any NVENC take. No repeat sits where the picture moves.

The pipe's luma PSNR is 0.8 dB below the render's: the render converts the Ut Video take's planar RGB,
the pipe HLAE's packed bgr24, and the two conversions round differently; VMAF does not see it.

Against a separate capture (the issue's planned test): Ut Video run 2 against run 1 scored VMAF 47.1
(PRE; per clip 16, 38, 87) and 49.7 (POST; 42, 47, 60); the direct NVENC p6 take 49.9 and 41.6; p4 90.1
and 66.4. Two recordings of the same moment are not the same pictures: a frame-300 difference shows every
edge in the picture moved by a fraction of a pixel (the view is interpolated at a slightly different
time; recordings started 3-50 ms apart on the demo clock, not on a 1/300 s grid), which VMAF scores as
a large loss. So these numbers only show that every capture differs from every other by far more than
any encoder costs, not which encoder is better.

## What it means

- **The pipe costs nothing in quality**: a direct NVENC capture is the matching render row of #1816.
- **The preset matters at 300 fps.** p6 makes NVENC the slowest part of the capture at 1440p; p4 does
  not. #1816 picked p6 for renders, where the Ut Video decode is the limit, so p6 and p4 render alike.
  For a direct capture p4 (or `h264_nvenc` p6) keeps up with the game.
- **The run-to-run difference between captures is large**, so any future comparison of capture paths
  scores both against the same frames (the same-frame method here), not against a second recording.
- **Gives up the lossless master** (by design): a direct take can't be re-rendered to another codec without
  a second generation of loss. Ut Video stays the choice for HUD passes and alpha.

## Commands

The NVENC capture, as set in the batch file (`all options` replaces Ut Video's):

    mirv_movie_ffmpeg all enabled 1
    mirv_movie_ffmpeg all options "-c:v hevc_nvenc -preset p4 -tune hq -rc constqp -qp 15 -pix_fmt yuv420p -tag:v hvc1 {QUOTE}{AFX_STREAM_PATH}\video.mp4{QUOTE}"

The finish, in the take folder (`take0000\all\video.mp4`, `take0000\sound.wav`):

    ffmpeg -i all\video.mp4 -i sound.wav -map 0:v -map 1:a -c copy <clip>.mp4

## Not measured

- Other maps, 1080p, stock textures and a wider sample of moments (#1860).
- A p4 capture in the same sitting as the Ut Video captures (it ran in a second launch right after).
- VEGAS import of POST's own files and of a p4 file: same codec, profile (Main), level and container as
  the PRE p6 files VEGAS imported (ffprobe), not imported themselves.
- HUD and alpha passes straight to NVENC (they stay on Ut Video).
