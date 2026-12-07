import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock

import pipe_ceiling

# A stand-in for FFmpeg: reads frames from stdin like an encoder, or writes them like a decoder.
CHILD = """
import sys, time
mode = sys.argv[1]
if mode == "flood":
    # An encoder that warns a lot before it reads a frame: more than any pipe holds.
    sys.stderr.write("w" * 200000)
    sys.stderr.flush()
if mode == "hang":
    time.sleep(120)
    sys.exit(0)
if mode == "fail":
    print("Unrecognized option 'bogus'.", file=sys.stderr)
    sys.exit(3)
if mode == "emit":
    sys.stdout.buffer.write(b"x" * int(sys.argv[2]))
    sys.exit(0)
total = 0
while True:
    chunk = sys.stdin.buffer.read(1 << 16)
    if not chunk:
        break
    total += len(chunk)
print(f"got {total} bytes", file=sys.stderr)
"""

FRAME = 64 * 1024
COUNT = 20  # 1.3 MB in all: more than a pipe holds on Windows (4 KB) or Linux (64 KB)


class PipeCeilingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp()
        cls.child = os.path.join(cls.tmp, "stand_in.py")
        with open(cls.child, "w", encoding="utf-8") as f:
            f.write(CHILD)
        cls.frames = bytearray(FRAME * COUNT)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def cmd(self, *args):
        return [sys.executable, "-I", self.child, *args]

    def encode(self, mode, timeout=30):
        """run_encoder on a thread, so a hang fails the test instead of stalling the whole run."""
        out = {}
        t = threading.Thread(target=lambda: out.setdefault(
            "r", pipe_ceiling.run_encoder(self.cmd(mode), self.frames, FRAME, COUNT, timeout)), daemon=True)
        t.start()
        t.join(60)
        self.assertFalse(t.is_alive(), f"run_encoder did not return for a '{mode}' child")
        return out["r"]

    def test_the_input_matches_hlaes_goldsrc_pipe(self):
        args = pipe_ceiling.hlae_input_args(2560, 1440)
        self.assertEqual(args[args.index("-pixel_format") + 1], "bgr24")
        self.assertEqual(args[args.index("-loglevel") + 1], "repeat+level+warning")
        self.assertEqual(args[args.index("-video_size") + 1], "2560x1440")
        self.assertEqual(args[args.index("-framerate") + 1], "300")
        self.assertEqual(args[-1], "setsar=sar=1/1,vflip")

    def test_an_encoder_spec_splits_at_the_first_equals(self):
        label, opts = pipe_ceiling.parse_encoder("p4=-c:v hevc_nvenc -preset p4 -x265-params a=b -f mp4")
        self.assertEqual(label, "p4")
        self.assertEqual(opts, ["-c:v", "hevc_nvenc", "-preset", "p4", "-x265-params", "a=b", "-f", "mp4"])

    def test_a_spec_without_a_label_is_its_own_label(self):
        label, opts = pipe_ceiling.parse_encoder("-f null")
        self.assertEqual(label, "-f null")
        self.assertEqual(opts, ["-f", "null"])

    def test_an_equals_inside_an_option_is_not_a_label(self):
        label, opts = pipe_ceiling.parse_encoder("-vf scale=1280:720 -f null")
        self.assertEqual(label, "-vf scale=1280:720 -f null")
        self.assertEqual(opts, ["-vf", "scale=1280:720", "-f", "null"])

    def test_every_default_encoder_names_its_muxer(self):
        for spec in pipe_ceiling.DEFAULT_ENCODERS:
            self.assertIn("-f", pipe_ceiling.parse_encoder(spec)[1], spec)

    def test_the_ram_is_said_before_decoding(self):
        self.assertEqual(pipe_ceiling.ram_note(450, 2560, 1440), "450 frames of 2560x1440 = 5.0 GB in RAM")

    def test_every_frame_reaches_the_encoder_and_is_timed(self):
        r = self.encode("read")
        self.assertTrue(r.ok, r.line("read"))
        self.assertEqual(r.sent, COUNT)
        self.assertIn(f"got {FRAME * COUNT} bytes", r.stderr)
        self.assertGreater(r.wall, 0)
        self.assertIn("fps", r.line("read"))
        self.assertIn("start-up included", r.line("read"))

    def test_an_encoder_flooding_stderr_does_not_hang_the_pipe(self):
        r = self.encode("flood")
        self.assertTrue(r.ok, r.line("flood"))
        self.assertIn(f"got {FRAME * COUNT} bytes", r.stderr)

    def test_a_failing_encoder_reports_its_error(self):
        r = self.encode("fail")
        self.assertFalse(r.ok)
        self.assertEqual(r.returncode, 3)
        self.assertIn("FFmpeg failed (3)", r.line("bad"))
        self.assertIn("Unrecognized option 'bogus'", r.line("bad"))

    def test_a_stalled_encoder_is_killed_at_the_timeout(self):
        t0 = time.perf_counter()
        r = self.encode("hang", timeout=1)
        self.assertLess(time.perf_counter() - t0, 30)
        self.assertTrue(r.timed_out)
        self.assertIsNotNone(r.returncode)
        self.assertFalse(r.ok)
        self.assertIn("FFmpeg killed", r.line("hang"))

    def test_an_encoder_is_ended_when_the_writing_stops_early(self):
        """An error that is not the child's (Ctrl+C, a bug) still ends the child on the way out."""
        started = []
        real_popen = subprocess.Popen

        class StopOnSecondFrame:
            def __init__(self, inner):
                self.inner, self.writes = inner, 0

            def write(self, data):
                self.writes += 1
                if self.writes == 2:
                    raise RuntimeError("stopped")
                return self.inner.write(data)

            def close(self):
                self.inner.close()

        def popen(*args, **kwargs):
            proc = real_popen(*args, **kwargs)
            proc.stdin = StopOnSecondFrame(proc.stdin)
            started.append(proc)
            return proc

        with mock.patch.object(pipe_ceiling.subprocess, "Popen", popen):
            with self.assertRaises(RuntimeError):
                pipe_ceiling.run_encoder(self.cmd("read"), self.frames, FRAME, COUNT, 30)
        self.assertEqual(len(started), 1)
        self.assertIsNotNone(started[0].poll(), "the child outlived run_encoder")

    def test_a_decode_keeps_whole_frames_in_one_buffer(self):
        d = pipe_ceiling.read_frames(self.cmd("emit", str(FRAME * 2 + 100)), FRAME, 5, 30)
        self.assertEqual(d.returncode, 0)
        self.assertEqual(d.count, 2)
        self.assertEqual(len(d.frames), FRAME * 5)
        self.assertFalse(d.timed_out)

    def test_a_failed_decode_reports_its_error(self):
        d = pipe_ceiling.read_frames(self.cmd("fail"), FRAME, 5, 30)
        self.assertEqual(d.returncode, 3)
        self.assertEqual(d.count, 0)
        self.assertIn("Unrecognized option 'bogus'", d.stderr)

    def test_a_missing_ffprobe_names_the_video(self):
        with self.assertRaises(SystemExit) as cm:
            pipe_ceiling.video_size(os.path.join(self.tmp, "ffmpeg"), "take.avi", timeout=10)
        self.assertIn("take.avi", str(cm.exception.code))


if __name__ == "__main__":
    unittest.main()
