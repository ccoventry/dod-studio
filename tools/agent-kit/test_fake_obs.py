import contextlib
import io
import json
import socket
import struct
import threading
import unittest

import fake_obs as fo

MASK = b"\x0a\x0b\x0c\x0d"


class Client:
    """A websocket client with just what the stand-in needs from one."""

    def __init__(self, port):
        self.socket = socket.create_connection(("127.0.0.1", port), timeout=5)
        self.stream = self.socket.makefile("rb")
        self.socket.sendall(b"GET / HTTP/1.1\r\nHost: localhost\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n")
        self.answer = []
        while line := self.stream.readline().strip():
            self.answer.append(line)

    def send(self, message):
        body = json.dumps(message).encode()
        size = bytes([0x80 | len(body)]) if len(body) < 126 else b"\xfe" + struct.pack(">H", len(body))
        self.socket.sendall(b"\x81" + size + MASK + bytes(b ^ MASK[i % 4] for i, b in enumerate(body)))

    def read(self):
        size = self.stream.read(2)[1]
        if size == 126:
            size = struct.unpack(">H", self.stream.read(2))[0]
        return json.loads(self.stream.read(size))

    def request(self, kind, number="1"):
        self.send({"op": fo.REQUEST, "d": {"requestType": kind, "requestId": number}})
        return self.read()["d"]

    def close(self):
        self.stream.close()
        self.socket.close()


class ServerTests(unittest.TestCase):
    def setUp(self):
        server = socket.create_server(("127.0.0.1", 0))
        self.addCleanup(server.close)
        self.port = server.getsockname()[1]
        self.now = 100.0
        self.running = True
        recorder = fo.Recorder("clip.mp4", clock=lambda: self.now)
        thread = threading.Thread(
            target=fo.serve, args=(server, recorder, 1), kwargs={"clock": lambda: 0 if self.running else 2})
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(setattr, self, "running", False)
        printed = contextlib.redirect_stdout(io.StringIO())
        self.printed = printed.__enter__()
        self.addCleanup(printed.__exit__, None, None, None)

    def client(self):
        client = Client(self.port)
        self.addCleanup(client.close)
        return client

    def test_the_handshake_answers_the_clients_key(self):
        # The key and answer RFC 6455 gives as its example.
        self.assertIn(b"Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", self.client().answer)

    def test_a_client_starts_and_stops_a_recording(self):
        client = self.client()
        self.assertEqual(client.read()["op"], fo.HELLO)
        client.send({"op": fo.IDENTIFY, "d": {"rpcVersion": 1}})
        self.assertEqual(client.read()["op"], fo.IDENTIFIED)

        reply = client.request("StartRecord", "7")
        self.assertEqual((reply["requestId"], reply["requestStatus"]["result"]), ("7", True))
        started = client.read()["d"]["eventData"]
        self.assertEqual((started["outputState"], started["outputPath"]), ("OBS_WEBSOCKET_OUTPUT_STARTED", None))
        self.now = 102.5
        self.assertEqual(client.request("GetRecordStatus")["responseData"],
                         {"outputActive": True, "outputDuration": 2500})

        self.assertEqual(client.request("StopRecord")["responseData"], {"outputPath": "clip.mp4"})
        stopped = client.read()["d"]["eventData"]
        self.assertEqual((stopped["outputState"], stopped["outputPath"]),
                         ("OBS_WEBSOCKET_OUTPUT_STOPPED", "clip.mp4"))
        self.assertFalse(client.request("GetRecordStatus")["responseData"]["outputActive"])
        self.assertEqual([line.split()[1] for line in self.printed.getvalue().splitlines()], ["STARTED", "STOPPED"])

    def test_a_second_client_sees_the_firsts_recording(self):
        first, second = self.client(), self.client()
        first.read(), second.read()
        first.request("StartRecord")
        self.assertEqual(first.read()["op"], fo.EVENT)
        self.assertTrue(second.request("GetRecordStatus")["responseData"]["outputActive"])

    def test_a_long_request_is_read_whole(self):
        client = self.client()
        client.read()
        self.assertEqual(client.request("GetVersion", "x" * 300)["requestId"], "x" * 300)


class PortTests(unittest.TestCase):
    def test_a_port_in_use_is_a_refusal_that_names_it(self):
        with socket.create_server(("127.0.0.1", 0)) as taken:
            port = str(taken.getsockname()[1])
            with contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(fo.main(["--port", port]), 2)
        self.assertIn(port, out.getvalue())


if __name__ == "__main__":
    unittest.main()
