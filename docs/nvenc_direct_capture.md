# Capture straight to HEVC NVENC and skip the render step (#1863)

Measured 2026-12-07 on one PC (16 threads, one GPU: an RTX 3070 Ti, FFmpeg 7.1.1, HLAE 2.192.4, VEGAS
Pro 21), on the {$T} Brain account, on the pre-Anniversary (PRE) and the 25th Anniversary (POST) movie
installs, at one resolution (2560x1440, `mirv_movie_fps 300`), every take written to one SATA SSD. Three
demos from three players on one map (below), HD textures and Match POV on.
The question: can a capture go straight to HEVC NVENC through HLAE's `mirv_movie_ffmpeg` pipe, so the
Render step and the 85 GB per minute Ut Video takes go away, without losing quality, speed, frames or
sound sync? Follows #1816 ([intermediate_codec_comparison.md](intermediate_codec_comparison.md)), whose
three moments and scoring it reuses. Read every number as "on these clips, on this PC, to this drive".

HLAE's capture is not real time: the game draws a frame, hands it to the pipe and waits for it to be
taken, so a slow stage makes a capture take longer and loses no frame. Every fps figure here is frames
recorded per second of wall time, set by the slowest stage (the game, the encoder or the drive);
`mirv_movie_fps 300` is the recording's frame rate, not a speed the capture has to reach.

## Short answer

