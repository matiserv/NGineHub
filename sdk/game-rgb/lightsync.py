# SPDX-License-Identifier: MIT
"""Send LIGHTSYNC-style colors to NGineHub from a cooperating game or tool.

    with Lightsync("My game") as lights:
        lights.set_lighting(0, 0, 50)
        lights.set_key(1, 2, 100, 0, 0)
        # Send a frame or heartbeat every second while the scene is active.

This is NGineHub's own loopback protocol. It does not read other games or G HUB.
"""

import json
import unicodedata
from http.client import HTTPConnection, HTTPException

WIDTH, HEIGHT = 21, 6
BITMAP_SIZE = WIDTH * HEIGHT * 4


class LightsyncError(RuntimeError):
    """The local NGineHub receiver is unavailable or rejected a command."""


def _rgb(red, green, blue):
    channels = (red, green, blue)
    if any(type(c) is not int or not 0 <= c <= 100 for c in channels):
        raise ValueError("RGB channels must be integer percentages from 0 to 100")
    return channels


class Lightsync:
    """Synchronous writer with a private 21×6 canvas, initially black."""

    def __init__(self, game):
        if (not isinstance(game, str) or game.strip().lower() in ("", ".exe")
                or len(game.encode()) > 128
                or any(unicodedata.category(c) == "Cc" for c in game)):
            raise ValueError("Use a nonblank game name of at most 128 UTF-8 bytes without controls")
        self._game = game
        self._session = None
        self._http = None

    def init(self):
        """Open a new session. Using a with block does this automatically."""
        if self._http is not None:
            raise LightsyncError("Session already open")
        # Literal loopback only. No proxy, redirects, game files or vendor libraries.
        self._http = HTTPConnection("127.0.0.1", 49381, timeout=1)
        try:
            reply = self._post("init", game=self._game)
            session = reply.get("session")
            if len(reply) != 1 or type(session) is not int or not 0 < session < 2**53:
                raise LightsyncError("Invalid NGineHub session")
            self._session = session
        except BaseException:
            self._disconnect()
            raise
        return self

    def __enter__(self):
        return self.init()

    def set_lighting(self, red, green, blue):
        """Fill the canvas with integer RGB percentages, each from 0 to 100."""
        self._post("lighting", rgb=_rgb(red, green, blue))

    def set_key(self, x, y, red, green, blue):
        """Update one cell using RGB percentages. The top left cell is (0, 0)."""
        if (type(x) is not int or not 0 <= x < WIDTH
                or type(y) is not int or not 0 <= y < HEIGHT):
            raise ValueError("Expected integer x from 0 to 20 and y from 0 to 5")
        self._post("key", x=x, y=y, rgb=_rgb(red, green, blue))

    def set_bitmap(self, bgra):
        """Send 504 BGRA bytes in row order. Alpha zero leaves a cell unchanged."""
        if (not isinstance(bgra, (bytes, bytearray, list, tuple)) or len(bgra) != BITMAP_SIZE
                or any(type(c) is not int or not 0 <= c <= 255 for c in bgra)):
            raise ValueError("Expected exactly 504 BGRA bytes")
        self._post("bitmap", bgra=list(bgra))

    def save(self):
        """Save a single snapshot of this session's colors in NGineHub memory."""
        self._post("save")

    def restore(self):
        """Publish the most recently saved snapshot in this session."""
        self._post("restore")

    def heartbeat(self):
        """Keep an unchanged scene alive. After five idle seconds, open a new session."""
        self._post("heartbeat")

    def _post(self, command, **fields):
        if self._http is None:
            raise LightsyncError("Open a Lightsync session first")
        if self._session is not None:
            fields["session"] = self._session
        data = json.dumps(fields, separators=(",", ":"), ensure_ascii=False).encode()
        try:
            self._http.request("POST", "/v1/lightsync/" + command, data,
                               {"Content-Type": "application/json"})
            with self._http.getresponse() as response:
                raw = response.read(4097)
                if response.status != 200 or len(raw) > 4096:
                    raise LightsyncError(f"NGineHub rejected {command} (HTTP {response.status})")
                reply = json.loads(raw)
                if not isinstance(reply, dict) or (command != "init" and reply):
                    raise LightsyncError(f"Unexpected reply to {command}")
                return reply
        except (HTTPException, OSError, ValueError, RecursionError) as error:
            raise LightsyncError(f"Cannot complete {command}. Check the NGineHub receiver.") from error

    def _disconnect(self):
        self._http.close()
        self._http = None
        self._session = None

    def stop(self):
        """Release only this writer's session. A with block also does this on error."""
        if self._http is not None:
            try:
                self._post("stop")
            finally:
                self._disconnect()

    def __exit__(self, exc_type, exc_value, traceback):
        try:
            self.stop()
        except LightsyncError:
            if exc_type is None:
                raise
