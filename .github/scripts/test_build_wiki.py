"""Tests for build_wiki.py.

Usage: python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_wiki


class Pages(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.pages = build_wiki.pages()
        cls.names = build_wiki.listed_names()

    def test_every_command_is_in_each_list_once(self):
        """Its own page, one section's page, A to Z and the sidebar."""
        section_pages = [build_wiki.section_page(s) for s in build_wiki.SECTIONS]
        for name in self.names:
            link = f"]({name})"
            self.assertIn(f"{name}.md", self.pages)
            self.assertEqual(sum(self.pages[f"{p}.md"].count(link) for p in section_pages), 1, name)
            self.assertEqual(self.pages["Commands-A-to-Z.md"].count(link), 1, name)
            self.assertEqual(self.pages["_Sidebar.md"].count(link), 1, name)

    def test_the_commands_page_keeps_its_name_and_links_every_section(self):
        """Studio's Help opens it by name."""
        text = self.pages["Commands.md"]
        self.assertNotIn("{sections}", text)
        for section in build_wiki.SECTIONS:
            self.assertIn(f"]({build_wiki.section_page(section)})", text)

    def test_no_link_is_dead(self):
        self.assertEqual(build_wiki.dead_links(self.pages), [])
        self.assertEqual(
            build_wiki.dead_links({"A.md": "[x](B) [y](A) [z](https://b.example/c) [i](#in-page)"}),
            ["A.md links to B, which isn't a page"],
        )

    def test_a_command_page_has_its_way_back_and_its_related_titles(self):
        page = self.pages["ds_spec_lock.md"]
        self.assertIn("[Commands](Commands) › [Spectating](Commands-Spectating)", page)
        title = build_wiki.titles(["ds_spec_deathcam"])["ds_spec_deathcam"]
        self.assertIn(f"- [`ds_spec_deathcam`](ds_spec_deathcam): {title}", page)
        self.assertNotIn(".md)", page)

    def test_an_old_name_says_whether_it_still_works(self):
        old = build_wiki.old_names()
        self.assertIn("no longer works", old["ds_hud_deathmsg"][0])
        self.assertTrue(any("ds_view_use_cl_bob" in l and "still works" in l for l in old["ds_view_follow_cl_bob"]))
        self.assertIn("sets nothing", old["ds_hud_hide_mg_hint"][0])

    def test_a_section_with_groups_lists_the_rest_first(self):
        hud = build_wiki.section_of("ds_hud_deathmsg")
        groups = build_wiki.groups_of(hud, ["ds_hud_hide_a", "ds_hud_deathmsg", "ds_hud_crosshair_b"])
        self.assertEqual(groups[0], (build_wiki.REST, ["ds_hud_deathmsg"]))
        self.assertEqual([n for _, names in groups for n in names].count("ds_hud_hide_a"), 1)


class Build(unittest.TestCase):
    def test_only_its_own_stale_pages_are_removed(self):
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder)
            build_wiki.build(out)
            (out / "ds_spec_lock.md").rename(out / "ds_gone.md")
            (out / "Home.md").rename(out / "Old-guide.md")
            for name in ("ds_by_hand.md", "Commands.md"):
                (out / name).write_text("old", encoding="utf-8")
            build_wiki.build(out)
            self.assertFalse((out / "ds_gone.md").exists())
            self.assertFalse((out / "Old-guide.md").exists())
            self.assertEqual((out / "ds_by_hand.md").read_text(encoding="utf-8"), "old")
            self.assertNotEqual((out / "Commands.md").read_text(encoding="utf-8"), "old")
            self.assertTrue((out / "ds_spec_lock.md").exists())


if __name__ == "__main__":
    unittest.main()
