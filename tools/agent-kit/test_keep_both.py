import unittest

import keep_both


class ResolveTests(unittest.TestCase):
    def test_both_sides_are_kept_ours_first(self):
        text = "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> dev\nb"
        self.assertEqual(keep_both.resolve(text), ("a\nours\ntheirs\nb", 1, []))

    def test_an_open_block_in_ours_gets_its_brace(self):
        text = "<<<<<<< HEAD\n    if x {\n        y();\n=======\n    z();\n>>>>>>> dev\n    }"
        new, _, _ = keep_both.resolve(text)
        self.assertEqual(new, "    if x {\n        y();\n    }\n    z();\n    }")

    def test_a_function_that_lost_its_test_attribute_is_named(self):
        text = ("    #[test]\n<<<<<<< HEAD\n    fn first() {}\n=======\n"
                "    fn second() {}\n>>>>>>> dev\n")
        _, _, bare = keep_both.resolve(text)
        self.assertEqual(bare, ["second"])

    def test_a_function_with_its_own_attribute_is_not_named(self):
        text = ("<<<<<<< HEAD\n    #[test]\n    fn first() {}\n=======\n"
                "    #[test]\n    fn second() {}\n>>>>>>> dev\n")
        self.assertEqual(keep_both.resolve(text)[2], [])

    def test_an_unterminated_block_is_refused(self):
        with self.assertRaises(ValueError):
            keep_both.resolve("<<<<<<< HEAD\nours\n=======\ntheirs\n")


if __name__ == "__main__":
    unittest.main()
