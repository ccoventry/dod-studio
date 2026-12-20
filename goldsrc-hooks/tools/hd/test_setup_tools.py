"""setup_tools.py's downloads follow a redirect only to another https URL (#2188).

Standard library only, unlike this folder's other tests, so CI runs it.

usage: python -m unittest test_setup_tools   (from this folder)
"""
import http.server, threading, unittest, urllib.error, urllib.request

import setup_tools


class Redirector(http.server.BaseHTTPRequestHandler):
    """`/start` redirects to `/end`, a plain http URL; `/end` answers "done"."""

    def do_GET(self):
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
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.base = f"http://127.0.0.1:{self.server.server_port}"

    def test_fetch_refuses_a_redirect_to_plain_http(self):
        with self.assertRaises(urllib.error.HTTPError) as caught:
            setup_tools.fetch(self.base + "/start")
        self.assertIn("non-https", str(caught.exception))
        # urllib's own opener follows the same redirect: the server really sends one.
        with urllib.request.urlopen(self.base + "/start") as r:
            self.assertEqual(r.read(), b"done")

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


if __name__ == "__main__":
    unittest.main()
