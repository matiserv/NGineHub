# SPDX-License-Identifier: MIT
"""Publish a shared game level and optional local SteelNgine lighting frames."""

import json
import os
import re
from contextlib import suppress
from http.client import HTTPConnection, HTTPException
from pathlib import Path

WIDTH, HEIGHT = 22, 6
ZONES = ("one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten")


class GameRGBError(RuntimeError):
    """The local receiver is unavailable or rejected a request."""


def _port():
    root = Path(os.environ.get("ProgramData", "C:/ProgramData"))
    path = root / "SteelSeries" / "SteelSeries Engine 3" / "coreProps.json"
    try:
        with path.open("rb") as file:
            content = file.read(4097)
            if len(content) > 4096:
                raise GameRGBError("Unexpected SteelNgine configuration size.")
            config = json.loads(content)
    except (OSError, ValueError, RecursionError) as error:
        raise GameRGBError("Start Game in NGineHub or enable game events in SteelNgine.") from error
    if not isinstance(config, dict) or config.get("steelngine") is not True:
        raise GameRGBError("Close SteelSeries GG and enable the SteelNgine receiver.")
    match = re.fullmatch(r"127\.0\.0\.1:([0-9]{1,5})", str(config.get("address")))
    if not match or not 1 <= int(match[1]) <= 65535:
        raise GameRGBError("Expected the local SteelNgine address.")
    return int(match[1])


def _check_pixels(name, pixels, count):
    if not isinstance(pixels, (tuple, list)) or len(pixels) != count:
        raise ValueError(f"{name} requires {count} RGB triples")
    for pixel in pixels:
        if (not isinstance(pixel, (tuple, list)) or len(pixel) != 3
                or any(type(c) is not int or not 0 <= c <= 255 for c in pixel)):
            raise ValueError(f"{name} requires integer RGB channels from 0 to 255")


class GameRGB:
    """One synchronous session. Use a unique game ID and a single producer."""

    def __init__(self, game, title=None, *, maximum=100, keyboard=False, mouse=False):
        if not isinstance(game, str) or not re.fullmatch(r"[A-Z][A-Z0-9_]{0,47}", game):
            raise ValueError("Use an uppercase game ID, for example MY_GAME")
        if type(maximum) is not int or not 1 <= maximum <= 1_000_000:
            raise ValueError("maximum must be an integer from 1 to 1000000")
        if title is not None and (not isinstance(title, str) or not 1 <= len(title) <= 100):
            raise ValueError("title must contain 1 to 100 characters")
        self.game = game
        self.title = title or game
        self.maximum = maximum
        self.keyboard = keyboard
        self.mouse = mouse
        self._http = None

    def __enter__(self):
        if self._http is not None:
            raise GameRGBError("Session already open")
        # A literal loopback address, no system proxy and no redirects.
        self._http = HTTPConnection("127.0.0.1", _port(), timeout=1)
        registered = False
        try:
            self._post("/game_metadata", game_display_name=self.title,
                       deinitialize_timer_length_ms=5000)
            registered = True
            handlers = []
            if self.keyboard:
                handlers.append({"device-type": "rgb-per-key-zones", "mode": "bitmap"})
            if self.mouse:
                for zone in ZONES:
                    handlers.append({"device-type": "mouse", "zone": zone,
                                     "mode": "context-color", "context-frame-key": zone})
            self._post("/bind_game_event", event="LEVEL", min_value=0,
                       max_value=self.maximum, handlers=handlers)
        except BaseException:
            if registered:
                with suppress(GameRGBError):
                    self._post("/remove_game")
            self._disconnect()
            raise
        return self

    def send(self, value, *, keyboard=None, mouse=None):
        """Publish the value and all enabled local outputs in one event."""
        if type(value) not in (int, float) or not 0 <= value <= self.maximum:
            raise ValueError(f"value must be between 0 and {self.maximum}")
        frame = {}
        if self.keyboard:
            _check_pixels("keyboard", keyboard, WIDTH * HEIGHT)
            frame["bitmap"] = keyboard
        elif keyboard is not None:
            raise ValueError("Open the session with keyboard=True")
        if self.mouse:
            _check_pixels("mouse", mouse, len(ZONES))
            for zone, (red, green, blue) in zip(ZONES, mouse):
                frame[zone] = {"red": red, "green": green, "blue": blue}
        elif mouse is not None:
            raise ValueError("Open the session with mouse=True")
        data = {"value": value}
        if frame:
            data["frame"] = frame
        self._post("/game_event", event="LEVEL", data=data)

    def heartbeat(self):
        """Keep an unchanged value alive. Send a new frame after a pause of 5 s."""
        self._post("/game_heartbeat")

    def _post(self, path, **fields):
        if self._http is None:
            raise GameRGBError("Open a GameRGB session first")
        body = json.dumps({"game": self.game, **fields}, separators=(",", ":"), allow_nan=False)
        try:
            self._http.request("POST", path, body.encode(), {"Content-Type": "application/json"})
            with self._http.getresponse() as response:
                reply = response.read(4097)
                if response.status != 200 or len(reply) > 4096 or json.loads(reply) != {}:
                    raise GameRGBError(f"Unexpected reply to {path} (HTTP {response.status})")
        except (HTTPException, OSError, ValueError, RecursionError) as error:
            raise GameRGBError(f"Cannot complete {path}. Check the SteelNgine receiver.") from error

    def _disconnect(self):
        self._http.close()
        self._http = None

    def __exit__(self, exc_type, exc_value, traceback):
        try:
            self._post("/remove_game")
        except GameRGBError:
            if exc_type is None:
                raise
        finally:
            self._disconnect()
