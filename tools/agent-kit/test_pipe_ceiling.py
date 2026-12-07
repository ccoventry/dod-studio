import unittest

import pipe_ceiling


class PipeCeilingTests(unittest.TestCase):
    def test_the_input_matches_hlaes_goldsrc_pipe(self):
        args = pipe_ceiling.hlae_input_args(2560, 1440)
        self.assertEqual(args[args.index("-pixel_format") + 1], "bgr24")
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

    def test_every_default_encoder_names_its_muxer(self):
        for spec in pipe_ceiling.DEFAULT_ENCODERS:
            self.assertIn("-f", pipe_ceiling.parse_encoder(spec)[1], spec)


if __name__ == "__main__":
    unittest.main()
