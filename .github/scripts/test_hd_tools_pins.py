"""Tests for hd_tools_pins.py. No network.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from hd_tools_pins import pins  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent.parent

SAMPLE = '''
    Wheel {
        module: "numpy",
        url: "https://files.pythonhosted.org/packages/3c/a1/x/numpy-2.5.3-cp312-cp312-win_amd64.whl",
    },
    Wheel {
        module: "PIL",
        url: "https://files.pythonhosted.org/packages/45/89/x/pillow-12.3.0-cp312-cp312-win_amd64.whl",
    },
    Wheel {
        module: "scipy",
        url: "https://files.pythonhosted.org/packages/39/e7/x/scipy-1.18.1-cp312-cp312-win_amd64.whl",
    },
'''


class PinsTests(unittest.TestCase):
    def test_versions_come_from_the_wheel_file_names(self):
        self.assertEqual(pins(SAMPLE), ["numpy==2.5.3", "pillow==12.3.0", "scipy==1.18.1"])

    def test_a_missing_package_fails(self):
        without_scipy = SAMPLE.replace("scipy-1.18.1", "other-1.0")
        with self.assertRaisesRegex(ValueError, "one scipy wheel URL, found 0"):
            pins(without_scipy)

    def test_two_wheels_for_one_package_fail(self):
        with self.assertRaisesRegex(ValueError, "one numpy wheel URL, found 2"):
            pins(SAMPLE + SAMPLE.split("},")[0])

    def test_the_apps_own_list_gives_all_three(self):
        # The file CI reads: a rewrite of WHEELS that this stops matching
        # fails here, not as an install with no pins.
        text = (ROOT / "native" / "src" / "hd" / "python.rs").read_text(encoding="utf-8")
        self.assertEqual([p.split("==")[0] for p in pins(text)], ["numpy", "pillow", "scipy"])


if __name__ == "__main__":
    unittest.main()
