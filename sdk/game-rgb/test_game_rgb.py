# SPDX-License-Identifier: MIT
"""Offline contract tests. Replace both discovery data and the HTTP client."""

import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import demo
from game_rgb import GameRGB, GameRGBError, ZONES


class GameRGBTests(unittest.TestCase):
    def setUp(self):
        root = self.enterContext(tempfile.TemporaryDirectory())
        self.enterContext(patch.dict(os.environ, {"ProgramData": root}))
        self.path = Path(root) / "SteelSeries/SteelSeries Engine 3/coreProps.json"
        self.path.parent.mkdir(parents=True)
        self.path.write_text('{"address":"127.0.0.1:30123","steelngine":true}')
        self.connect = self.enterContext(patch("game_rgb.HTTPConnection"))
        self.http = self.connect.return_value
        self.reply = self.http.getresponse.return_value.__enter__.return_value
        self.reply.status = 200
        self.reply.read.return_value = b"{}"

    def requests(self):
        for call in self.http.request.call_args_list:
            method, path, body, headers = call.args
            self.assertEqual(method, "POST")
            self.assertEqual(headers, {"Content-Type": "application/json"})
            yield path, json.loads(body)

    def test_level_range_zero_heartbeat_and_cleanup(self):
        with GameRGB("GAME", "Wyścig", maximum=250) as game:
            game.send(0)
            game.send(125.5)
            game.heartbeat()
        self.connect.assert_called_once_with("127.0.0.1", 30123, timeout=1)
        self.assertEqual(list(self.requests()), [
            ("/game_metadata", {"game": "GAME", "game_display_name": "Wyścig",
                                "deinitialize_timer_length_ms": 5000}),
            ("/bind_game_event", {"game": "GAME", "event": "LEVEL", "min_value": 0,
                                  "max_value": 250, "handlers": []}),
            ("/game_event", {"game": "GAME", "event": "LEVEL", "data": {"value": 0}}),
            ("/game_event", {"game": "GAME", "event": "LEVEL", "data": {"value": 125.5}}),
            ("/game_heartbeat", {"game": "GAME"}),
            ("/remove_game", {"game": "GAME"}),
        ])
        self.http.close.assert_called_once()
        with self.assertRaises(GameRGBError):
            game.send(3)

    def test_bitmap_and_mouse_use_the_same_event(self):
        keys = [(i, 1, 2) for i in range(132)]
        mouse = [(4, i, 255) for i in range(10)]
        with GameRGB("GAME", keyboard=True, mouse=True) as game:
            game.send(70, keyboard=keys, mouse=mouse)
        _, binding, event, _ = list(self.requests())
        handlers = binding[1]["handlers"]
        self.assertEqual(handlers[0]["mode"], "bitmap")
        frame = event[1]["data"]["frame"]
        self.assertEqual(frame["bitmap"], [list(p) for p in keys])
        self.assertEqual(len(handlers), 11)
        for i, handler in enumerate(handlers[1:]):
            self.assertEqual(handler["mode"], "context-color")
            self.assertEqual(handler["zone"], ZONES[i])
            self.assertEqual(frame[handler["context-frame-key"]], {"red": 4, "green": i, "blue": 255})

    def test_invalid_values_and_frames_never_reach_the_receiver(self):
        with GameRGB("CHECK", mouse=True) as game:
            for value in [-1, 101, float("nan"), float("inf"), True, "7"]:
                with self.assertRaises(ValueError):
                    game.send(value, mouse=[(0, 0, 0)] * 10)
            for pixels in [None, [(0, 0, 0)] * 9, [(256, 1, 2)] * 10, [(True, 1, 2)] * 10]:
                with self.assertRaises(ValueError):
                    game.send(50, mouse=pixels)
            with self.assertRaises(ValueError):
                game.send(50, keyboard=[(0, 0, 0)] * 132, mouse=[(0, 0, 0)] * 10)
        self.assertNotIn("/game_event", dict(self.requests()))

    def test_missing_gg_and_non_loopback_addresses_are_rejected(self):
        for text in ['{}', 'null', 'bad', '{"address":"127.0.0.1:5555"}',
                     '{"steelngine":1,"address":"127.0.0.1:5555"}',
                     '{"steelngine":true,"address":"localhost:5555"}',
                     '{"steelngine":true,"address":"127.0.0.1:99999"}',
                     '{"steelngine":true,"address":"127.0.0.1:3@other"}']:
            self.path.write_text(text)
            with self.assertRaises(GameRGBError), GameRGB("DEMO"):
                self.fail("Unexpected session")
        self.connect.assert_not_called()

    def test_redirects_and_invalid_replies_end_setup(self):
        for status, reply in [(302, b"{}"), (200, b"broken"), (200, b" " * 4097)]:
            self.reply.status = status
            self.reply.read.return_value = reply
            with self.assertRaises(GameRGBError), GameRGB("DEMO"):
                self.fail("Unexpected session")
        self.assertEqual(self.http.close.call_count, 3)

    def test_error_in_game_does_not_leave_its_effect_active(self):
        with self.assertRaises(KeyboardInterrupt), GameRGB("DEMO"):
            raise KeyboardInterrupt
        self.assertEqual(list(self.requests())[-1], ("/remove_game", {"game": "DEMO"}))

    def test_failed_registration_cleans_up_metadata(self):
        self.reply.read.side_effect = [b"{}", b"invalid", b"{}"]
        with self.assertRaises(GameRGBError), GameRGB("DEMO"):
            self.fail("Unexpected session")
        self.assertEqual(list(self.requests())[-1], ("/remove_game", {"game": "DEMO"}))
        self.http.close.assert_called_once()

    def test_demo_runs_offline_and_uses_both_colors(self):
        primary, secondary, dark = (1, 2, 3), (4, 5, 6), (0, 0, 0)
        self.assertEqual(demo.draw(0, primary, secondary, dark), ([dark] * 132, [dark] * 10))
        keys, mouse = demo.draw(1, primary, secondary, dark)
        self.assertEqual((keys[0], mouse[-1]), (primary, secondary))
        console = io.StringIO()
        with patch.object(sys, "argv", ["demo.py"]), patch.object(sys, "stdout", console):
            demo.main()
        self.assertIn("#15ECC9", console.getvalue())
        self.connect.assert_not_called()


if __name__ == "__main__":
    unittest.main()
