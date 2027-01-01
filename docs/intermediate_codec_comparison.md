# Which codec to render 300 fps clips to for VEGAS: quality against time (#1816)

Measured 2026-12-07 on one PC (16 threads, RTX 3070 Ti, FFmpeg 7.1.1, VEGAS Pro 21). The question: after
HLAE captures a clip losslessly (Ut Video, 2560x1440 at 300 fps), which codec should the Render tab turn it
into for VEGAS, where the 300 fps clips are slowed down or blended back to normal speed?

**Scope.** Three clips, all on one map (`dod_solitude2`), three recorders, 2560x1440 at 300 fps, captured on the 25th Anniversary build with HD textures on;
6 s of each rendered and timed, the first 3 s of each scored (every 2nd frame). About 1.2 s of clip 3 is
nearly still (184 of its 450 scored frames). Not covered: other maps, stock textures, smoke-heavy moments,
1080p, the pre-Anniversary build (#1860). Read every number below as "on these clips".

## Short answer

- **Best value: HEVC (or H.264) on NVENC at a constant QP of 15** (`-rc constqp -qp 15`). It renders in
  about 2.8x (H.264) to 3.1x (HEVC) the footage length with three renders at once, where ProRes 422 through `prores_ks`
  (Studio's default as of 2026-12-07) takes about 10.7x, and it takes 2.6-3.1 GB per minute (`prores_ks`
  422: 20.5 GB). VEGAS 21 imports it.
- **How close to lossless, measure by measure:** on luma VMAF and luma PSNR, NVENC qp 15 is closer to the
  lossless capture than `prores_ks` HQ (Studio's ProRes HQ). On SSIM and chroma PSNR `prores_ks` HQ is
  slightly ahead (SSIM 0.99980 against 0.99970; Cb/Cr 46.9/44.7 dB against 46.0/43.5 dB: NVENC here is
  4:2:0, ProRes 4:2:2). `prores_aw` HQ beats NVENC qp 15 on luma PSNR, SSIM and chroma and ties it on VMAF,
  at 46 GB per minute. After the upload encode these gaps shrink to almost nothing (SSIM 0.9988-0.9989 for
  all of them on the slow-motion path).
- **Studio's NVENC option as of 2026-12-07 (`h264_nvenc -cq 15`) is capped** by the default H.264 level and
  VBR ceiling: at 1440p 300 fps it stops at about 114-122 Mb/s (HEVC at the same settings: 92-99 Mb/s)
  whatever `-cq` says. Constant QP lifts the cap; so does raising the level and the ceiling: `-cq 15 -maxrate 800M -bufsize 1600M` (plus `-level 6.2` for H.264,
  which otherwise refuses the higher rate) gives 415-442 Mb/s and scores as well as constant QP 15, at
  18-33% larger files (table "Lifting the NVENC cap"). VEGAS 21 imports both, the level 6.2 H.264 file
  included. The "about QP 22" in the first write-up was a size match on one clip, not a measured
  equivalence.
- **`prores_ks` is the slow part, not ProRes.** The one timing that held under every load measured:
  `prores_ks` at about 11x against 6x or less for every other encoder. `prores_aw` (FFmpeg's other ProRes
  encoder, frame-threaded) renders ProRes 422 in 3.9x and scores higher than `prores_ks` HQ on every
  measure, at 1.5x the file size of `prores_ks` 422.
- **Maximum quality by VMAF that VEGAS still imports:** HEVC NVENC 8-bit qp 10 and HEVC NVENC Main10 qp 12
  score the same (99.41 on the intermediate, 96.84 and 96.82 after the upload encode); qp 10 is 5.2 GB per
  minute, Main10 qp 12 3.8 GB. HuffYUV and CineForm at default quality score higher but did not import into VEGAS 21 on this PC.
  If chroma matters more than VMAF (colour-heavy grading), `prores_aw` HQ is the pick.
- **Fastest acceptable:** NVENC qp 15, H.264 or HEVC (H.264 2.8x, HEVC 3.1x; just decoding the takes takes 2.8x); HEVC NVENC qp 20 for the smallest
  files (1.2 GB per minute) at about `prores_aw` 422's quality.
- **Frame Blend at normal speed mostly hides the codec:** after blending 5 frames into one and a 24 Mb/s
  upload encode, every row VEGAS imports lands within 3 VMAF points of the lossless source except
  `prores_ks` 422 (3.25 below), x264 all-intra (3.85), `prores_ks` LT (4.7) and NVENC all-intra cq 15
  (33.8). Six rows in the table did not import into VEGAS at all (list under the table).

## How it was measured

- **Clips:** 6 s from each of three community demos in the Frags of the Week set, all on `dod_solitude2`,
  three recorders:
  `solifotw-ryanemo` (from 663 s: a StG44 run over grass and stone), `solifotw-baush2` (from 455 s: a
  grenade and K98 fight) and `solifotw-stamp2` (from 1914 s: a BAR fight with fast turns, then the recorder dies and the view
  holds still for about 1.2 s). Played on the 25th Anniversary build with HD textures on (`dod_addon`, very
  fine detail: a harder case than stock textures), captured by HLAE straight to Ut Video at
  `mirv_movie_fps 300`, 2560x1440. Capture ran at 72-110 fps (2.7-4.2x the clip's length) with the game in
  front.
- **Render:** each codec from the same Ut Video takes, the three clips at once with 5 FFmpeg threads each
  (what the Render tab does with three renders on 16 threads). The exact arguments are in "Commands" below.
- **Timing:** the first pass timed each row once while other tests' games came and went (the load differed
  from row to row), so its times only separate `prores_ks` (about 11x) from the rest (6x or less). The fast
  group was then re-timed three times on a quiet PC, rows interleaved, from a fresh capture of the same three moments (a game ran during 3 of the 39 renders, all in the first run): medians and ranges in the second table.
- **Quality:** VMAF (`vmaf_v0.6.1`), SSIM and PSNR (Y, Cb, Cr) from FFmpeg's `libvmaf`, against the lossless
  takes, on the first 3 s of each clip, every 2nd frame scored (1350 frames per row on the intermediate and
  slow-motion paths, 270 on the Frame Blend path), both sides converted to 10-bit 4:4:4. VMAF and SSIM are
  luma-only measures; chroma shows only in the Cb and Cr PSNR. "1st percentile" = the 14th-lowest of the
  1350 pooled frame scores (nearest rank). Three paths:
  1. the 300 fps intermediate itself, frame by frame;
  2. slow motion: the intermediate played at 60 fps (5x slow, every frame shown) and encoded as a YouTube
     upload would be (`libx264 -preset fast`, 24 Mb/s, 1440p60), scored against the lossless frames;
  3. Frame Blend: FFmpeg's `tmix=frames=5`, every 5th frame kept (60 fps), as a scripted stand-in for VEGAS's
     Frame Blend plugin, then the same upload encode, scored against the same blend of the lossless frames
     (so it measures what the codec adds after a blend, not the blend itself). With 270 frames a 1st
     percentile here would be the 3rd-lowest frame, so only the mean is given.
- **What VMAF does not see well here:** the model is trained on 1080p at normal frame rates and is run on
  1440p unscaled, and its motion feature is computed between 300 fps frames, which move far less than 60 fps
  ones, so it credits less motion masking than a viewer at 60 fps would get. The lossless source scored
  against itself gives 99.64, not 100: VMAF scores frames with no motion below 100, and clip 3's nearly
  still stretch (186 frames under 99) pulls the mean down. Read every row against 99.64.
- **VEGAS 21:** a second VEGAS (scratch project only) imported each codec's first clip through its script
  API, then rendered 600 source frames of it at 0.2x speed (every 300 fps frame shown at 60p) to a small
  720p file, timed: the frames VEGAS decodes per second. One clip, mostly one run; two reruns moved by up
  to 30%, so read these as about +-30%. 60 is what slow-motion playback needs, 300 what Frame Blend at
  normal speed needs.

## Results

Render = wall time for the three clips as a multiple of the footage (18 s), from the first pass (one run,
load varied by row: only `prores_ks` against the rest is reliable; re-timed rows are in the next table).
VMAF as mean / 1st percentile. PSNR in dB as Y / Cb / Cr on the intermediate.

| Codec and settings | Render | GB per min | Intermediate VMAF | SSIM | PSNR Y / Cb / Cr | Slow motion after upload | Frame Blend after upload | VEGAS 21 |
|---|---|---|---|---|---|---|---|---|
| Ut Video (the capture, no render) | 0 | 85 | 99.64 / 97.43 | 1.00000 | identical | 97.06 / 91.92 | 89.62 | did not import |
| HuffYUV 4:2:2 (Studio) | 5.0x | 62 | 99.62 / 97.30 | 0.99997 | 58.4 / 50.7 / 46.7 | 97.06 / 91.91 | 89.85 | did not import |
| CineForm, default quality (`cfhd`) | 4.9x | 61 | 99.56 / 97.00 | 0.99995 | 55.7 / 50.1 / 46.4 | 96.71 / 91.51 | 89.54 | did not import |
| CineForm quality 6 | 4.1x | 35 | 99.38 / 96.29 | 0.99989 | 49.9 / 48.8 / 45.9 | 96.41 / 91.27 | 89.43 | did not import |
| HEVC NVENC qp 10 | 3.3x | 5.2 | 99.41 / 96.47 | 0.99983 | 49.9 / 46.8 / 43.8 | 96.84 / 91.77 | 89.62 | imports, 104 fps |
| HEVC NVENC Main10 qp 12 | 3.3x | 3.8 | 99.41 / 96.54 | 0.99984 | 49.7 / 46.8 / 43.8 | 96.82 / 91.79 | 89.51 | imports, 82 fps |
| H.264 NVENC qp 15 | 2.9x | 3.1 | 99.24 / 95.96 | 0.99973 | 47.0 / 45.7 / 43.3 | 96.70 / 91.67 | 89.50 | imports, 98 fps |
| HEVC NVENC qp 15 | 3.1x | 2.6 | 99.16 / 95.79 | 0.99970 | 47.1 / 46.0 / 43.5 | 96.51 / 91.38 | 89.52 | imports, 116 fps |
| HEVC NVENC all-intra qp 15 | 3.6x | 21 | 99.28 / 95.98 | 0.99985 | 50.1 / 46.7 / 43.8 | 96.24 / 91.22 | 89.37 | imports, 103 fps |
| ProRes HQ (`prores_aw`) | 4.5x | 46 | 99.13 / 95.43 | 0.99996 | 53.1 / 49.6 / 46.2 | 96.09 / 91.01 | 89.02 | imports, 83 fps |
| HEVC NVENC qp 20 | 3.2x | 1.2 | 98.33 / 94.17 | 0.99931 | 43.7 / 44.9 / 43.0 | 95.59 / 90.49 | 89.01 | imports, 115 fps |
| ProRes 422 (`prores_aw`) | 3.9x | 30 | 98.74 / 94.47 | 0.99993 | 47.8 / 48.4 / 45.7 | 95.58 / 90.52 | 88.80 | imports, 98 fps |
| H.264 NVENC cq 15 (Studio's NVENC, capped) | 2.8x | 0.9 | 97.30 / 92.01 | 0.99872 | 41.8 / 44.1 / 42.6 | 94.80 / 88.80 | 88.76 | imports, 106 fps |
| x264 CRF 16 fast (Studio) | 3.9x | 1.1 | 97.25 / 92.41 | 0.99911 | 41.9 / 44.5 / 42.9 | 94.73 / 89.12 | 88.98 | imports, 117 fps |
| DNxHR HQ (Studio) | 3.8x | 29 | 98.40 / 93.86 | 0.99905 | 45.0 / 46.9 / 45.0 | 94.72 / 88.64 | 87.63 | did not import (`.mov`) |
| HEVC NVENC Main10 cq 15 (capped) | 3.6x | 0.7 | 97.60 / 92.13 | 0.99889 | 42.6 / 44.5 / 42.8 | 94.63 / 88.09 | 89.12 | imports, 125 fps |
| DNxHR SQ | 3.5x | 19 | 98.43 / 93.96 | 0.99898 | 42.5 / 45.8 / 44.5 | 94.61 / 88.87 | 87.83 | did not import (`.mov`) |
| HEVC NVENC cq 15 (capped) | 3.3x | 0.7 | 97.29 / 91.78 | 0.99878 | 42.3 / 44.3 / 42.7 | 94.51 / 88.05 | 88.65 | imports, 125 fps |
| x265 CRF 16 fast | 5.8x | 1.0 | 97.34 / 92.97 | 0.99906 | 42.1 / 44.7 / 42.9 | 94.45 / 90.07 | 89.00 | imports, 145 fps |
| ProRes HQ (`prores_ks`, Studio) | 11.6x | 31 | 97.68 / 91.69 | 0.99980 | 46.0 / 46.9 / 44.7 | 94.12 / 89.05 | 87.36 | imports, 108 fps |
| ProRes 422 (`prores_ks`, Studio's default) | 11.2x | 21 | 95.88 / 89.15 | 0.99968 | 41.6 / 45.7 / 43.7 | 92.43 / 87.51 | 86.37 | imports, 90-114 fps |
| ProRes LT (`prores_ks`, Studio) | 11.8x | 14 | 92.97 / 85.77 | 0.99940 | 38.7 / 44.7 / 42.8 | 89.73 / 84.53 | 84.89 | imports, 74-123 fps |
| x264 all-intra CRF 16 fast | 3.0x | 4.8 | 89.88 / 84.48 | 0.99665 | 37.2 / 42.8 / 42.0 | 86.94 / 82.36 | 85.77 | imports, 151 fps |
| H.264 NVENC all-intra cq 15 (capped) | 2.7x | 0.9 | 45.46 / 32.97 | 0.95469 | 30.4 / 39.6 / 39.2 | 43.60 / 30.44 | 55.81 | imports, 167 fps |

Re-timed (three runs, median and range, x the footage; fresh capture of the same three moments, so the
sizes differ a little from the table above):

| Codec and settings | Render, median (range) | Mb/s |
|---|---|---|
| Reading and decoding the Ut Video takes only (the floor) | 2.78x (2.75-2.80) | - |
| H.264 NVENC cq 15 (Studio's NVENC, capped) | 2.73x (2.73-2.85) | 116 |
| H.264 NVENC qp 15 | 2.80x (2.76-3.04) | 374 |
| H.264 NVENC cq 15, level 6.2, ceiling 800M | 2.86x (2.86-2.90) | 442 |
| HEVC NVENC cq 15 (capped) | 3.11x (3.11-3.13) | 93 |
| HEVC NVENC qp 15 | 3.12x (3.10-3.19) | 313 |
| HEVC NVENC Main10 qp 12 | 3.12x (3.12-3.14) | 456 |
| HEVC NVENC qp 10 | 3.17x (3.15-3.22) | 643 |
| HEVC NVENC cq 15, ceiling 800M | 3.17x (3.14-3.17) | 415 |
| x264 CRF 16 fast (Studio) | 3.56x (3.50-5.90) | 136 |
| ProRes 422 (`prores_aw`) | 3.89x (3.87-4.06) | 3975 |
| ProRes HQ (`prores_aw`) | 4.60x (4.49-4.64) | 6115 |
| ProRes 422 (`prores_ks`, Studio's default) | 10.68x (10.38-11.23) | 2747 |

Every NVENC row sits within 15% of the row that only reads and decodes the takes, and H.264 is about 10% faster
than HEVC on this card. The decode itself runs at about 0.4-0.5x ([rendering.md](rendering.md)), so the floor
(about 510 MB/s for the three takes at once: 85 GB a minute of footage times 18 s, over 2.78x that time) was most
likely the SATA SSD the takes were read from, and three HEVC p6 renders at once total one NVENC engine's p6
ceiling, about 95 frames a second. Either way NVENC was no faster here.

### Lifting the NVENC cap

On the fresh capture (same three moments; scored as above; render median of three runs; VEGAS decode on clip
1, two runs):

| Codec and settings | Render | Mb/s | Intermediate VMAF | SSIM | PSNR Y / Cb / Cr | Slow motion after upload | Frame Blend after upload | VEGAS 21 |
|---|---|---|---|---|---|---|---|---|
| Ut Video (the capture) | 0 | - | 99.65 / 97.43 | 1.00000 | identical | 97.66 / 92.58 | 88.11 | did not import |
| HEVC NVENC cq 15, ceiling 800M | 3.17x | 415 | 99.40 / 96.43 | 0.99978 | 47.4 / 45.9 / 43.6 | 97.35 / 91.81 | 87.99 | imports, 135 fps |
| H.264 NVENC cq 15, level 6.2, ceiling 800M | 2.86x | 442 | 99.37 / 96.32 | 0.99975 | 46.6 / 45.4 / 43.4 | 97.33 / 92.12 | 87.62 | imports, 107 fps |
| HEVC NVENC qp 15 | 3.12x | 313 | 99.25 / 95.81 | 0.99974 | 46.7 / 45.7 / 43.5 | 97.38 / 92.06 | 87.56 | imports, 127-137 fps |
| H.264 NVENC qp 15 | 2.80x | 374 | 99.25 / 95.93 | 0.99974 | 46.3 / 45.3 / 43.4 | 97.27 / 91.93 | 87.63 | imports, 109 fps |
| HEVC NVENC cq 15 (capped) | 3.11x | 93 | 97.90 / 92.78 | 0.99880 | 41.3 / 43.6 / 42.5 | 95.75 / 89.33 | 87.14 | not re-run |
| H.264 NVENC cq 15 (Studio's NVENC, capped) | 2.73x | 116 | 97.66 / 92.38 | 0.99873 | 40.8 / 43.4 / 42.5 | 95.83 / 89.57 | 86.67 | imports, 117 fps |

The caps measured: H.264 at Studio's settings 114-122 Mb/s (it picks level 6.1), HEVC 92-99 Mb/s.
The first H.264 level 6.2 decode in VEGAS read 41 fps; it was the first file after VEGAS started, and the
rerun with it second and fourth read 107 fps both times.

Did not import into VEGAS 21 on this PC (script import returned E_FAIL): Ut Video, HuffYUV and MagicYUV
AVIs, CineForm and DNxHR (both tried in `.mov` only), HEVC NVENC 4:4:4 and lossless. Installing the matching
Video for Windows or QuickTime codec, or writing DNxHR as MXF, may fix some of these; not tested. VEGAS 21
also caps a project at 240 fps, so 300 fps clips always sit in a slower project.

## What it means

- **Slow motion** is where the intermediate shows: every frame is seen on its own. Studio's default
  `prores_ks` 422 loses 4.6 VMAF points against the lossless capture after the upload encode (92.43 against
  97.06); NVENC qp 15 loses about half a point; `prores_ks` HQ loses 2.9.
- **Normal speed with Frame Blend**: the blend averages five frames, which hides most compression noise, and
  the 24 Mb/s upload encode then costs about 10 points whatever came before it. Apart from the four rows
  named in the short answer, every row VEGAS imports is within 3 points of the lossless source.
- **On YouTube (an estimate, not a viewing test):** by the common rule of thumb that about 6 VMAF points is
  one just-noticeable difference, `prores_ks` 422's 4.6-point loss on the slow-motion path is below one step
  but close to it, so it may show on fine textures; the sub-point differences between NVENC qp 15, CineForm,
  HuffYUV and the lossless capture would not. YouTube's own re-encode was not modelled.
- **VEGAS playback**: every row VEGAS imported decoded at 70-170 frames a second here (+-30%), enough for
  slow-motion playback at 60p; none reached the 300 that Frame Blend at normal speed would need for
  real-time playback, so that path previews below real time whichever codec is picked.
- **Is `prores_ks` single-threaded?** No, but it is slow per thread. One render of one clip: `prores_ks` 422
  took 125x the footage with 1 thread, 40x with 5 and 18x with 16; `prores_aw` 422 took 23x, 5.6x and
  4.1x. Three renders at once with 5 threads each: 10.7x and 3.9x (medians of three runs). (#1816's earlier "17x" was ProRes HQ,
  three renders at once, on the owner's own batch.)
- **Why NVENC wins at 300 fps:** at 300 fps neighbouring frames are nearly the same, so a long-GOP codec
  spends almost nothing on most frames; an intra-only codec (ProRes, DNxHR, CineForm, all-intra H.264/H.265)
  pays for every frame in full.
- **The earlier ProRes 422 VMAF of 98.6** (`docs/features.md`, from a single earlier capture whose clip and
  method were not recorded) is not reproduced here: these clips score 95.88. The HD textures make these
  clips harder than an average capture, and the earlier scoring method may differ; treat 98.6 as one other
  clip, not as a contradiction.

## Commands

All renders: `ffmpeg -i <take>\video.avi -frames:v 1800 -an <args> -threads 5 <out>`, three at once.
Pixel formats other than the source's come from FFmpeg's default RGB to YUV conversion (swscale's
default BT.601 coefficients, limited range). The files carry no colour-matrix tag, so VEGAS has to guess it,
and guesses BT.709 ("Colour matrix and range in VEGAS 21" below).

| Row | Arguments |
|---|---|
| HuffYUV 4:2:2 | `-c:v huffyuv -pix_fmt yuv422p` (.avi) |
| CineForm default / q 6 | `-c:v cfhd -pix_fmt yuv422p10le` / plus `-quality 6` (.mov) |
| ProRes `prores_ks` LT / 422 / HQ | `-c:v prores_ks -profile:v lt` / `standard` / `hq` `-pix_fmt yuv422p10le` (.mov) |
| ProRes `prores_aw` 422 / HQ | `-c:v prores_aw -profile:v 2` / `3` `-pix_fmt yuv422p10le` (.mov) |
| DNxHR SQ / HQ | `-c:v dnxhd -profile:v dnxhr_sq` / `dnxhr_hq` `-pix_fmt yuv422p` (.mov) |
| H.264 NVENC cq 15 (Studio) | `-c:v h264_nvenc -preset p6 -tune hq -cq 15 -pix_fmt yuv420p` (.mp4); all-intra adds `-g 0` |
| H.264 NVENC qp 15 | `-c:v h264_nvenc -preset p6 -tune hq -rc constqp -qp 15 -pix_fmt yuv420p` |
| HEVC NVENC cq 15 | `-c:v hevc_nvenc -preset p6 -tune hq -cq 15 -pix_fmt yuv420p -tag:v hvc1`; Main10 adds `-profile:v main10 -pix_fmt p010le` |
| HEVC NVENC qp 10 / 15 / 20 | `-c:v hevc_nvenc -preset p6 -tune hq -rc constqp -qp N -pix_fmt yuv420p -tag:v hvc1`; all-intra adds `-g 0` |
| HEVC NVENC Main10 qp 12 | `-c:v hevc_nvenc -preset p6 -tune hq -rc constqp -qp 12 -profile:v main10 -pix_fmt p010le -tag:v hvc1` |
| H.264 NVENC cq 15, ceiling raised | `-c:v h264_nvenc -preset p6 -tune hq -cq 15 -level 6.2 -maxrate 800M -bufsize 1600M -pix_fmt yuv420p` |
| HEVC NVENC cq 15, ceiling raised | `-c:v hevc_nvenc -preset p6 -tune hq -cq 15 -maxrate 800M -bufsize 1600M -pix_fmt yuv420p -tag:v hvc1` |
| x264 CRF 16 / all-intra | `-c:v libx264 -preset fast -crf 16 -pix_fmt yuv420p`; all-intra adds `-g 1` |
| x265 CRF 16 | `-c:v libx265 -preset fast -crf 16 -pix_fmt yuv420p -tag:v hvc1` |
| Upload encode (both paths) | from the first 900 frames of the intermediate: `-c:v libx264 -preset fast -b:v 24M -maxrate 24M -bufsize 48M -pix_fmt yuv420p -g 120 -an`, 60 fps; slow motion `-frames:v 900 -vf setpts=N/(60*TB) -r 60`; Frame Blend `-vf trim=end_frame=900,tmix=frames=5,framestep=5,setpts=N/(60*TB) -r 60` |

Scoring, per clip and path (`D` = the file under test, `R` = the lossless take):

    ffmpeg -i D -i R -lavfi "[0:v]trim=end_frame=900,format=yuv444p10le,settb=1/300,setpts=N[d];
      [1:v]trim=end_frame=900,format=yuv444p10le,settb=1/300,setpts=N[r];
      [d][r]libvmaf=log_fmt=json:log_path=out.json:n_subsample=2:feature=name=float_ssim|name=psnr" -f null -

On the Frame Blend path the reference chain also runs `tmix=frames=5,framestep=5` after the format.

## Colour matrix and range in VEGAS 21 (#1862)

Measured 2026-12-17 on the same PC, VEGAS Pro 21 build 315, FFmpeg 7.1.1. VMAF cannot see this: it scores
after the same YUV conversion on both sides.

**Short answer: VEGAS reads every codec the Render tab writes with the wrong colour matrix, and the shift
stays in the movie VEGAS renders.** FFmpeg's default RGB to YUV conversion writes BT.601 and tags nothing;
VEGAS 21 decodes all of these files as BT.709. Saturated colours shift (75% green 28 levels darker on G,
below); greys and the range do not. Converting with BT.709 and tagging it makes every codec VEGAS imports
match the source within 1-3 levels, whether VEGAS reads the tags or not, and costs no render time
(`rendering.md`). The arguments that write all four tags:

    -vf scale=out_color_matrix=bt709:out_range=tv,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv

`-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv` given as output options write
only the matrix and the range, so the BT.709 files of the capture rows and of the first bars pass carry only those two tags: `ffprobe -show_streams` shows `color_primaries`
and `color_transfer` as `unknown` (FFmpeg 7.1.1). Set as frame properties by `setparams`, all four reach
the file on FFmpeg 6.1.1, 7.0.2, 7.1.1, 8.1.4 and 9.1 (H.264 NVENC and `prores_aw`), and on 7.1.1 for every
`.mp4` and `.mov` codec below (AVI holds no tags). ProRes has no range field, so ffprobe shows its range as `unknown`; ProRes is limited range
by definition. VEGAS reads both sets the same way (the tables below), so the missing primaries and
transfer tags did not change any result here; they matter to other players.

"Today" in this section is the output Studio wrote until #2128, now the Colours setting's "As in older versions".

**How it was measured.** Two sources, both RGB Ut Video like a capture: SMPTE HD bars
(`smptehdbars=size=2560x1440:rate=300`, converted to `gbrp`; also at 1920x1080 60 fps, 1280x720 120 and
300 fps, 2560x1440 120 fps and 640x480 300 fps) and 30 frames of a real game capture (a 1280x720 120 fps
take from a 25th Anniversary test capture: HUD, kill feed, team flags, blood). Each was rendered with the
Render tab's own arguments ("Commands" above) three ways: untagged (Studio today), BT.709 (the conversion
and tags above), and BT.601 tags only (`-colorspace smpte170m`, same picture as untagged). A second VEGAS 21
(scratch project the source's size; resampling off) placed each file and saved its first frame to PNG
through the script API. VEGAS 21 has two 8-bit pixel formats, **8-bit (video levels)**, the owner's editing
setting, and **8-bit (full range)**; both were run, the bars also in 32-bit full range. To tell which
matrix and range VEGAS used, the file's own YUV codes (decoded by FFmpeg with no conversion) were turned
into RGB with each of BT.601 and BT.709, limited and full input range, and 0-255 ("computer RGB") or 16-235
("studio RGB") output; the closest to VEGAS's frame names what VEGAS did. The right matrix fits with a mean
error of 0.1-0.7 of 255 and the other matrix 3.8-5.1 on the bars, in both 8-bit modes and at every size;
0.44-0.58 against 0.79-1.01 on the capture.

| Codec (Render tab choice) | What FFmpeg writes today | VEGAS reads an untagged file as | Matrix tag read? | Levels: 8-bit (video levels) / 8-bit (full range) | Today's render in VEGAS | With BT.709 and tags |
|---|---|---|---|---|---|---|
| H.264 NVENC, x264 (`.mp4`) | BT.601, limited, no tags | BT.709, limited | Only up to H.264 level 5.2, level 6.1 not (below) | studio RGB / computer RGB | colours shifted | matches |
| HEVC NVENC 8-bit and Main10, x265 (`.mp4`) | BT.601, limited, range tag only | BT.709, limited | yes, at the two sizes run (below) | studio RGB / computer RGB | colours shifted | matches |
| ProRes 422 HQ and 4444 (`prores_aw`), ProRes HQ (`prores_ks`) (`.mov`; 422 and LT, the same decoder, not run) | BT.601, limited, no tags | BT.709, limited | no: neither the ProRes frame header nor the MOV `colr` atom (`-movflags +write_colr`) | studio RGB / computer RGB | colours shifted | matches |
| ProRes 4444 with alpha (`prores_ks`, the HUD pass) | BT.601, limited, no tags | BT.709 at 1280x720, 1920x1080 and 2560x1440, BT.601 at 640x480 | yes (frame header) | computer RGB / computer RGB | colours shifted | matches |
| Uncompressed 4:2:2 (YUY2 `.avi`) | BT.601, limited (AVI holds no tags) | BT.709, limited | - | studio RGB / computer RGB | colours shifted | matches |
| Uncompressed RGB (`bgr24` `.avi`) | RGB | - | - | - | black frame, both modes; written bottom row first since #2068 | - |
| HuffYUV (`.avi`), DNxHR HQ (`.mov`) | - | did not import (as above) | - | - | - | - |

**H.264's tag depends on the stream's level, not its size or frame rate.** VEGAS opens an H.264 file of
level 5.2 or lower with its MAGIX AVC reader (decoding on the GPU with NVDEC on this PC, VEGAS's hardware
decoding left on), which reads the matrix tag; a level 6.1 file goes to its SO4 reader, the one that also opens ProRes, which
ignores it (VEGAS's `fileio_x64.log` names the reader for each file). The BT.601-tagged bars were read as
BT.601 at 1280x720 120 fps (level 4.2), 1280x720 300 fps (5.2), 2560x1440 120 fps (5.2) and 640x480
300 fps (4.2), and as BT.709 at 2560x1440 300 fps (6.1, the size and rate of the bars above and of the owner's captures, which NVENC and
x264 both pick; levels 6.0 and 6.2 not run). Swapping only the level label settles it: x264 2560x1440 300 fps written as level 5.2 was
read as BT.601, H.264 NVENC 1280x720 120 fps written as level 6.1 as BT.709. HEVC (MAGIX HEVC reader) reads
its tag at both sizes run (1280x720 120 fps, 2560x1440 300 fps; HEVC levels 4.1 to 6.2 untested in between). This does not change the fix: BT.709 data is right whichever reader opens it.

How far it shifts, against the source mapped to the levels VEGAS shows:

- Bars, 8-bit (video levels): every untagged codec moves the 75% green bar from (28, 207, 19) to (15, 179,
  14), and red and blue by less; with BT.709 and tags the worst bar is within 1.3 levels (H.264, HEVC),
  0.7 (ProRes), 1.0 (ProRes 4444 with alpha), 2.9 (YUY2). The same at 1920x1080 60 fps (H.264 and HEVC
  NVENC, `prores_aw` 422 HQ, ProRes 4444 with alpha). A BT.601 tag alone fixes HEVC, x265, ProRes 4444
  with alpha and H.264 at level 5.2 or lower, not the rest.
- Bars, 8-bit (full range): the same reading for every codec and tag; the untagged green bar moves from
  (14, 222, 4) to (0, 189, 0), and with BT.709 and tags the worst bar is within 1 level (3 for YUY2).
- The real capture (mostly grey-brown map, so the mean barely moves: G 0.5 levels darker): the 99th
  percentile pixel error is 14-15 levels untagged against 8-9 with BT.709 on H.264 and HEVC, 12 against
  5.5 on `prores_aw` 422 HQ and 4444, 14 against 11 on `prores_ks` HQ, 10 against 1 on ProRes 4444 with
  alpha. Split by how saturated the source pixel is (max minus min of R, G, B): the 97% of pixels below 30
  are within 0.0-0.3 levels of each other untagged and with BT.709 (0.7 for ProRes 4444 with alpha); the 1.1%
  at 90 or more (the red HUD and kill-feed names, team colours, blood) have a mean error of 17.4-20.8
  untagged against 9.5-16.8 with BT.709, and the red-dominant 1.2% the same.
  What is left with BT.709 there is chroma subsampling on thin red text: ProRes 4444 with alpha, which
  keeps full chroma, drops from 15.3 to 0.3.

**Range is read right**: every file is limited range and VEGAS reads it as limited. In an 8-bit (video
levels) project VEGAS keeps video levels (Y 16-235 shows as RGB 16-235, "studio RGB"), except ProRes 4444
with alpha, the HUD pass, which it expands to 0-255, so the HUD layer's blacks and whites sit outside the
main picture's 16-235; whether that shows in a finished render with the HUD over the main picture was not
measured. In an 8-bit (full range) project every codec, the HUD pass included, shows at 0-255.

**VEGAS's render back out keeps the shift.** From an 8-bit (video levels) project, `prores_aw` 422 HQ bars
(untagged, BT.709 with output-option tags, BT.709 with all four tags) were rendered with the owner's master
template (`ProRes HQ - 2560x1440 @ 60fps`, a ProRes 422 HQ `.mov`) and with MAGIX AVC's default 2560x1440 60 fps template. Both
renders are tagged BT.709 limited (all four tags; the ProRes one has no range field) with Y 16-235, so the project's studio RGB comes out at
the right levels. Decoded as tagged, the untagged clip's green bar comes out (0, 189, 0) against the
source's (14, 222, 4), 33 levels on G at full range: the finished movie carries the same shift as the
preview. Both BT.709 clips come out within 0.7 levels on every bar (ProRes) and 1.5 (AVC).

**32-bit full range** (bars only): VEGAS's still from a 32-bit project comes through its view transform,
so its numbers do not compare with the source directly; the untagged rows still sit 13 levels further
from the source on the red bar than the BT.709 rows.

Not covered: other VEGAS versions, VEGAS with hardware decoding off, HDR, frames after the first, and
DNxHR and HuffYUV (they do not import).

## Not measured

- A wider sample: other maps, stock textures, smoke-heavy moments, 1080p, the pre-Anniversary build (#1860).
- VEGAS's own slow motion and Frame Blend plugin in place of the scripted stand-ins (#1861).
- VEGAS's own playback readout: the decode speed above is a render-time stand-in.

## Follow-ups

- #1853: the Render tab's NVENC option renders with constant QP 15 instead of the capped `-cq`, and gained an
  HEVC NVENC choice (PR #1914).
- #1854: ProRes renders through `prores_aw` instead of `prores_ks` (PR #1914); the HUD stream's 4444 with alpha
  stays on `prores_ks`.
- Capture straight to NVENC from HLAE (no render) is measured by #1863 in
  [nvenc_direct_capture.md](nvenc_direct_capture.md), on one PC, three demos and a SATA SSD: on the same
  frames within 0.07 VMAF of the matching HEVC NVENC render; through HLAE's pipe with no game `-preset p6`
  tops out at about 90 fps at 1440p (its captures ran at 72-80 fps), `-preset p4` at about 195.