- **Quality: on the same frames, within 0.07 VMAF of rendering the Ut Video take, and 0.8 dB lower in
  luma PSNR.** Fed the very frames of the Ut Video takes, HLAE's pipe input with `hevc_nvenc -preset p6
  -tune hq -rc constqp -qp 15` scores VMAF 98.81 (PRE takes) and 98.94 (POST) against them, `-preset p4`
  98.77 and 98.91; rendering those takes with the p6 settings scores 98.84 and 98.95. The pipe's luma
  PSNR is 0.8 dB below the render's on all six clip and install pairs: FFmpeg's default conversion from
  the pipe's packed bgr24 to yuv420p is less exact than the render's from planar RGB (below). An output
  option closes that gap, and Studio records with it ("Measured since"). The issue's planned test (a direct
  capture scored against a separate Ut Video capture) cannot tell encoders apart: two Ut Video captures of
  the same moment score only 47-50 VMAF against each other (below), so every encoder passes it.
- **Speed at the issue's `-preset p6`: the same pace as Ut Video written to a SATA SSD on the pooled
  clips and on POST; slower than both Ut Video runs on PRE clip 2** (22.5 s against 17.2 s and 18.1 s,
  where those two differ by 5%), and Ut Video's fastest PRE takes (95-104 fps) are above p6's ceiling.
  HEVC NVENC p6 takes at most about 90 frames a second at 2560x1440 through the pipe
  on this card with no game; in capture it ran at 72-80 fps (39 on one clip in a launch where every
  encoder was slow there). Ut Video ran at 36-104 fps, writing 171-492 MB/s: 373-413 MB/s on every POST
  take and 457-492 MB/s on PRE's three fastest (clips 2 and 3), about what a SATA SSD writes, so an NVMe drive may lift it. Two
  Ut Video runs of the same clip in one launch differ by up to 68% (PRE clip 3: 18.8 s and 31.7 s), more
  than the difference between p6 and Ut Video on every other clip.
- **`-preset p4` raises the pipe's ceiling to about 195 fps** at the same VMAF to within 0.04, and in
  capture was no slower than Ut Video on the pooled clips. Per clip it was faster than every Ut Video run
  on 5 of the 8 clip and install pairs, about the same on POST clip 2, slower than both Ut Video runs on
  PRE clip 2 (19.0 s against 17.2 s and 18.1 s), and not comparable on PRE clip 1 (below). It ran once, in
  a second launch after the Ut Video ones, so how much faster it is, is not established. On POST clip 2
  and the 60 s clip it ran at 82 and 96 fps, far under its ceiling: something other than the encoder set
  the pace there, not measured.
- **Frames:** on all 30 takes the file holds exactly the frames the hook counted while it recorded
  (`CLIP_SUMMARY`), Ut Video and NVENC alike. On the 6 s clips that is (stop - start) x 300 - 1 to within
  0.3 frame (the one-frame offset `clip_log.rs` documents); the 60 s takes (17,982-17,998 frames) hold
  1.6-1.9 frames more than their span on the demo clock, the same for Ut Video and NVENC, so it is not the
  encoder; its cause was not measured. Repeated frames: none in most NVENC takes; the rest are most likely
  the game's own still views, but that is not shown frame for frame (below).
- **Sound:** HLAE writes `sound.wav` itself, apart from the FFmpeg pipe, so what was compared is sound
  against sound: the NVENC take's `sound.wav` against the Ut Video take's over the 60 s clip, at 1 s, 30 s
  and 55 s. p6: the same offset at all three (POST 0 ms; PRE 53.3 ms, the two recordings' 52 ms start
  difference to within a frame; match strength 0.51-0.95). p4: POST 0 ms at all three (the match at 55 s
  is weak, 0.31); PRE 56.6, 56.7 and 53.3 ms (start difference 55 ms), a one-frame (3.3 ms) step on weak
  matches (0.46-0.54), so within one frame. `sound.wav` is as long as the
  video on every take, to a frame. That the picture lines up with the sound is inferred, not measured: the
  file holds the hook's frame count, the sound is as long as the video, and both streams start at 0 in the
  muxed file.
- **The finish:** `ffmpeg -i video.mp4 -i sound.wav -map 0:v -map 1:a -c copy` takes 0.15-0.4 s for a 6 s
  clip as `.mp4` (1.0-2.7 s as `.mov`). For the 60 s clip it took 6.6 s on PRE and 61-78 s on POST as
  `.mp4` (17 s and 49-79 s as `.mov`), against a render of about 3.1-3.5x the footage. Each 60 s mux reads
  and writes 3.3-3.7 GB on the SATA SSD that holds the takes; why POST's took 9-12 times PRE's was not
  measured (the drive is the likely limit).
- **VEGAS 21 imports PRE's p6 files:** the finished `.mp4` and `.mov` (HEVC Main, PCM sound) import with
  sound, as 300 fps media, video and sound events the same length, and draw frames at 3 s and 59.5 s.
  POST's files and the p4 files were not imported.
- **Size:** 2.1-3.7 GB per minute of footage (p6 2.1-3.6, p4 2.2-3.7), against 82-97 GB for Ut Video.

**Verdict, per install** against the issue's pass mark:

| Pass mark | PRE | POST |
|---|---|---|
| Quality within the noise floor of the reference render | pass, though the noise floor (47 VMAF) is too loose to rank encoders; on the same frames p6 98.81 and p4 98.77 against the render's 98.84, luma PSNR 0.8 dB lower | pass, the same caveat (noise floor 50); p6 98.94 and p4 98.91 against 98.95, luma PSNR 0.8 dB lower |
| No slower than the Ut Video captures (written to a SATA SSD) | p6: the same pace on the pooled clips (short clips 5.1x against 4.5x and 5.5x; 60 s 3.7x against 4.7x), slower than both Ut Video runs on clip 2. p4: no slower on the pooled clips (2.7x short, 2.0x 60 s), slower on clip 2; one run, a separate launch | p6: the same pace (4.0x against 3.8x and 4.0x; 60 s 3.8x against 3.9x). p4: no slower on the pooled clips (2.6x, 3.1x), the same on clip 2; one run, a separate launch |
| Every frame in the file | pass | pass |
| None doubled | likely: repeats only on clip 3 and the 60 s clip, where the view holds still; one (frame 1928 of the 60 s clip) not explained by the check; not shown frame for frame | likely: none on clips 1, 2 and the 60 s clip; clip 3's repeats where the view holds still |
| 60 s sound sync | sound against sound: p6 constant (53.3 ms), p4 within one frame; picture against sound inferred | sound against sound: p6 and p4 0 ms throughout; picture against sound inferred |
| VEGAS 21 imports it | p6: pass. p4: not run | not run (same codec, profile, level and container as PRE's by ffprobe; that output was not kept) |

**What is shown and what is not.** Shown on this PC: a capture straight to HEVC NVENC holds every frame
the hook recorded; its sound is as long as its picture and lines up with the Ut Video take's sound; it
finishes with a stream-copy mux; VEGAS imports PRE's p6 files; it is 25-40 times smaller; and on the same
frames it is within 0.07 VMAF of rendering the Ut Video take. At `-preset p6` it records at Ut Video's
pace on the pooled clips and on POST, but slower on PRE clip 2, and its ceiling is below Ut Video's
fastest PRE takes; `-preset p4` lifts the encoder's ceiling to about 195 fps and was no slower than Ut Video on the
pooled clips. Not shown: that p4 is faster than Ut Video (one run each, a separate launch, Ut Video on a
SATA SSD); picture against sound in a take; VEGAS import of POST's or any p4 file; each repeated frame
matched to a still view in the Ut Video take; other maps, resolutions, GPUs or drives. The test steps for
these are on #1863. The whole path today is a capture of about 4-5x the footage plus a render of 3.1x
(NVENC, #1853) or 10.7x (`prores_ks`); straight to NVENC p4 it was a capture of 2-3x plus a mux of under
0.5 s per 6 s clip and 6.6-78 s per 60 s clip on this drive.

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
  455 s, `solifotw-stamp2` from 1914 s; 6 s each; three demos from three players) and a 60 s clip,
  `solifotw-ryanemo` 605-665 s. The demos are in the PRE install's `dod\` folder; POST played them by their
  full path.
- **Drive:** every take, and every mux, on one SATA SSD. The pipe ceiling holds its frames in RAM and
  writes nothing.
- **What else ran:** nothing else of the test during the two p6 launches. The first analysis step
  (ffprobe packet counts over the takes, on the same drive) ran after them and ended before the p4
  launch; the later steps (repeated-frame checks, reference renders, muxes) were not timed against the
  p4 launch, and at least POST's muxes ran after it. GPU and CPU use were not logged.
- **Speed:** the wall time between each recording's `START_RECORD` and `STOP_RECORD` console lines,
  stamped as they reached the console log. "x" = wall time over the clip's length. One run per encoder
  per clip (two for Ut Video on the 6 s clips).
- **Frames:** ffprobe's packet count against the hook's `CLIP_SUMMARY` start, stop and frame count.
  Repeated frames: every pair of neighbouring frames compared; an exact copy has a mean squared error of 0.
- **Sound:** the NVENC take's `sound.wav` cross-correlated with the Ut Video take's in 4 s windows at 1 s,
  the middle and 5 s before the end. Sound against sound only; no picture.
- **Quality:** #1816's `libvmaf` graph (first 900 frames per clip, every 2nd scored, 10-bit 4:4:4), frames
  compared by index (frame N of one file against frame N of the other), no time alignment.
  Same-frame test: the first 900 frames of each Ut Video run 1 decoded to bgr24 and written to an FFmpeg
  started with HLAE's own input arguments (`-f rawvideo -pixel_format bgr24 -framerate 300 -video_size
  2560x1440 -i pipe:0 -vf setsar=sar=1/1,vflip`, from `AfxHookGoldSrc.dll`; HLAE's log level aside), then
  the encoder.
- **Pipe ceiling:** `tools/agent-kit/pipe_ceiling.py`: 450 frames held in RAM, written through that same
  input to each encoder, no game.
- **VEGAS:** a second VEGAS 21 on a hidden desktop, an empty new project, PRE's p6 files (clip 2 as `.mp4`
  and `.mov`, the 60 s clip as `.mp4`) added with sound through the bridge, frames drawn; ended by its own
  PID.

## Results

Capture wall time as a multiple of the clip's length, per clip: fps in brackets, and for Ut Video the
MB/s written to the SATA SSD. One run each; p4 in a second launch.

| Clip | Install | Ut Video run 1 | HEVC NVENC p6 | Ut Video run 2 | HEVC NVENC p4 |
|---|---|---|---|---|---|
| 1 (`ryanemo` 663 s) | PRE | 7.6x (40 fps, 188 MB/s) | 7.7x (39 fps) | 8.4x (36 fps, 171 MB/s) | 2.6x (114 fps) |
| 2 (`baush2` 455 s) | PRE | 2.9x (104 fps, 476 MB/s) | 3.7x (80 fps) | 3.0x (100 fps, 457 MB/s) | 3.2x (95 fps) |
| 3 (`stamp2` 1914 s) | PRE | 3.1x (95 fps, 492 MB/s) | 3.9x (77 fps) | 5.3x (57 fps, 292 MB/s) | 2.2x (135 fps) |
| 60 s (`ryanemo` 605 s) | PRE | 4.7x (63 fps, 320 MB/s) | 3.7x (80 fps) | - | 2.0x (148 fps) |
| 1 | POST | 3.5x (85 fps, 413 MB/s) | 4.2x (72 fps) | 3.8x (79 fps, 386 MB/s) | 2.0x (147 fps) |
| 2 | POST | 3.7x (81 fps, 388 MB/s) | 3.9x (77 fps) | 3.9x (78 fps, 373 MB/s) | 3.6x (82 fps) |
| 3 | POST | 4.2x (72 fps, 388 MB/s) | 4.0x (75 fps) | 4.2x (71 fps, 379 MB/s) | 2.2x (139 fps) |
| 60 s | POST | 3.9x (77 fps, 402 MB/s) | 3.8x (79 fps) | - | 3.1x (96 fps) |

PRE clip 1 was slow in the first launch for every encoder (36-40 fps); the same clip ran at 114 fps in
the p4 launch, so it was that launch, not the clip. It is 45 s of PRE's 82 s short-clip total for Ut Video
run 1, so the pooled PRE figures below lean on it: without clip 1, Ut Video run 1 took 36.1 s, run 2
49.7 s, p6 45.7 s and p4 32.3 s for clips 2 and 3. The game's own frame rate while recording was not
measured.

Pooled (short = the three 6 s clips together); read with the run-to-run spread above:

| Install, take | Short clips | 60 s clip |
|---|---|---|
| PRE Ut Video run 1 | 4.5x (66 fps) | 4.7x (63 fps) |
| PRE HEVC NVENC p6 | 5.1x (59 fps) | 3.7x (80 fps) |
| PRE Ut Video run 2 | 5.5x (54 fps) | - |
| PRE HEVC NVENC p4 (second launch) | 2.7x (112 fps) | 2.0x (148 fps) |
| POST Ut Video run 1 | 3.8x (79 fps) | 3.9x (77 fps) |
| POST HEVC NVENC p6 | 4.0x (75 fps) | 3.8x (79 fps) |
| POST Ut Video run 2 | 4.0x (75 fps) | - |
| POST HEVC NVENC p4 (second launch) | 2.6x (115 fps) | 3.1x (96 fps) |

Pipe ceiling at 2560x1440, no game. Each run is timed from FFmpeg's start, so its start-up (a few tenths of
a second, on runs of 1.4-5 s) is included and the true ceilings are a little higher. `h264_nvenc` was only
put through this test, never captured or scored.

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

The pipe's luma PSNR is 0.8 dB below the render's: the render converts the Ut Video take's planar RGB
(`gbrp`) to yuv420p, the pipe HLAE's packed bgr24, and FFmpeg's default bgr24 conversion is the less exact
of the two. On one game still (a half-size copy of a PRE frame, kept out of the repo), luma from the
default bgr24 to yuv420p conversion is 51.1 dB PSNR from an accurately rounded conversion
(`scale=flags=accurate_rnd+full_chroma_int`), while the `gbrp` path, and the bgr24 path with the output
option `-sws_flags accurate_rnd+full_chroma_int`, give that luma bit for bit. So the gap is the pipe
path's default conversion, not the encoder. Studio records with that option ("Measured since"); no take
here did. VMAF sees a little of it too (0.01-0.03 at p6).

Repeated frames (an exact copy of the frame before), found by comparing neighbouring frames:

- 6 s clips 1 and 2, both installs, p6 and p4, and POST's 60 s clip: none in any NVENC take.
- Clip 3 (`solifotw-stamp2`): 41-110 per NVENC take and 2-102 per Ut Video take, in the 1.2 s after the
  recorder dies, when the view holds still. The check flags none of them.
- PRE's 60 s clip: 9 in the p6 take (frames 29, 33, 37, 41, 45, 49, 74, 1923 and 1928) and 11 in the p4
  take (29-82 and 1927-1928); PRE's Ut Video take of the clip has 63.

The check flags a repeat as "where the picture moves" when the Ut Video take changes between every pair of
neighbouring frames within 15 frames either side (mean squared error over 1.0, a loose test). It flags
one: frame 1928, in both the p6 and the p4 take (the Ut Video take's smallest change there is 3.53). The
positions of the Ut Video take's own 63 repeats were not saved, so whether each NVENC repeat matches one of
them (the takes started 52-55 ms, about 16 frames, apart) is not shown frame for frame. An exact repeat in a
qp 15 stream needs the game to send the same frame twice; the encoder is very unlikely to make one on its
own, so the repeats are most likely the game's.

Against a separate capture (the issue's planned test): Ut Video run 2 against run 1 scored VMAF 47.1
(PRE; per clip 16, 38, 87) and 49.7 (POST; 42, 47, 60); the direct NVENC p6 take 49.9 and 41.6; p4 90.1
and 66.4. The score follows how far apart on the demo clock the two recordings started (`CLIP_SUMMARY`
start, to the millisecond; one frame is 3.3 ms), not the encoder:

| Start difference from Ut Video run 1 | Pairs | VMAF |
|---|---|---|
| 0-1 ms | PRE p4 clips 1-3; PRE Ut Video run 2 clip 3; POST p4 clips 2 and 3 | 61-96 |
| 2 ms | POST p4 clip 1; POST Ut Video run 2 clip 3 | 54-60 |
| 3 ms | PRE p6 clips 1-3; POST Ut Video run 2 clip 2 | 47-54 |
| 4-6 ms | PRE Ut Video run 2 clip 2; POST p6 clips 1-3; POST Ut Video run 2 clip 1 | 37-47 |
| 35 ms | PRE Ut Video run 2 clip 1 | 16 |

So p4's 90.1 on PRE comes from its starts landing within 1 ms of Ut Video run 1's, not from p4 being
better. Two recordings of a moment start at different points on the demo clock, not on a 1/300 s grid, so
frame N of one is not quite frame N of the other: the view is interpolated at a slightly different time,
and every edge moves. A frame-300 difference of PRE clip 1's two Ut Video runs (the pair 35 ms, about 10
frames, apart; a still kept out of the repo) shows every edge in the picture moved. Scored by index, even
recordings 0-2 ms apart lose 4-46 VMAF. So these numbers only show that every capture differs from every
other by far more than any encoder costs, not which encoder is better.

## What it means

- **On the same frames the pipe is within 0.07 VMAF of the render**; its 0.8 dB lower luma PSNR comes
  from FFmpeg's default bgr24 conversion, which Studio's options replace ("Measured since").
- **The preset sets the capture's pace.** p6's ceiling (about 90 fps) is close to what its captures reached
  (72-80 fps); p4's (about 195) is not. #1816 found its NVENC renders limited by the Ut Video decode, so p4
  is expected to render no faster than p6 there; not measured. `h264_nvenc` p6's ceiling (147 fps) is
  above every capture speed seen here, but it was never captured or scored.
- **The run-to-run difference between captures is large**, in time and in pictures, so any future
  comparison of capture paths scores both against the same frames (the same-frame method here), not
  against a second recording, and times them in one launch, more than once, on a drive that is not the
  limit.
- **Gives up the lossless master** (by design): a direct take can't be re-rendered to another codec without
  a second generation of loss. Ut Video stays the choice for HUD passes and alpha.

## In Studio

Configuration > Output Format > Capture Codec > **HEVC (NVENC)**, in Video mode. Ut Video stays the
default. How a batch goes:

1. **The batch start** settles the codec (`PatcherConfig::settle_capture_codec`): separate HUD,
   splitstream, any other HLAE layer or a take without sound still needs a render, so such a batch
   records in Ut Video. The game's configs are read fresh for it at every start. Then
   HLAE's own FFmpeg encodes a few black frames of the batch's size (`shared::encoder_check`), and the
   batch is refused when it can't: HLAE starts FFmpeg only as a clip records, so without the test every
   take would come out with sound and no picture.
2. **The helper cfg** gives every stream Ut Video, then the `main` stream (HLAE's composited `all`
   picture) the NVENC options and `video.mp4` (`builder::helper_cfg`). A layer that is turned on in a way
   step 1 can't see (a bind, or left on by an earlier batch in the same game) is still recorded
   lossless, and rendered with the finish codec.
3. **The scan** reads the MP4's own frame count and size (`scanner::mov_probe`) and queues the take with
   Skip on (`ClipData::finished_picture`: the take's recorded settings say so, or, with none recorded, HLAE's wav
   beside a `video.mp4`).
4. **The finish** (`renderer::added_sound`) copies the picture, adds the wav and writes a `.mov`: PCM
   sound in an `.mp4` plays as static in VEGAS. It compares the clip's frame count with the recording's
   before the take can be deleted, since the recording is the only picture there is. It runs when the
   batch ends, whatever "When a batch finishes" says. After a batch that was cancelled, or that ended
   while Studio was closed, the takes wait for Scan for Takes in the Render tab; the new look's Clips page
   also offers to render the ones a stopped batch captured.

The space check bills 6.2 GB a minute at 2560x1440 and 300 fps, 20% above the largest take measured
(5.15 GB a minute, #1914's busy clip; quiet clips came to 2.7 to 4.8), scaled up for a bigger picture or a higher rate.

**What it gives up:** the lossless original, and with it any later change of colours. The recording has
the same BT.601 matrix a render uses today, so its clips match rendered ones in a project; #2128 (render
colours) is about that matrix for both. `-sws_flags accurate_rnd+full_chroma_int` makes the conversion
exact ("Measured since"). Also, FFmpeg writes an MP4's index when the clip ends. A game killed or a PC
that loses power mid-clip leaves a file nothing can read, so that clip has to be captured again; the
clips before it are whole.

## Measured since (2026-12-27)

One PC (the one above), both installs, 1440p at 300 fps, `-preset p4 -rc constqp -qp 15` against Ut Video
with its renders to ProRes 422 beside the capture, each way twice in the order today, direct, direct,
today, takes on an SSD:

| | PRE | POST |
|---|---|---|
| Time from the start to finished clips, direct against today | 0.63 | 0.61 |
| VMAF of the finished clip on the same frames, direct above ProRes 422 | 0.24 | 0.23 |
| Sound against picture over 60 s | 0.0 ms | 0.0 ms |

- Size: 2.7 to 4.8 GB a minute on most clips, and 5.15 on #1914's (a clip whose picture stays busy).
- Four clips of 58 s in all from a movie project (four demos on four maps, its own settings, POST): 0.64 of
  today's time (177 s a minute of clips against 274), 2.7 GB a minute against 85 recorded and 29.5 rendered,
  and VMAF 0.03 to 0.69 above ProRes 422.
- **Colour:** as recorded for these numbers, FFmpeg's fast conversion left red 1.3 and blue 1.5 of 255 too
  low (green within 0.05), a slight green tint that VMAF and luma PSNR can't show. ProRes 422 is within
  0.23. With `-sws_flags accurate_rnd+full_chroma_int` the same encode of the same frames is within 0.09, so
  Studio records with it. It costs more CPU: 1.7 times FFmpeg's time for the conversion on one thread, and
  FFmpeg spreads it over several. Its pace in a real capture isn't measured yet.
- VEGAS Pro 21 imports the `.mov` files of both installs with their sound and shows the right frames; its
  jumps take 451 ms against 340 ms for ProRes 422.
- HLAE keeps `mirv_movie_ffmpeg main options` apart from `all options`: with the HUD streams in Ut Video
  and `main` in HEVC, each stream's file is in its own codec (PRE).
- Splitstream straight to HEVC blurs the edges of a green matte (19% of its edge pixels off by a quarter or
  more, against 7% rendered today), and a separate HUD saves only 9% of the time, as its ProRes 4444 render
  is what every clip waits for. So both stay on Ut Video.

## Commands

The NVENC capture as these measurements ran it (`all options` replaced Ut Video's; Studio sets it on
`main` alone, with the exact colour conversion, above):

    mirv_movie_ffmpeg all enabled 1
    mirv_movie_ffmpeg all options "-c:v hevc_nvenc -preset p4 -tune hq -rc constqp -qp 15 -pix_fmt yuv420p -tag:v hvc1 {QUOTE}{AFX_STREAM_PATH}\video.mp4{QUOTE}"

The finish, in the take folder (`take0000\all\video.mp4`, `take0000\sound.wav`):

    ffmpeg -i all\video.mp4 -i sound.wav -map 0:v -map 1:a -c copy <clip>.mov

## Not measured

The test steps for these are listed on #1863.

- Other maps, 1080p, stock textures, other GPUs and a wider sample of moments (#1860).
- Takes on an NVMe drive: Ut Video's speed and the 60 s mux may both be limited by the SATA SSD here.
- A p4 capture in the same launch as the Ut Video captures, and more than one run of each.
- What holds p4 under its ceiling on POST clip 2 and the 60 s clip (GPU and CPU use were not logged), and
  the game's own frame rate while recording.
- Picture against sound in a take: only sound was compared with sound.
- VEGAS import of POST's files and of any p4 file: same codec, profile (Main), level and container as the
  PRE p6 files VEGAS imported (ffprobe), not imported themselves.
- Each repeated frame matched against a still view in the Ut Video take.
- `-sws_flags accurate_rnd+full_chroma_int` through the pipe: its colours on a take and its fps cost.
- HUD and alpha passes straight to NVENC (they stay on Ut Video).
