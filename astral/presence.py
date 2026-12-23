"""Optional desktop Discord activity. Only an active Play job owns a socket."""
from __future__ import annotations

from contextlib import contextmanager, suppress
import json
import os
from pathlib import Path
import socket
import stat
import struct
import threading
import time

from . import core

TITLE = "ASTRAL · Grand Theft Auto VI"
CLIENT = "1580715605613351055"
IMAGE_ID = "bc3841c04a49a1648e83262f6cc1be6e"
IMAGE = f"https://cdn.discordapp.com/app-icons/{CLIENT}/{IMAGE_ID}.png?size=512"
PREFERENCE = "discord-presence"
RETRY = 12
HEADER = struct.Struct("<II")
CREDENTIALS = struct.Struct("=iII")


def _candidates():
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    root = Path(runtime) if runtime and runtime.startswith("/") else Path("/run/user") / str(os.getuid())
    for folder in (root, root/"app/com.discordapp.Discord", root/"snap.discord", Path("/tmp")):
        for i in range(10):
            path = folder / f"discord-ipc-{i}"
            try:
                info = path.lstat()
                if stat.S_ISSOCK(info.st_mode) and info.st_uid == os.getuid():
                    yield path
            except OSError:
                continue


def _connect(stream, path):
    stream.settimeout(1)
    stream.connect(os.fsencode(path))
    # Recheck the actual peer immediately before sending any information.
    creds = stream.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, CREDENTIALS.size)
    if CREDENTIALS.unpack(creds)[1] != os.getuid():
        raise PermissionError("Discord must run as the same user.")


def _read(stream, count, deadline):
    data = bytearray()
    while len(data) < count:
        if deadline is not None:
            left = deadline - time.monotonic()
            if left <= 0:
                raise TimeoutError
            stream.settimeout(left)
        chunk = stream.recv(count - len(data))
        if not chunk:
            raise ConnectionError
        data.extend(chunk)
    return bytes(data)


def _send(stream, opcode, body):
    if not isinstance(body, bytes):
        body = json.dumps(body, ensure_ascii=False, separators=(",", ":")).encode()
    stream.sendall(HEADER.pack(opcode, len(body)) + body)


def _receive(stream, deadline=None):
    opcode, length = HEADER.unpack(_read(stream, HEADER.size, deadline))
    if length > core.MIB:
        raise ConnectionError("Oversized Discord frame.")
    body = _read(stream, length, deadline)
    if opcode == 3:
        _send(stream, 4, body)
    elif opcode == 1:
        frame = core.parse_json(body)
        if not isinstance(frame, dict) or frame.get("evt") == "ERROR":
            raise ConnectionError("Discord did not accept the activity.")
        return frame
    elif opcode != 4:
        raise ConnectionError("Discord disconnected.")
    return {}


def _publish(stream, pid, started):
    nonce = f"astral-{pid}-{started}"
    deadline = time.monotonic() + 6
    _send(stream, 0, {"v": 1, "client_id": CLIENT})
    sent = False
    for _ in range(32):
        frame = _receive(stream, deadline)
        if not sent and frame.get("evt") == "READY":
            activity = {"type": 0, "name": TITLE, "timestamps": {"start": started},
                        "assets": {"large_image": IMAGE, "large_text": TITLE}}
            _send(stream, 1, {"cmd": "SET_ACTIVITY", "args": {"pid": pid, "activity": activity},
                              "nonce": nonce})
            sent = True
        elif sent and frame.get("cmd") == "SET_ACTIVITY" and frame.get("nonce") == nonce:
            data = frame.get("data")
            assets = data.get("assets") if isinstance(data, dict) else None
            art = assets.get("large_image") if isinstance(assets, dict) else None
            if isinstance(art, str) and IMAGE_ID in art and data.get("name") == TITLE:
                return "connected"
            return "partial"
    raise ConnectionError("Discord did not confirm the activity.")


class _Session:
    """No GTK calls. Closing this particular connection clears only its activity."""

    def __init__(self, pid, started):
        self.pid, self.started = pid, started
        self.stopped = threading.Event()
        self.stream = None
        self.status = "waiting"

    def stop(self):
        self.stopped.set()
        stream = self.stream
        if stream is not None:
            with suppress(OSError):
                stream.shutdown(socket.SHUT_RDWR)

    def run(self):
        while not self.stopped.is_set():
            for path in _candidates():
                if self.stopped.is_set():
                    return
                try:
                    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
                        self.stream = stream
                        _connect(stream, path)
                        if self.stopped.is_set():
                            return
                        self.status = _publish(stream, self.pid, self.started)
                        stream.settimeout(None)
                        while not self.stopped.is_set():
                            _receive(stream)
                except (OSError, core.Problem, ValueError):
                    pass
                finally:
                    self.stream = None
                # Reconnect only after a delay if the active client quits.
                if self.status != "waiting":
                    self.status = "waiting"
                    break
            self.stopped.wait(RETRY)


class Controller:
    def __init__(self, paths):
        self.preference = paths.config / PREFERENCE
        try:
            self.enabled = core.read_bytes(self.preference, 2) == b"on"
        except (OSError, core.Problem):
            self.enabled = False
        self._game = self._session = None
        self._lock = threading.Lock()

    def status(self):
        with self._lock:
            if not self.enabled:
                return "off"
            if self._session is not None:
                return self._session.status
            return "ready" if self._game is None else "waiting"

    def _refresh(self):
        if self._session is not None:
            self._session.stop()
            self._session = None
        if self.enabled and self._game is not None:
            session = _Session(*self._game)
            try:
                threading.Thread(target=session.run, daemon=True, name="Discord activity").start()
            except (RuntimeError, OSError):
                return
            self._session = session

    def set_enabled(self, enabled):
        with self._lock:
            # Failure to save never leaves an active connection on a disable.
            if not enabled:
                self.enabled = False
                self._refresh()
            core.atomic(self.preference, b"on" if enabled else b"off")
            if enabled and not self.enabled:
                self.enabled = True
                self._refresh()

    @contextmanager
    def play(self, pid):
        with self._lock:
            self._game = (pid, int(time.time()))
            self._refresh()
        try:
            yield self
        finally:
            self.stop()

    def stop(self):
        with self._lock:
            self._game = None
            self._refresh()
