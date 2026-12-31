# SPDX-License-Identifier: MIT
"""Offline tests of the NGineHub LIGHTSYNC-style JSON contract."""

import json
import unittest
from unittest.mock import patch

from lightsync import Lightsync, LightsyncError


class LightsyncTests(unittest.TestCase):
    def setUp(self):
        self.connect = self.enterContext(patch("lightsync.HTTPConnection"))
        self.http = self.connect.return_value
        self.reply = self.http.getresponse.return_value.__enter__.return_value
        self.reply.status = 200
        self.reply.read.side_effect = self.response

    def response(self, limit):
        self.assertEqual(limit, 4097)
        path = self.http.request.call_args.args[1]
        return b'{"session":1234}' if path.endswith("/init") else b"{}"

    def requests(self):
        for call in self.http.request.call_args_list:
            method, path, body, headers = call.args
            self.assertEqual(method, "POST")
            self.assertEqual(headers, {"Content-Type": "application/json"})
            yield path, json.loads(body)

    def test_writer_sends_exact_commands_and_releases_the_session(self):
        bitmap = bytearray(504)
        bitmap[84:88] = bytes([11, 22, 33, 255])
        with Lightsync("Wyścig") as lights:
            lights.set_lighting(0, 50, 100)
            lights.save()
            lights.set_key(20, 5, 100, 0, 0)
            lights.set_bitmap(bitmap)
            lights.heartbeat()
            lights.restore()
        self.connect.assert_called_once_with("127.0.0.1", 49381, timeout=1)
        self.assertEqual(list(self.requests()), [
            ("/v1/lightsync/init", {"game": "Wyścig"}),
            ("/v1/lightsync/lighting", {"session": 1234, "rgb": [0, 50, 100]}),
            ("/v1/lightsync/save", {"session": 1234}),
            ("/v1/lightsync/key", {"session": 1234, "x": 20, "y": 5, "rgb": [100, 0, 0]}),
            ("/v1/lightsync/bitmap", {"session": 1234, "bgra": list(bitmap)}),
            ("/v1/lightsync/heartbeat", {"session": 1234}),
            ("/v1/lightsync/restore", {"session": 1234}),
            ("/v1/lightsync/stop", {"session": 1234}),
        ])
        self.http.close.assert_called_once()

    def test_validate_name_bytes_and_ranges_before_transmission(self):
        for game in [None, "", " ", ".EXE", "x\0", "y\n", "\x80", "é" * 65]:
            with self.assertRaises(ValueError):
                Lightsync(game)
        self.connect.assert_not_called()
        with Lightsync("é" * 64) as lights:
            for value in [False, 1.0, -1, 101]:
                with self.assertRaises(ValueError):
                    lights.set_lighting(0, 0, value)
            for x, y in [(21, 0), (0, 6), (-1, 1), (False, 0), (1, 1.0)]:
                with self.assertRaises(ValueError):
                    lights.set_key(x, y, 0, 0, 0)
            for bgra in [bytes(503), bytes(505), "0" * 504, [True] * 504, [256] * 504]:
                with self.assertRaises(ValueError):
                    lights.set_bitmap(bgra)
        self.assertEqual(self.http.request.call_count, 2)

    def test_init_rejects_bad_responses_and_cleans_up(self):
        self.reply.read.side_effect = None
        for status, body in [
            (302, b'{"session":1}'), (200, b""), (200, b"[]"), (200, b"x" * 4097),
            (200, b'{"session":true}'), (200, b'{"session":0}'),
            (200, b'{"session":9007199254740992}'), (200, b'{"session":1,"extra":2}'),
        ]:
            self.reply.status = status
            self.reply.read.return_value = body
            with self.assertRaises(LightsyncError), Lightsync("Test"):
                self.fail("Unexpected session")
        self.assertEqual(self.http.close.call_count, 8)

    def test_explicit_stop_is_idempotent_and_reopening_uses_new_session(self):
        lights = Lightsync("Test")
        with self.assertRaises(LightsyncError):
            lights.heartbeat()
        lights.init()
        with self.assertRaises(LightsyncError):
            lights.init()
        lights.stop()
        lights.stop()
        self.reply.read.side_effect = [b'{"session":55}', b"{}", b"{}"]
        with lights:
            lights.heartbeat()
        self.assertEqual(list(self.requests())[-2:], [
            ("/v1/lightsync/heartbeat", {"session": 55}),
            ("/v1/lightsync/stop", {"session": 55}),
        ])
        self.assertEqual(self.http.close.call_count, 2)

    def test_stop_after_failure_preserves_the_original_exception(self):
        with self.assertRaises(KeyboardInterrupt), Lightsync("Test"):
            self.http.request.side_effect = OSError("receiver offline")
            raise KeyboardInterrupt
        self.assertEqual(list(self.requests())[-1], ("/v1/lightsync/stop", {"session": 1234}))
        self.http.close.assert_called_once()

    def test_unexpected_command_reply_still_releases_session(self):
        self.reply.read.side_effect = [b'{"session":3}', b'{"ignored":true}', b"{}"]
        with self.assertRaises(LightsyncError), Lightsync("Test") as lights:
            lights.heartbeat()
        self.assertEqual(list(self.requests())[-1], ("/v1/lightsync/stop", {"session": 3}))


if __name__ == "__main__":
    unittest.main()
