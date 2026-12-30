# Rendering: what sets a render's speed, and what the step-back review checked

How the Render tab turns a captured take into an editing file, what limits how fast it does it, and what the step-back review of this area checked (`step_back_reviews.md`, 2026-12-17), so the next review starts from here. Which codec to render to is measured in [intermediate_codec_comparison.md](intermediate_codec_comparison.md) (#1816), skipping the render in [nvenc_direct_capture.md](nvenc_direct_capture.md) (#1863), the whole path to VEGAS in [capture_to_vegas_path.md](capture_to_vegas_path.md).

## The render today

- One FFmpeg per take, the user's own (the override path, `local/tools/ffmpeg.exe`, else PATH), up to Max Concurrent Renders at once, each with the machine's threads divided between them (`native/src/hlcr/renderer/ffmpeg_args.rs`).
- ProRes choices through `prores_aw` (#1854; 422 is the default), both NVENC choices at `-preset p6 -tune hq -rc constqp -qp 15` (#1853), the HUD pass in `prores_ks` 4444 with alpha. MP4 outputs carry AAC sound, because VEGAS played PCM in MP4 (FFmpeg tags it `ipcm`) as static (159f70dd); MOV and AVI outputs carry PCM.
- **Colours** (Configuration > Render, #2128) decides how RGB becomes YUV, for every codec that stores YUV and for the HUD pass (`renderer/colour_matrix.rs`). **BT.709**, where a fresh install starts, converts with the BT.709 matrix and tags all four fields; an AVI has no such fields, so its comment says it (`BT.709 colours`), which Combine Clips reads. **As in older versions**, where an install from before the setting stays, is FFmpeg's default: the BT.601 matrix, limited range, no colour tags (pure red becomes Y=81, where BT.709 gives 63; `ffprobe` shows `color_space=unknown`). VEGAS 21 reads every one of these files as BT.709, so with the old choice saturated colours shift (#1862, measured in [intermediate_codec_comparison.md](intermediate_codec_comparison.md), "Colour matrix and range in VEGAS 21"). Uncompressed RGB has no matrix, and a Custom render's arguments are the user's. A project's clips match only when they were rendered with one choice.
- `-movflags +write_colr` is not passed: with all four tags set, FFmpeg 7.1, 8.1 and 9.1 write the `colr` atom without it, and the file is byte for byte the same.
- Uncompressed RGB is stored bottom row first with a positive height in the AVI header (`vflip` with the AVI writer's `-flipped_raw_rgb`, `renderer/bottom_up_rows.rs`, #2068). FFmpeg alone writes the top row first and a negative height, which VEGAS 21 shows as a black clip.
- An FFmpeg that stands still is ended and run once more (`native/src/hlcr/ffmpeg_stall.rs`): a render in one piece, a segment, the join of the segments and Combine Clips' join. It stands still when for 5 minutes its report and its file don't move, it uses under 0.5 s of CPU and moves under 1 MiB, and every thread it has waits for another thread. A thread that waits for a drive or for a turn on a busy CPU counts as work, and so does anything Studio can't read, so a slow render is never ended. Three stuck ones aren't either: an FFmpeg stuck inside Windows or a driver, one that keeps using CPU, and one behind a small `ffmpeg.exe` that only starts the real one (Chocolatey and Scoop put such a one on PATH), whose work isn't seen. Cancel is the way out of those. When the second try stands still too, the row says so, the take and the finished segments stay for Retry (segments are kept per FFmpeg: with another one picked, the render starts over), and the activity log has a line for each run that was ended. FFmpeg 8.1 can stop like that at the end of a render: it hung in 4 of its 129 CI jobs of 2026-12-28 and 29, 7.1 and 9.1 in none of 254, and the row's text says so. Its source has a likely cause, not proven: `sch_stop` in `fftools/ffmpeg_sched.c` reopens the decoders' queues without the scheduler's lock, which 9.0 takes; 7.1 and 8.0 don't have the code.

## What sets the pace (measured 2026-12-17)

One PC (16 threads, RTX 3070 Ti, one NVENC engine), FFmpeg 7.1.1, a 4 s 2560x1440 300 fps Ut Video clip of a real game capture (5.5 GB, 82 GB a minute) read from the RAM cache, three runs each, medians; the PC had other work on it. "x" = wall time over the footage's length.

| Run | x | Frames a second |
|---|---|---|
| Ut Video decode only (FFmpeg 7.1.1, 8.1.4 and 9.1 alike) | 0.47 | about 630 |
| Decode and convert to yuv422p10le | 0.64 | 466 |
| ProRes 422 `prores_aw`, one render (CPU 99%) | 2.25 | 133 |
| ProRes 422 `prores_aw`, three at once at `-threads 5` | 2.20 (wall time over all three clips' footage) | 136 in all |
| HEVC NVENC qp 15 p6 (Studio's), one render | 3.16 | 95 |
| HEVC NVENC qp 15 p6, three at once | 3.10 (wall time over all three clips' footage) | 97 in all |
| HEVC NVENC qp 15 p5 / p4 / p1 | 1.93 / 1.51 / 0.96 | 156 / 199 / 312 |
| H.264 NVENC qp 15 p6 / p4 | 1.9 / 1.29 | 156 / 232 |
| Reading an uncached take from a SATA SSD (448 MB/s, no decode) | about 3.1 | about 98 |

Three different limits, depending on codec and drive:

1. **ProRes is CPU-bound** (`prores_aw` uses every thread). Three renders at once finish no sooner than one after another.
2. **NVENC is bound by its preset, on one encoder the renders share.** HEVC p6 stops at about 95 frames a second, the ceiling #1863 measured through HLAE's pipe too (90); three at once share the card's one NVENC engine and total the same. At p4 the same render takes half the time.
3. **A take on a SATA SSD holds every codec to about 3x** by read speed alone (a 1440p 300 fps Ut Video frame is about 4.6 MB). The CPU and encoder limits above show only for takes on NVMe or another fast drive.

The decoder is not the limit: it runs at 0.47x alone and 0.38x for three at once (wall time over all three clips' footage). #1816's "decode only" floor of 2.78x for three takes at once (about 510 MB/s) was most likely the SATA SSD it read them from, and its NVENC rows (about 3.1x for HEVC p6, three at once) match one NVENC engine at p6.

Quality on the same clip (first 900 frames, every 2nd scored, #1816's `libvmaf` graph against the lossless clip; VMAF mean, SSIM, PSNR Y in dB; size per minute of footage): HEVC NVENC qp 15 p6 98.40, 0.99969, 47.4, 2.2 GB; p4 98.36, 0.99969, 47.4, 2.2 GB; p1 98.44, 0.99973, 47.8, 3.9 GB; H.264 NVENC qp 15 p4 98.53, 0.99973, 47.2, 2.5 GB; ProRes 422 `prores_aw` 97.94, 0.99993, 48.0, 27.7 GB; `prores_ks` 96.46, 0.99978, 43.5, 20.5 GB; the lossless clip against itself 99.23. The preset changes NVENC's speed, not its picture. Converting to BT.709 and tagging it, or `-sws_flags accurate_rnd+full_chroma_int`, cost nothing measurable on an HEVC NVENC render (3.17x and 3.19x against 3.16x), and HEVC into `.mov` with PCM renders as fast as into `.mp4` with AAC.

## What the 2026-12-17 review checked

| Option | Verdict | Why |
|---|---|---|
| A newer FFmpeg (8.1.4, 9.1) | Keep 7.1.1 | Decode, `prores_aw` and NVENC within run-to-run noise of 7.1.1; 9.1 changed the colours of x264 takes a little until Studio took their chroma location tag off (#1680) |
| ProRes on the GPU, `prores_ks_vulkan` (present in FFmpeg 8.1.4 and 9.1, not in 7.1.1) | Turned down | 1.75x on 9.1 (3.27x on 8.1.4), but the same picture as `prores_ks` (VMAF 96.42 against `prores_aw`'s 97.94), and needs one of those FFmpeg builds and Vulkan |
| NVENC at `-preset p4` | A small fix, not the review's question | Twice as fast from a fast drive, the same size and quality here and through the pipe (#1863); no faster from a SATA SSD |
| More renders at once | Nothing to change | No faster in total for ProRes or NVENC on this PC |
| HEVC NVENC as the default | Not proposed | The owner kept ProRes 422 (#1917) |
| Skip the render (capture straight to NVENC) | On #1863 | Measured there; the owner decides after its follow-up run |
| BT.709 conversion and colour tags | Measured (#1862); built as the Colours setting (#2128) | Costs no render time, and VMAF cannot see a matrix mismatch; #1862 measured that VEGAS 21 needs it for every codec, and that its own renders keep the shift |

What real use showed (the owner's activity logs, 2026-11-09 to 2026-12-15): 371 of 378 render batches were ProRes 422 at 300 fps, most of them rendered while capturing; no render failed except by cancel; one 10 s clip alone after #1914 rendered in 2.5-2.6x from an NVMe drive, about 27 GB a minute. Most render issues closed in the month before were about the render queue (Clear Queue, Render While Capturing, crash recovery, resumed segments), not about encoding.

Not measured: renders while the game captures, NVENC on cards with more than one encoder, takes read from an NVMe drive rather than the RAM cache.
