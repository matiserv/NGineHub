# SPDX-License-Identifier: MIT
"""Publish game values, colors and explicit occurrences to the local NGineHub receiver.

    with GameEvents("MyGame.exe") as game:
        game.update(level=0.75, rgb=(0, 170, 240))
        receipt = game.event("round-12", "player.kill", 42)

Use one writer per game. Event history is local, untrusted RGB input.
"""

import json
import re
import unicodedata
from contextlib import closing
from http.client import HTTPConnection, HTTPException


class GameEventsError(RuntimeError):
    """The local receiver is unavailable or returned an unexpected response."""


def _uint(value, bits=64):
    return type(value) is int and 0 <= value < 2**bits


def _token(value):
    return isinstance(value, str) and re.fullmatch(r"[a-zA-Z0-9._-]{1,64}", value)


def _connect():
    # No system proxy, server discovery or redirects.
    return HTTPConnection("127.0.0.1", 49381, timeout=1)


def _post(http, command, **fields):
    raw = json.dumps(fields, allow_nan=False, ensure_ascii=False, separators=(",", ":")).encode()
    limit = 65536 if command == "events" else 4096
    try:
        http.request("POST", "/v1/" + command, raw, {"Content-Type": "application/json"})
        with http.getresponse() as response:
            data = response.read(limit + 1)
            if response.status != 200 or len(data) > limit:
                raise GameEventsError(f"NGineHub rejected {command} (HTTP {response.status})")
            reply = json.loads(data)
    except (HTTPException, OSError, ValueError, RecursionError) as error:
        raise GameEventsError(f"Cannot complete {command}. Check the NGineHub receiver.") from error
    if not isinstance(reply, dict) or (command not in ("event", "events") and reply):
        raise GameEventsError(f"Unexpected reply to {command}")
    return reply


def read_events(after=0, *, session=None):
    """Read after a server event ID, optionally checking the previous session.

    On a receiver restart, the new session returns gap=True and a fresh page
    with IDs counted from the beginning of that session.
    """
    if not _uint(after):
        raise ValueError("after must be an unsigned 64-bit integer")
    fields = {"after": after}
    if session is not None:
        if not _uint(session, 53):
            raise ValueError("session must be an unsigned 53-bit integer")
        fields["session"] = session
    with closing(_connect()) as http:
        page = _post(http, "events", **fields)
    if (page.keys() != {"session", "gap", "events"} or not _uint(page["session"], 53)
            or type(page["gap"]) is not bool or not isinstance(page["events"], list)
            or len(page["events"]) > 256):
        raise GameEventsError("Invalid event history")
    if session is not None and session != page["session"]:
        if not page["gap"]:
            raise GameEventsError("New session without a history gap")
        after = 0
    for event in page["events"]:
        if (not isinstance(event, dict) or event.keys() != {"event_id", "topic", "elapsed_ms"}
                or not _uint(event["event_id"]) or event["event_id"] <= after
                or not _token(event["topic"]) or not _uint(event["elapsed_ms"])):
            raise GameEventsError("Invalid event in history")
        after = event["event_id"]
    return page


class GameEvents:
    """A synchronous writer. Use as a context manager on one worker thread."""

    def __init__(self, game):
        if (not isinstance(game, str) or game.strip().lower() in ("", ".exe")
                or len(game.encode()) > 128
                or any(unicodedata.category(c) == "Cc" for c in game)):
            raise ValueError("Use a nonblank game name of at most 128 UTF-8 bytes without controls")
        self._game = game
        self._http = None
        self._published = False

    def __enter__(self):
        if self._http is not None:
            raise GameEventsError("Session already open")
        self._http = _connect()
        return self

    def _send(self, command, **fields):
        if self._http is None:
            raise GameEventsError("Open a GameEvents session first")
        if command in ("update", "event"):
            self._published = True
        return _post(self._http, command, game=self._game, **fields)

    def update(self, *, level=None, rgb=None):
        """Publish a level from 0 to 1, an RGB byte triple, or both."""
        if level is None and rgb is None:
            raise ValueError("Provide level or rgb")
        fields = {}
        if level is not None:
            if type(level) not in (int, float) or not 0 <= level <= 1:
                raise ValueError("level must be between 0 and 1")
            fields["level"] = level
        if rgb is not None:
            if (not isinstance(rgb, (tuple, list)) or len(rgb) != 3
                    or not all(_uint(c, 8) for c in rgb)):
                raise ValueError("rgb requires three integer channels from 0 to 255")
            fields["rgb"] = rgb
        self._send("update", **fields)

    def event(self, match_id, topic, occurrence_id, *, player=None, namespace=None):
        """Publish one occurrence. Reuse the same key on a retry or another input.

        For player-specific IDs, supply both an opaque player token and the
        issuing game's ID namespace. Avoid using player names.
        """
        if not _token(match_id) or not _token(topic):
            raise ValueError("match_id and topic require 1 to 64 ASCII letters, digits or ._-")
        if not _uint(occurrence_id):
            raise ValueError("occurrence_id must be an unsigned 64-bit integer")
        fields = {"match_id": match_id, "topic": topic, "id": occurrence_id}
        if player is not None or namespace is not None:
            if not _token(player) or not _token(namespace):
                raise ValueError("player and namespace both require 1 to 64 ASCII letters, digits or ._-")
            fields.update(player=player, namespace=namespace)
        return self._receipt(**fields)

    def pulse(self, topic):
        """Publish one unkeyed event. Let NGine choose the producer and assign an ID."""
        if not _token(topic):
            raise ValueError("topic requires 1 to 64 ASCII letters, digits or ._-")
        return self._receipt(topic=topic)

    def _receipt(self, **fields):
        reply = self._send("event", **fields)
        if (reply.keys() != {"session", "event_id"} or not _uint(reply["session"], 53)
                or not _uint(reply["event_id"]) or not reply["event_id"]):
            raise GameEventsError("Invalid event receipt")
        return reply

    def heartbeat(self):
        """Extend an active stream. After 15 idle seconds, send a fresh update."""
        self._send("heartbeat")

    def stop(self):
        """Release this game's NGine stream. The receiver retains recent event IDs."""
        if self._http is not None:
            try:
                if self._published:
                    self._send("stop")
            finally:
                self._http.close()
                self._http = None
                self._published = False

    def __exit__(self, exc_type, exc_value, traceback):
        try:
            self.stop()
        except GameEventsError:
            if exc_type is None:
                raise
