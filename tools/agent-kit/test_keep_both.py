import unittest

import keep_both


class ResolveTests(unittest.TestCase):
    def test_both_sides_are_kept_ours_first(self):
        text = "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> dev\nb"
        self.assertEqual(keep_both.resolve(text), ("a\nours\ntheirs\nb", 1, []))

    def test_an_open_block_in_ours_gets_its_brace(self):
        # Ours opens an `if let` block whose `}` is shared context below the conflict.
        text = ("<<<<<<< HEAD\n    if let Some(x) = a {\n        y(x);\n=======\n"
                "    if let Some(z) = b {\n        w(z);\n>>>>>>> dev\n    }")
        new, _, _ = keep_both.resolve(text)
        self.assertEqual(new, "    if let Some(x) = a {\n        y(x);\n    }\n"
                              "    if let Some(z) = b {\n        w(z);\n    }")

    def test_a_brace_closed_then_one_opened_still_counts_as_open(self):
        text = ("<<<<<<< HEAD\n    }\n    fn new() {\n        a();\n=======\n"
                "        b();\n>>>>>>> dev\n    }")
        new, _, _ = keep_both.resolve(text)
        self.assertEqual(new.split("\n")[3], "    }")

    def test_braces_in_strings_and_comments_are_not_counted(self):
        self.assertEqual(keep_both.unmatched_opens(['let s = "{";', "// {", "let c = '{';"]), 0)

    def test_an_added_brace_keeps_the_files_crlf(self):
        text = "<<<<<<< HEAD\r\n    if x {\r\n=======\r\n    z();\r\n>>>>>>> dev\r\n"
        new, _, _ = keep_both.resolve(text)
        self.assertIn("    }\r\n", new)

    def test_a_diff3_base_section_is_dropped(self):
        text = "<<<<<<< HEAD\nours\n||||||| base\nold\n=======\ntheirs\n>>>>>>> dev"
        self.assertEqual(keep_both.resolve(text)[0], "ours\ntheirs")

    def test_a_function_that_lost_its_test_attribute_is_named(self):
        text = ("    #[test]\n<<<<<<< HEAD\n    fn first() {}\n=======\n"
                "    fn second() {}\n>>>>>>> dev\n")
        _, _, bare = keep_both.resolve(text)
        self.assertEqual(bare, ["second"])

    def test_a_comment_above_the_function_does_not_hide_it(self):
        text = ("    #[test]\n<<<<<<< HEAD\n    fn first() {}\n=======\n"
                "    /// Docs.\n    unsafe fn second() {}\n>>>>>>> dev\n")
        self.assertEqual(keep_both.resolve(text)[2], ["second"])

    def test_a_function_with_its_own_attribute_is_not_named(self):
        text = ("<<<<<<< HEAD\n    #[test]\n    fn first() {}\n=======\n"
                "    #[test]\n    fn second() {}\n>>>>>>> dev\n")
        self.assertEqual(keep_both.resolve(text)[2], [])

    def test_an_unterminated_block_is_refused(self):
        with self.assertRaises(ValueError):
            keep_both.resolve("<<<<<<< HEAD\nours\n=======\ntheirs\n")


if __name__ == "__main__":
    unittest.main()
