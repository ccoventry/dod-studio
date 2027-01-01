"""setup_tools.py downloads over https only, redirects included (#2188), and keeps a file only when its SHA-256 matches (#2148).

Standard library only, unlike this folder's other tests, so CI runs it.

usage: python -m unittest test_setup_tools   (from this folder)
"""
import hashlib, http.server, threading, unittest, urllib.error, urllib.request
from unittest import mock

import setup_tools


class Redirector(http.server.BaseHTTPRequestHandler):
    """`/start` redirects to `/end`, a plain http URL; `/end` answers "done"."""

    def do_GET(self):
        self.server.requests += 1
        if self.path == "/start":
            self.send_response(302)
            self.send_header("Location", f"http://127.0.0.1:{self.server.server_port}/end")
            self.end_headers()
        else:
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"done")

    def log_message(self, *args):
        pass


class RedirectTests(unittest.TestCase):
    def setUp(self):
        self.server = http.server.HTTPServer(("127.0.0.1", 0), Redirector)
        self.server.requests = 0
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.base = f"http://127.0.0.1:{self.server.server_port}"

    def test_the_opener_refuses_a_redirect_to_plain_http(self):
        with self.assertRaises(urllib.error.HTTPError) as caught:
            setup_tools.OPENER.open(self.base + "/start")
        self.assertIn("non-https", str(caught.exception))
        # urllib's own opener follows the same redirect: the server really sends one.
        with urllib.request.urlopen(self.base + "/start") as r:
            self.assertEqual(r.read(), b"done")

    def test_download_refuses_a_plain_http_url_without_a_request(self):
        with self.assertRaises(SystemExit) as caught:
            setup_tools.download(self.base + "/end")
        self.assertIn("non-https", str(caught.exception.code))
        self.assertEqual(self.server.requests, 0)

    def test_a_refused_redirect_ends_the_script_with_one_line(self):
        # The opener raises what HttpsOnlyRedirects raises on an https URL that
        # redirects to plain http; download turns it into one line, not a traceback.
        def redirect_to_http(url):
            req = urllib.request.Request(url)
            return setup_tools.HttpsOnlyRedirects().redirect_request(
                req, None, 302, "Found", {}, "http://example.com/realesrgan.zip")

        with mock.patch.object(setup_tools.OPENER, "open", redirect_to_http):
            with self.assertRaises(SystemExit) as caught:
                setup_tools.download(setup_tools.ZIP)
        message = str(caught.exception.code)
        self.assertIn("non-https", message)
        self.assertIn(setup_tools.ZIP, message)
        self.assertNotIn("\n", message)

    def test_a_redirect_from_https_to_http_is_refused(self):
        handler = setup_tools.HttpsOnlyRedirects()
        req = urllib.request.Request(setup_tools.ZIP)
        with self.assertRaises(urllib.error.HTTPError):
            handler.redirect_request(req, None, 302, "Found", {}, "http://example.com/realesrgan.zip")

    def test_a_redirect_to_another_https_url_is_followed(self):
        handler = setup_tools.HttpsOnlyRedirects()
        req = urllib.request.Request(setup_tools.ZIP)
        new = handler.redirect_request(
            req, None, 302, "Found", {}, "https://objects.githubusercontent.com/realesrgan.zip")
        self.assertEqual(new.full_url, "https://objects.githubusercontent.com/realesrgan.zip")


class FetchTests(unittest.TestCase):
    """fetch keeps a download only when its SHA-256 matches (#2148)."""

    def test_fetch_refuses_a_plain_http_url_before_any_request(self):
        with mock.patch.object(setup_tools.OPENER, "open") as opened:
            with self.assertRaises(SystemExit) as caught:
                setup_tools.fetch("http://example.com/realesrgan.zip", "0" * 64)
        self.assertIn("non-https", str(caught.exception.code))
        opened.assert_not_called()

    def test_fetch_refuses_a_file_whose_hash_differs(self):
        with mock.patch.object(setup_tools, "download", return_value=b"not the zip"):
            with self.assertRaises(SystemExit) as caught:
                setup_tools.fetch(setup_tools.ZIP, setup_tools.ZIP_SHA256)
        self.assertIn("SHA-256", str(caught.exception.code))

    def test_fetch_returns_a_file_whose_hash_matches(self):
        data = b"the expected bytes"
        digest = hashlib.sha256(data).hexdigest()
        with mock.patch.object(setup_tools, "download", return_value=data):
            self.assertEqual(setup_tools.fetch(setup_tools.ZIP, digest), data)


if __name__ == "__main__":
    unittest.main()
