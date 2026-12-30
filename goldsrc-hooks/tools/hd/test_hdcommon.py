"""Tests of hdcommon.py's helpers (`python -m unittest discover` in this folder)."""
import glob
import os
import re
import unittest

import hdcommon as C


class Counted(unittest.TestCase):
    def test_a_count_picks_its_word(self):
        self.assertEqual(C.counted(0, "map", "maps"), "0 maps")
        self.assertEqual(C.counted(1, "map", "maps"), "1 map")
        self.assertEqual(C.counted(2, "map", "maps"), "2 maps")

    def test_no_script_prints_a_bracketed_plural(self):
        bracketed = re.compile(r"\}(?: [\w-]+)+\((?:s|es|ies)\)")
        self.assertTrue(bracketed.search('f"{n} kill-feed icon' + '(s)"'))
        for path in glob.glob(os.path.join(C.HERE, "*.py")):
            with open(path, encoding="utf-8") as script:
                self.assertEqual(bracketed.findall(script.read()), [], os.path.basename(path))


if __name__ == "__main__":
    unittest.main()
