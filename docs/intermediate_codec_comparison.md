# Which codec to render 300 fps clips to for VEGAS: quality against time (#1816)

Measured 2026-12-07 on one PC (16 threads, RTX 3070 Ti, FFmpeg 7.1.1, VEGAS Pro 21). The question: after
HLAE captures a clip losslessly (Ut Video, 2560x1440 at 300 fps), which codec should the Render tab turn it
into for VEGAS, where the 300 fps clips are slowed down or blended back to normal speed?

## Short answer

- **HEVC (or H.264) on NVENC at a constant QP of 15** is the best value: about 3x the footage length to
  render with three renders at once (ProRes 422 through `prores_ks` takes about 11x), 2.6 GB per minute
  (ProRes 422: 20.5 GB), and closer to the lossless capture than ProRes HQ on every measure. VEGAS 21 imports it
  and decodes it as fast as ProRes.
- **Studio's NVENC option today (`h264_nvenc -cq 15`) is capped**: at 1440p 300 fps NVENC's VBR mode stops at
  about 115-120 Mb/s whatever the `-cq` value (cq 1, 15, 20 and 25 all gave the same size), so "cq 15" there is
  really about constant QP 22. Constant QP (`-rc constqp -qp 15`) is what the numbers below call qp 15.
- **ProRes through `prores_ks` is the slowest option measured and not the best quality.** `prores_aw`
  (FFmpeg's other ProRes encoder, frame-threaded) renders ProRes 422 in 3.9x instead of 11.2x and scores
  higher than `prores_ks` HQ, at 1.5x the file size of `prores_ks` 422.
- **Maximum quality that VEGAS still imports:** HEVC NVENC Main10 at qp 12 (3.3x, 3.8 GB per minute), within
  0.3 VMAF of the lossless capture after the upload encode. HuffYUV and CineForm score as well but VEGAS 21
  does not read them without extra codecs installed.
- **Fastest acceptable:** H.264 NVENC qp 15 (2.9x, the fastest row that stays within a point of the lossless
  capture), or HEVC NVENC qp 20 for the smallest files (1.2 GB per minute) at about `prores_aw` 422's
  quality.
- **Frame Blend at normal speed hides the codec:** after blending 5 frames into one and a 24 Mb/s upload
  encode, every codec here lands within about 3 VMAF points of the lossless source, and the upload encode,
  not the intermediate, is what limits the picture.

## How it was measured

- **Clips:** three 6 s clips from `solifotw-ryanemo`, `solifotw-baush2` and `solifotw-stamp2` (three
  recorders), played on the 25th Anniversary build with HD textures on (`dod_addon`, very fine detail: a
  harder case than stock textures), captured by HLAE straight to Ut Video (`-c:v utvideo -pix_fmt gbrp`) at
  `mirv_movie_fps 300`. Capture ran at 72-110 fps (2.7-4.2x the clip's length) with the game in front.
- **Render:** each codec from the same Ut Video takes, the three clips at once with 5 FFmpeg threads each
  (what the Render tab does with three renders on 16 threads). Just decoding the three Ut Video takes takes
  2.7x the footage length, so no render can beat that: every NVENC, x264 and DNxHR row sits at 2.7-3.9x.
  Another test's game was running during most renders; all rows shared that load.
- **Quality:** VMAF (`vmaf_v0.6.1`), SSIM and PSNR from FFmpeg's `libvmaf`, against the lossless takes, on
  3 s of each clip (every 2nd frame scored), both sides converted to 10-bit 4:4:4. Three paths:
  1. the 300 fps intermediate itself, frame by frame;
  2. slow motion: the intermediate played at 60 fps (5x slow, every frame shown) and encoded as a YouTube
     upload would be (`libx264 -preset fast`, 24 Mb/s, 1440p60), scored against the lossless frames;
  3. Frame Blend: FFmpeg's `tmix=frames=5`, every 5th frame kept (60 fps), as a scripted stand-in for VEGAS's
     Frame Blend plugin, then the same upload encode, scored against the same blend of the lossless frames.
  The lossless source scored against itself gives 99.64 (VMAF does not reach 100 on a still first frame):
  read the rows against that.
- **VEGAS 21:** a second VEGAS (scratch project only) imported each codec's first clip through its script
  API, then rendered 600 source frames of it at 0.2x speed (every 300 fps frame shown at 60p) to a small
  720p file, timed: the frames VEGAS decodes per second. 60 is what slow-motion playback needs, 300 what
  Frame Blend at normal speed needs.

## Results

Render = wall time for the three clips as a multiple of the footage (18 s). VMAF as mean / worst 1% of frames.

| Codec and settings | Render | GB per min | Intermediate VMAF | PSNR (dB) | Slow motion after upload | Frame Blend after upload | VEGAS 21 |
|---|---|---|---|---|---|---|---|
| Ut Video (the capture, no render) | 0 | 85 | 99.64 / 97.43 | identical | 97.06 / 90.76 | 89.62 / 74.39 | does not import |
| HuffYUV 4:2:2 (Studio) | 5.0x | 62 | 99.62 / 97.30 | 58.4 | 97.06 / 90.92 | 89.85 / 74.43 | does not import |
| CineForm, default quality (`cfhd`) | 4.9x | 61 | 99.56 / 97.00 | 55.7 | 96.71 / 90.53 | 89.54 / 74.30 | does not import |
| CineForm quality 6 | 4.1x | 35 | 99.38 / 96.29 | 49.9 | 96.41 / 90.27 | 89.43 / 73.95 | does not import |
| H.264 NVENC qp 15 | 2.9x | 3.1 | 99.24 / 95.86 | 47.0 | 96.70 / 90.67 | 89.50 / 74.45 | imports, 98 fps |
| HEVC NVENC qp 15 | 3.1x | 2.6 | 99.16 / 95.71 | 47.1 | 96.51 / 90.55 | 89.52 / 73.95 | imports, 116 fps |
| HEVC NVENC Main10 qp 12 | 3.3x | 3.8 | 99.41 / 96.50 | 49.7 | 96.82 / 90.91 | 89.51 / 74.27 | imports, 82 fps |
| HEVC NVENC qp 10 | 3.3x | 5.2 | 99.41 / 96.35 | 49.9 | 96.84 / 90.56 | 89.62 / 74.26 | imports, 104 fps |
| HEVC NVENC qp 20 | 3.2x | 1.2 | 98.33 / 94.00 | 43.7 | 95.59 / 88.79 | 89.01 / 72.49 | imports, 115 fps |
| HEVC NVENC all-intra qp 15 | 3.6x | 21 | 99.28 / 95.97 | 50.1 | 96.24 / 90.36 | 89.37 / 74.20 | imports, 103 fps |
| ProRes HQ (`prores_aw`) | 4.5x | 46 | 99.13 / 95.43 | 53.1 | 96.09 / 90.10 | 89.02 / 74.55 | imports, 83 fps |
| ProRes 422 (`prores_aw`) | 3.9x | 30 | 98.74 / 94.47 | 47.8 | 95.58 / 89.45 | 88.80 / 75.01 | imports, 98 fps |
| DNxHR SQ | 3.5x | 19 | 98.43 / 93.96 | 42.5 | 94.61 / 88.07 | 87.83 / 70.83 | does not import |
| DNxHR HQ (Studio) | 3.8x | 29 | 98.40 / 93.85 | 45.0 | 94.72 / 87.77 | 87.63 / 71.40 | does not import |
| ProRes HQ (`prores_ks`, Studio) | 11.6x | 31 | 97.68 / 91.69 | 46.0 | 94.12 / 88.25 | 87.36 / 73.45 | imports, 108 fps |
| HEVC NVENC Main10 cq 15 (capped) | 3.6x | 0.7 | 97.60 / 90.93 | 42.6 | 94.63 / 85.80 | 89.12 / 74.04 | imports, 125 fps |
| x265 CRF 16 fast | 5.8x | 1.0 | 97.34 / 92.42 | 42.1 | 94.45 / 88.87 | 89.00 / 74.29 | imports, 145 fps |
| H.264 NVENC cq 15 (Studio's NVENC, capped) | 2.8x | 0.9 | 97.30 / 91.32 | 41.8 | 94.80 / 88.05 | 88.76 / 72.34 | imports, 106 fps |
| HEVC NVENC cq 15 (capped) | 3.3x | 0.7 | 97.29 / 90.83 | 42.3 | 94.51 / 85.78 | 88.65 / 73.81 | imports, 125 fps |
| x264 CRF 16 fast (Studio) | 3.9x | 1.1 | 97.25 / 92.03 | 41.9 | 94.73 / 87.86 | 88.98 / 73.71 | imports, 117 fps |
| ProRes 422 (`prores_ks`, Studio's default) | 11.2x | 21 | 95.88 / 89.14 | 41.6 | 92.43 / 86.78 | 86.37 / 73.24 | imports, 90-114 fps |
| ProRes LT (`prores_ks`, Studio) | 11.8x | 14 | 92.97 / 85.77 | 38.7 | 89.73 / 83.71 | 84.89 / 72.80 | imports, 74-123 fps |
| x264 all-intra CRF 16 fast | 3.0x | 4.8 | 89.88 / 84.45 | 37.2 | 86.94 / 81.52 | 85.77 / 71.23 | imports, 151 fps |
| H.264 NVENC all-intra cq 15 (capped) | 2.7x | 0.9 | 45.46 / 31.97 | 30.4 | 43.60 / 29.30 | 55.81 / 39.91 | imports, 167 fps |

Not in VEGAS 21 on this PC: Ut Video, HuffYUV and MagicYUV AVIs (they need their Video for Windows codecs
installed), CineForm and DNxHR in `.mov`, and HEVC NVENC 4:4:4 and lossless. VEGAS 21 also caps a project
at 240 fps, so 300 fps clips always sit in a slower project.

## What it means

- **Slow motion** is where the intermediate shows: every frame is seen on its own. Studio's default ProRes 422
  loses 4.6 VMAF points against the lossless capture after the upload encode (92.43 against 97.06); NVENC
  qp 15 loses about half a point. ProRes HQ through `prores_ks` loses 2.9.
- **Normal speed with Frame Blend**: the blend averages five frames, which hides most compression noise, and
  the 24 Mb/s upload encode then costs 10 points whatever came before it. The spread between codecs is about
  3 points and every one imports-and-plays the same.
- **On YouTube**: YouTube re-encodes the upload again at a lower bitrate. A 3-5 VMAF point loss on the slow
  motion path (ProRes 422 `prores_ks`) is at the edge of visible on fine textures; the sub-point differences
  between NVENC qp 15, CineForm, HuffYUV and the lossless capture are not.
- **VEGAS playback**: every row VEGAS imports decodes at 70-170 frames a second here, enough for slow-motion
  playback at 60p; none reaches the 300 that Frame Blend at normal speed would need for real-time playback,
  so that path previews below real time whichever codec is picked.
- **Is `prores_ks` single-threaded?** No, but it is slow per thread. One render of one clip: `prores_ks` 422
  took 125x the footage with 1 thread, 40x with 5 and 18x with 16 (the old "17x" figure); `prores_aw` 422
  took 23x, 5.6x and 4.1x. Three renders at once with 5 threads each gave 11.2x and 3.9x.
- **Why NVENC wins at 300 fps:** at 300 fps neighbouring frames are nearly the same, so a long-GOP codec
  spends almost nothing on most frames; an intra-only codec (ProRes, DNxHR, CineForm, all-intra H.264/H.265)
  pays for every frame in full.

## Not measured

- Capture straight to NVENC from HLAE (no render): the quality is the matching NVENC row's, since the pipe runs
  the same encoder; whether the capture still keeps up at 1440p 300 fps was not tested.
- Smoke-heavy moments: the three clips have fast turns, gunfire and HD textures but little smoke.
- VEGAS's own playback readout: the decode speed above is a render-time stand-in.
- VEGAS decode speed while the CPU is busy: with FFmpeg scoring jobs running beside it, the same HEVC files
  decoded at 4-8 frames a second instead of 80-115. Preview speed depends on what else runs during an edit.

## Follow-ups

- #1853: the Render tab's NVENC option renders with constant QP instead of the capped `-cq`, and gains an HEVC
  NVENC choice.
- #1854: ProRes through `prores_aw` instead of `prores_ks`.
