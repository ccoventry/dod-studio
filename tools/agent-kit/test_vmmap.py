import unittest

import vmmap

MB = vmmap.MB


def region(base, size, state, kind=vmmap.MEM_PRIVATE, alloc=None, name=None):
    return {"base": base, "alloc_base": base if alloc is None else alloc, "size": size,
            "state": state, "type": kind, "name": name}


class SummaryTests(unittest.TestCase):
    def test_free_gaps_are_listed_largest_first(self):
        s = vmmap.summarize([region(0x10000, 2 * MB, vmmap.MEM_FREE, 0),
                             region(0x400000, 9 * MB, vmmap.MEM_FREE, 0)])
        self.assertEqual(s["free"], [9 * MB, 2 * MB])

    def test_reserved_and_committed_parts_of_one_allocation_make_one_span(self):
        s = vmmap.summarize([region(0x1000000, 4 * MB, vmmap.MEM_COMMIT),
                             region(0x1400000, 12 * MB, vmmap.MEM_RESERVE, alloc=0x1000000)])
        self.assertEqual(s["spans"][0x1000000], [16 * MB, 4 * MB])
        self.assertEqual(s["reserve"], 12 * MB)
        self.assertEqual(s["commit"]["private"], 4 * MB)

    def test_mapped_files_are_grouped_by_name(self):
        s = vmmap.summarize([region(0x2000000, MB, vmmap.MEM_COMMIT, vmmap.MEM_MAPPED, name="a.wad"),
                             region(0x2100000, MB, vmmap.MEM_COMMIT, vmmap.MEM_MAPPED, name="a.wad"),
                             region(0x2200000, MB, vmmap.MEM_COMMIT, vmmap.MEM_MAPPED)])
        self.assertEqual(s["mapped"]["a.wad"], 2 * MB)
        self.assertEqual(s["mapped"]["(anonymous)"], MB)

    def test_a_region_crossing_the_top_counts_only_up_to_it(self):
        s = vmmap.summarize([region(vmmap.TOP - MB, 3 * MB, vmmap.MEM_FREE, 0),
                             region(vmmap.TOP, MB, vmmap.MEM_FREE, 0)])
        self.assertEqual(s["free"], [MB])

    def test_the_report_names_the_largest_gap(self):
        lines = vmmap.report(vmmap.summarize([region(0x10000, 5 * MB, vmmap.MEM_FREE, 0)]))
        self.assertIn("free total 5 MB in 1 gaps; largest: [5.0] MB", lines)


if __name__ == "__main__":
    unittest.main()
