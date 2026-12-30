r"""A stand-in for OBS: enough of its websocket (v5, no password) to be told to start and stop.

    fake_obs.py [--port 4466] [--seconds 300] [--output-path x.mp4]

For a test of what sends OBS its start and stop, without OBS and without a recording. It prints
the time of each start and stop, as `1767100000.123 STARTED`. It listens on this PC only
(127.0.0.1), by default not on OBS's own port, 4455, so the user's OBS is left alone: point the
program under test at the port.

What it does not do: every request is answered as done, with an empty reply unless it is
GetRecordStatus or StopRecord. So Studio's own check of OBS before a capture finds requests
missing, and nothing here shows how a client takes a refusal; `native/src/obs/fake_obs.rs` is the
stand-in for the Rust client's tests. The stop names `--output-path`, but no file is written. Only
the connection that asked for a start or a stop hears of it.
"""
import argparse
import base64
import hashlib
import json
import socket
import struct
import sys
import threading
import time

# RFC 6455's fixed text, hashed with the client's key in the handshake's answer.
HANDSHAKE_GUID = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
TEXT = 1
# obs-websocket's message kinds.
HELLO, IDENTIFY, IDENTIFIED, EVENT, REQUEST, RESPONSE = 0, 1, 2, 5, 6, 7
DONE = 100
# OBS reports a start or stop a moment after it has answered the request.
EVENT_DELAY_S = 0.07


class Recorder:
    """What the stand-in pretends to record. One for all its connections, as in OBS."""

    def __init__(self, output_path, clock=time.time):
        self.output_path = output_path
        self.clock = clock
        self.since = None

    def answer(self, kind):
        """The reply to one request, and the state it changed to, if it did."""
        if kind == "GetRecordStatus":
            running = self.since is not None
            return {"outputActive": running,
                    "outputDuration": int((self.clock() - self.since) * 1000) if running else 0}, None
        if kind == "StartRecord":
            self.since = self.clock()
            return {}, "STARTED"
        if kind == "StopRecord":
            self.since = None
            return {"outputPath": self.output_path}, "STOPPED"
        return {}, None

    def event(self, state):
        """OBS's news that recording has started or stopped."""
        stopped = state == "STOPPED"
        return {"eventType": "RecordStateChanged", "eventIntent": 64,
                "eventData": {"outputActive": not stopped, "outputState": f"OBS_WEBSOCKET_OUTPUT_{state}",
                              "outputPath": self.output_path if stopped else None}}


# ── The websocket ────────────────────────────────────────────────────────────

def accept_key(key):
    return base64.b64encode(hashlib.sha1(key + HANDSHAKE_GUID).digest())


def shake_hands(stream, connection):
    key = b""
    while line := stream.readline().strip():
        name, _, value = line.partition(b":")
        if name.lower() == b"sec-websocket-key":
            key = value.strip()
    connection.sendall(b"\r\n".join([
        b"HTTP/1.1 101 Switching Protocols", b"Upgrade: websocket", b"Connection: Upgrade",
        b"Sec-WebSocket-Accept: " + accept_key(key), b"", b""]))


def text_frame(message):
    """`message` as one unmasked text frame, as a server sends it."""
    body = json.dumps(message).encode()
    if len(body) < 126:
        size = bytes([len(body)])
    else:
        size = bytes([126]) + struct.pack(">H", len(body))
    return bytes([0x80 | TEXT]) + size + body


def read_exactly(stream, count):
    data = stream.read(count)
    if len(data) < count:
        raise EOFError
    return data


def read_message(stream):
    """The client's next message, or None once it closes. A client's frames are always masked."""
    kind, size = read_exactly(stream, 2)
    size &= 0x7F
    if size == 126:
        size = struct.unpack(">H", read_exactly(stream, 2))[0]
    elif size == 127:
        size = struct.unpack(">Q", read_exactly(stream, 8))[0]
    mask = read_exactly(stream, 4)
    body = bytes(byte ^ mask[i % 4] for i, byte in enumerate(read_exactly(stream, size)))
    return json.loads(body) if kind & 0x0F == TEXT else None


# ── The server ───────────────────────────────────────────────────────────────

def talk(connection, recorder):
    """Answers one client until it hangs up."""
    def send(kind, data):
        connection.sendall(text_frame({"op": kind, "d": data}))

    try:
        with connection, connection.makefile("rb") as stream:
            shake_hands(stream, connection)
            send(HELLO, {"rpcVersion": 1})
            while message := read_message(stream):
                if message["op"] == IDENTIFY:
                    send(IDENTIFIED, {"negotiatedRpcVersion": 1})
                elif message["op"] == REQUEST:
                    respond(send, recorder, message["d"])
    except (EOFError, OSError):
        pass  # the client went without a goodbye: nothing is left to answer


def respond(send, recorder, request):
    kind = request["requestType"]
    reply, state = recorder.answer(kind)
    send(RESPONSE, {"requestType": kind, "requestId": request["requestId"],
                    "requestStatus": {"result": True, "code": DONE}, "responseData": reply})
    if state:
        time.sleep(EVENT_DELAY_S)
        print(f"{time.time():.3f} {state}", flush=True)
        send(EVENT, recorder.event(state))


def serve(server, recorder, seconds, clock=time.monotonic):
    """Takes connections for `seconds`."""
    server.settimeout(0.5)
    end = clock() + seconds
    while clock() < end:
        try:
            connection, _ = server.accept()
        except TimeoutError:
            continue
        connection.settimeout(None)
        threading.Thread(target=talk, args=(connection, recorder), daemon=True).start()


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--port", type=int, default=4466)
    p.add_argument("--seconds", type=float, default=300, help="how long it runs")
    p.add_argument("--output-path", default="x.mp4", help="the recording's path a stop reports")
    args = p.parse_args(argv)
    try:
        server = socket.create_server(("127.0.0.1", args.port))
    except OSError as why:
        print(f"REFUSED: port {args.port} can't be used ({why}); pick another with --port")
        return 2
    with server:
        print(f"listening on ws://127.0.0.1:{server.getsockname()[1]} for {args.seconds:g} s", flush=True)
        serve(server, Recorder(args.output_path), args.seconds)
    return 0


if __name__ == "__main__":
    sys.exit(main())
