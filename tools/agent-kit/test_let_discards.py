"""Tests for let_discards.py. CI runs them through .github/scripts/test_agent_kit.py; by hand:
python -I -m unittest discover -s tools/agent-kit -p "test_let_discards.py"."""
import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import let_discards as ld


def lines(src):
    return [line for line, _bare in ld.discards(src)]


class CountedTests(unittest.TestCase):
    def test_an_uncommented_discard_is_counted(self):
        self.assertEqual(lines("fn f() {\n    let _ = file.write_all(b);\n}\n"), [2])

    def test_a_comment_on_the_line_or_straight_above_it_lets_it_go(self):
        self.assertEqual(lines("fn f() {\n    let _ = file.flush(); // the reply is best effort\n}\n"), [])
        self.assertEqual(lines("fn f() {\n    // the game may have closed\n    let _ = child.kill();\n}\n"), [])
        self.assertEqual(lines("fn f() {\n    /* the game may have closed */\n    let _ = child.kill();\n}\n"), [])

    def test_a_comment_further_up_or_with_no_text_does_not(self):
        self.assertEqual(lines("fn f() {\n    // why\n\n    let _ = child.kill();\n}\n"), [4])
        self.assertEqual(lines("fn f() {\n    //\n    let _ = child.kill();\n}\n"), [3])
        self.assertEqual(lines("fn f() {\n    x(); // about x\n    let _ = child.kill();\n}\n"), [3])

    def test_a_statement_over_several_lines_is_read_whole(self):
        src = "fn f() {\n    let _ = writeln!(\n        f,\n        \"x\",\n    ); // the log is best effort\n}\n"
        self.assertEqual(lines(src), [])
        src = "fn f() {\n    let _ = app\n        .emit(\"x\", ());\n}\n"
        self.assertEqual(lines(src), [])

    def test_sends_emits_and_removals_need_no_comment(self):
        for call in ("tx.send(1)", "tx.try_send(1)", "app.emit(\"x\", ())", "app.emit_to(\"main\", \"x\", ())",
                     "app.emit_all(\"x\", ())", "app.emit_filter(\"x\", (), |_| true)",
                     "std::fs::remove_file(&tmp)", "fs::remove_dir_all(&scratch)", "remove_dir(&d)"):
            with self.subTest(call=call):
                self.assertEqual(lines(f"fn f() {{\n    let _ = {call};\n}}\n"), [])

    def test_a_socket_write_or_other_send_named_call_is_counted(self):
        for call in ("socket.send_to(&buf, addr)", "crate::preview::send_when_ready(&a)", "sendfile(fd, out)",
                     "app.emitter()"):
            with self.subTest(call=call):
                self.assertEqual(lines(f"fn f() {{\n    let _ = {call};\n}}\n"), [2])

    def test_a_comment_inside_the_statements_brackets_is_not_its_comment(self):
        src = "fn f() {\n    let _ = spawn(move || {\n        // inner\n        work();\n    });\n}\n"
        self.assertEqual(lines(src), [2])
        src = "fn f() {\n    // the summary is best effort\n    let _ = spawn(move || {\n        // inner\n        work();\n    });\n}\n"
        self.assertEqual(lines(src), [])
        src = "fn f() {\n    let _ = spawn(move || { // best effort\n        work();\n    });\n}\n"
        self.assertEqual(lines(src), [])

    def test_a_spawned_closure_that_sends_is_not_a_send(self):
        src = "fn f() {\n    let _ = std::thread::spawn(move || {\n        tx.send(1);\n        done();\n    });\n}\n"
        self.assertEqual(lines(src), [2])

    def test_a_bare_silencer_is_counted_and_marked(self):
        self.assertEqual(ld.discards("fn f(x: u8) {\n    let _ = x;\n    let _ = (a, b);\n    let _ = g(x);\n}\n"),
                         [(2, True), (3, True), (4, False)])

    def test_strings_comments_and_patterns_are_not_discards(self):
        src = ("fn f() {\n    let s = \"let _ = x;\";\n    let r = r#\"let _ = y;\"#;\n"
               "    // let _ = z;\n    if let _ = g() {}\n    while let _ = h() {}\n}\n")
        self.assertEqual(lines(src), [])


class TestCodeTests(unittest.TestCase):
    def test_a_test_module_is_left_out_and_code_after_it_counts(self):
        src = ("#[cfg(test)]\nmod tests {\n    fn t() {\n        let _ = a.b();\n    }\n}\n"
               "fn f() {\n    let _ = c.d();\n}\n")
        self.assertEqual(lines(src), [8])

    def test_all_test_counts_and_any_test_does_not(self):
        self.assertEqual(lines("#[cfg(all(test, windows))]\nmod t {\n    fn t() { let _ = a.b(); }\n}\n"), [])
        self.assertEqual(lines("#[cfg(any(test, windows))]\nmod t {\n    fn t() { let _ = a.b(); }\n}\n"), [3])

    def test_test_files_by_name_and_folder(self):
        for rel in ("native/src/tests.rs", "native/src/a_tests.rs", "native/tests/x.rs", "dod/examples/e.rs",
                    "tests/top.rs"):
            with self.subTest(rel=rel):
                self.assertTrue(ld.is_test_file(rel))
        self.assertFalse(ld.is_test_file("native/src/contests.rs"))


class TreeTests(unittest.TestCase):
    def write(self, root, rel, text):
        path = Path(root) / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def test_a_tree_is_counted_with_its_test_places_left_out(self):
        body = "fn f() {\n    let _ = a.b();\n}\n"
        with tempfile.TemporaryDirectory() as root:
            self.write(root, "native/src/lib.rs", "#[cfg(test)]\nmod test_support;\n#[cfg(test)]\n#[path = \"t.rs\"]\n"
                       "mod other;\nmod shipped;\n" + body)
            self.write(root, "native/src/test_support.rs", body)
            self.write(root, "native/src/test_support/http.rs", body)
            self.write(root, "native/src/t.rs", body)
            self.write(root, "native/src/shipped.rs", body)
            self.write(root, "native/src/shipped/inner.rs", body)
            self.write(root, "native/tests/it.rs", body)
            self.write(root, "target/debug/build/x.rs", body)
            self.write(root, ".git/x.rs", body)
            self.write(root, "studio/node_modules/x.rs", body)
            rows = ld.count(root)
            self.assertEqual([(rel, line) for rel, line, _b in rows],
                             [("native/src/lib.rs", 8), ("native/src/shipped/inner.rs", 2), ("native/src/shipped.rs", 2)])

    def test_a_test_module_of_a_non_mod_file_is_found_in_its_own_folder(self):
        body = "fn f() {\n    let _ = a.b();\n}\n"
        with tempfile.TemporaryDirectory() as root:
            self.write(root, "src/hd.rs", "#[cfg(test)]\nmod fixtures;\n")
            self.write(root, "src/hd/fixtures.rs", body)
            self.write(root, "src/fixtures.rs", body)
            self.assertEqual([rel for rel, _l, _b in ld.count(root)], ["src/fixtures.rs"])

    def test_main_prints_the_count_and_the_list(self):
        with tempfile.TemporaryDirectory() as root:
            self.write(root, "src/lib.rs", "fn f(x: u8) {\n    let _ = a.b();\n    let _ = x;\n}\n")
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(ld.main(["--root", root, "--list"]), 0)
            self.assertEqual(out.getvalue().splitlines(),
                             ["src/lib.rs:2", "src/lib.rs:3  (bare)",
                              "Uncommented `let _ =`: 2 (1 of them bare `let _ = x;` silencers)"])


if __name__ == "__main__":
    unittest.main()
