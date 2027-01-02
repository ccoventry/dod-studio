import contextlib
import io
import struct
import tempfile
import unittest
from pathlib import Path

import damage_demo as dd

FRAMES = b"frames" * 10
DIRECTORY = b"directory"
OFFSET = dd.HEADER_SIZE + len(FRAMES)
FIXTURE = Path(__file__).resolve().parents[2] / "test-fixtures" / "ci_fixture.dem"


def demo(offset=OFFSET):
    header = dd.MAGIC.ljust(dd.DIRECTORY_OFFSET_POS, b"\1") + struct.pack("<i", offset)
    return header + FRAMES + DIRECTORY


class DamageTests(unittest.TestCase):
    def test_a_cut_demo_ends_where_its_directory_began_and_names_none(self):
        cut = dd.cut_at_directory(demo())
        self.assertEqual(cut, demo(offset=0)[:OFFSET])

    def test_a_zeroed_demo_differs_only_in_the_offset(self):
        self.assertEqual(dd.without_offset(demo()), demo(offset=0))

    def test_a_demo_with_no_directory_in_the_file_has_nothing_to_cut(self):
        for offset in (0, -1, dd.HEADER_SIZE - 1, len(demo()), len(demo()) + 1):
            with self.subTest(offset=offset), self.assertRaises(dd.Refused):
                dd.cut_at_directory(demo(offset))

    def test_another_kind_of_file_is_refused(self):
        for data in (b"", dd.MAGIC, b"RIFF".ljust(2000, b"\0")):
            with self.subTest(data=data[:8]), self.assertRaises(dd.Refused):
                dd.directory_offset(data)

    def test_a_real_demo_names_a_directory_inside_the_file(self):
        data = FIXTURE.read_bytes()
        self.assertEqual(len(dd.cut_at_directory(data)), dd.directory_offset(data))


class CommandTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.demo = self.folder / "match.dem"
        self.demo.write_bytes(demo())

    def run_main(self, *args):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = dd.main([str(a) for a in args])
        return code, out.getvalue()

    def test_the_copy_is_damaged_and_the_demo_is_not(self):
        copy = self.folder / "dstest_cut.dem"
        self.assertEqual(self.run_main("cut", self.demo, copy)[0], 0)
        self.assertEqual(copy.read_bytes(), dd.cut_at_directory(demo()))
        self.assertEqual(self.demo.read_bytes(), demo())

    def test_a_copy_without_the_test_prefix_is_refused(self):
        code, out = self.run_main("zero", self.demo, self.folder / "copy.dem")
        self.assertEqual((code, (self.folder / "copy.dem").exists()), (2, False))
        self.assertIn("dstest_", out)

    def test_an_existing_file_is_never_written_over(self):
        copy = self.folder / "dstest_mine.dem"
        copy.write_bytes(b"mine")
        self.assertEqual(self.run_main("zero", self.demo, copy)[0], 2)
        self.assertEqual(copy.read_bytes(), b"mine")

    def test_show_prints_the_offset_and_writes_nothing(self):
        code, out = self.run_main("show", self.demo)
        self.assertEqual(code, 0)
        self.assertIn(f"directory offset {OFFSET}", out)
        self.assertEqual(list(self.folder.iterdir()), [self.demo])

    def test_a_missing_demo_is_a_refusal(self):
        self.assertEqual(self.run_main("show", self.folder / "none.dem")[0], 2)


if __name__ == "__main__":
    unittest.main()
