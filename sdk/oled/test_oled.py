# SPDX-License-Identifier: MIT
"""Testy offline. Żaden przypadek nie otwiera rzeczywistego potoku."""

import json
import unittest
from unittest.mock import MagicMock, patch

from demo import progress
from oled import Canvas, MAX_LINE, OLED, OLEDError, Screen


def reply(*screens, error=None):
    return json.dumps({"version": 1, "ok": error is None, "screens": list(screens),
                       "error": error}).encode("utf-8")


class CanvasTests(unittest.TestCase):
    def test_msb_first_and_zero_padding_for_each_row(self):
        image = Canvas(9, 2)
        image.pixel(0, 0)
        image.pixel(8, 0)
        image.pixel(7, 1)
        self.assertEqual(image.hex(), "80800100")
        image.pixel(8, 0, False)
        self.assertEqual(image.preview(), "#........\n.......#.")

    def test_line_and_rect_include_their_edges(self):
        image = Canvas(5, 5)
        image.rect(0, 0, 5, 5)
        image.line(3, 1, 1, 3)
        self.assertEqual(image.preview(), "#####\n#..##\n#.#.#\n##..#\n#####")
        image.rect(1, 1, 3, 3, fill=True, on=False)
        self.assertEqual(image.preview(), "#####\n#...#\n#...#\n#...#\n#####")
        image.line(2, 2, 2, 2)
        self.assertEqual(image.hex(), "f888a888f8")

    def test_bounds_checked_before_drawing(self):
        for width, height in [(0, 12), (True, 1), (513, 1), (512, 65), (1, 257)]:
            with self.assertRaises(ValueError):
                Canvas(width, height)
        image = Canvas(8, 8)
        with self.assertRaises(ValueError):
            image.line(0, 0, 9, 8)
        with self.assertRaises(ValueError):
            image.rect(1, 1, 8, 8)
        self.assertEqual(image.hex(), "00" * 8)

    def test_progress_fits_both_demo_screens(self):
        for width, height in [(128, 40), (128, 64), (8, 8)]:
            image = Canvas(width, height)
            progress(image, 0)
            empty = image.preview().count("#")
            progress(image, 100)
            self.assertGreater(image.preview().count("#"), empty)


class ClientTests(unittest.TestCase):
    def setUp(self):
        self.client = OLED()
        self.exchange = self.enterContext(patch("oled._exchange", return_value=reply()))

    def test_requests_and_unicode(self):
        descriptor = {"id": "keyboard", "name": "Apex 7", "width": 9, "height": 1}
        self.exchange.side_effect = [reply(descriptor), reply(), reply(), reply()]
        screen, = self.client.screens()
        image = screen.canvas()
        image.pixel(8, 0)
        self.client.text(screen, "Cześć\nOLED")
        self.client.frame(screen, image, 100)
        self.client.clear(screen.id)
        requests = []
        for call in self.exchange.call_args_list:
            path, data = call.args
            self.assertEqual(path, r"\\.\pipe\nginehub-oled-v1-steelngine")
            self.assertNotIn(b"\n", data)
            requests.append(json.loads(data))
        self.assertEqual(requests, [
            {"op": "list"},
            {"op": "text", "screen": "keyboard", "text": "Cześć\nOLED", "ttl_ms": 2000},
            {"op": "frame", "screen": "keyboard", "hex": "0080", "ttl_ms": 100},
            {"op": "clear", "screen": "keyboard"},
        ])

    def test_invalid_input_never_opens_the_pipe(self):
        with self.assertRaises(ValueError):
            OLED(r"..\other")
        for text in ["", " ", "a\tb", "a\r\nb", "1\n2\n3\n4\n5", "x" * 257, "\ud800"]:
            with self.assertRaises(ValueError):
                self.client.text("keyboard", text)
        for ttl in [99, 30_001, True, 2.5]:
            with self.assertRaises(ValueError):
                self.client.text("keyboard", "Hi", ttl)
        with self.assertRaises(ValueError):
            self.client.frame(Screen("station", "Nova", 128, 64), Canvas(128, 40))
        self.exchange.assert_not_called()

    def test_text_limits_count_characters(self):
        self.client.text("station", "Ł" * 253 + "\n\n\n", 30_000)
        self.exchange.assert_called_once()

    def test_invalid_and_error_replies(self):
        screen = {"id": "keyboard", "name": "Apex", "width": 128, "height": 40}
        for data in [b"{}", b"null", b"\xff", reply(screen, screen),
                     reply(dict(screen, width=True)), reply(dict(screen, name="\x1b"))]:
            self.exchange.return_value = data
            with self.assertRaisesRegex(OLEDError, "invalid_reply"):
                self.client.screens()
        self.exchange.return_value = reply(error="unknown_screen")
        with self.assertRaisesRegex(OLEDError, "unknown_screen"):
            self.client.clear("other")


class TransportTests(unittest.TestCase):
    def setUp(self):
        self.win = self.enterContext(patch("oled.win", MagicMock()))
        self.win.ERROR_IO_PENDING = 997
        self.win.WAIT_OBJECT_0 = 0
        self.win.WaitForSingleObject.return_value = 0
        self.writes = []

        def write(handle, data, overlapped):
            self.assertTrue(overlapped)
            self.writes.append(data)
            return self.operation(data)
        self.win.WriteFile.side_effect = write

    def operation(self, data):
        op = MagicMock()
        op.GetOverlappedResult.return_value = len(data), 0
        op.getbuffer.return_value = data
        return op, self.win.ERROR_IO_PENDING

    def test_ack_after_a_fragmented_reply_including_errors(self):
        for error in [None, "unknown_screen"]:
            data = reply(error=error)
            self.writes.clear()
            self.win.ReadFile.side_effect = [self.operation(data[:5]), self.operation(data[5:] + b"\n")]
            if error:
                with self.assertRaisesRegex(OLEDError, error):
                    OLED().screens()
            else:
                self.assertEqual(OLED().screens(), [])
            self.assertEqual(self.writes, [b'{"op":"list"}\n', b"\n"])
        self.assertEqual(self.win.CloseHandle.call_count, 2)

    def test_oversized_line_closes_handle(self):
        self.win.ReadFile.return_value = self.operation(b"x" * (MAX_LINE + 1))
        with self.assertRaisesRegex(OLEDError, "line_too_long"):
            OLED().screens()
        self.win.CloseHandle.assert_called_once()

    def test_silent_server_cancels_pending_read(self):
        op, status = self.operation(b"")
        self.win.ReadFile.return_value = op, status
        self.win.WaitForSingleObject.side_effect = [0, 258]
        with self.assertRaisesRegex(OLEDError, "timeout"):
            OLED().screens()
        op.cancel.assert_called_once()
        self.win.CloseHandle.assert_called_once()


if __name__ == "__main__":
    unittest.main()
