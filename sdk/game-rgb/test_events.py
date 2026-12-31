# SPDX-License-Identifier: MIT
"""Offline tests of the NGine event publisher and bounded history reader."""

import json
import unittest
from unittest.mock import patch

from events import GameEvents, GameEventsError, read_events


class EventTests(unittest.TestCase):
    def setUp(self):
        self.connect = self.enterContext(patch("events.HTTPConnection"))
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

    def test_partial_updates_zero_black_heartbeat_and_stop(self):
        with GameEvents("Wyścig.exe") as game:
            game.update(level=0)
            game.update(rgb=(0, 0, 0))
            game.update(level=0.25, rgb=[5, 39, 255])
            game.heartbeat()
        self.connect.assert_called_once_with("127.0.0.1", 49381, timeout=1)
        self.assertEqual(list(self.requests()), [
            ("/v1/update", {"game": "Wyścig.exe", "level": 0}),
            ("/v1/update", {"game": "Wyścig.exe", "rgb": [0, 0, 0]}),
            ("/v1/update", {"game": "Wyścig.exe", "level": 0.25, "rgb": [5, 39, 255]}),
            ("/v1/heartbeat", {"game": "Wyścig.exe"}),
            ("/v1/stop", {"game": "Wyścig.exe"}),
        ])
        self.http.close.assert_called_once()

    def test_retries_preserve_game_occurrence_id_and_server_receipt(self):
        receipt = {"session": 2**53 - 1, "event_id": 11}
        self.reply.read.side_effect = [json.dumps(receipt).encode()] * 2 + [b"{}"]
        with GameEvents("Demo") as game:
            for _ in range(2):
                self.assertEqual(game.event("round-1", "player.kill", 2**64 - 1), receipt)
        event = {"game": "Demo", "match_id": "round-1", "topic": "player.kill", "id": 2**64 - 1}
        self.assertEqual(list(self.requests()), [
            ("/v1/event", event), ("/v1/event", event), ("/v1/stop", {"game": "Demo"}),
        ])

    def test_only_the_server_assigns_a_pulse_id(self):
        self.reply.read.side_effect = [b'{"session":2,"event_id":1}', b"{}"]
        with GameEvents("Demo") as game:
            with self.assertRaises(ValueError):
                game.pulse("")
            self.assertEqual(game.pulse("reload"), {"session": 2, "event_id": 1})
        self.assertEqual(list(self.requests()), [
            ("/v1/event", {"game": "Demo", "topic": "reload"}),
            ("/v1/stop", {"game": "Demo"}),
        ])

    def test_scoped_retries_use_the_same_player_and_namespace(self):
        receipt = {"session": 12, "event_id": 3}
        self.reply.read.side_effect = [json.dumps(receipt).encode()] * 2 + [b"{}"]
        scope = {"player": "p" * 64, "namespace": "arena-v1.local_2"}
        with GameEvents("Demo") as game:
            for _ in range(2):
                self.assertEqual(game.event("round-3", "assist", 0, **scope), receipt)
        event = {"game": "Demo", "match_id": "round-3", "topic": "assist", "id": 0, **scope}
        self.assertEqual(list(self.requests()), [
            ("/v1/event", event), ("/v1/event", event), ("/v1/stop", {"game": "Demo"}),
        ])

    def test_scope_and_history_session_are_validated_before_sending(self):
        with GameEvents("Demo") as game:
            with self.assertRaises(TypeError):
                game.event("m", "kill", 42, "p", "n")
            for invalid in (None, "", "a" * 65, "ą", "a b", "a\n", "/", 1, False):
                with self.assertRaises(ValueError):
                    game.event("m", "kill", 42, player=invalid, namespace="n")
                with self.assertRaises(ValueError):
                    game.event("m", "kill", 42, player="p", namespace=invalid)
            for invalid in (-1, True, 2**53, 0.0, "0"):
                with self.assertRaises(ValueError):
                    read_events(0, session=invalid)
        self.http.request.assert_not_called()

    def test_invalid_input_never_reaches_receiver(self):
        for name in (None, " ", "x\r", ".exe", "é" * 65):
            with self.assertRaises(ValueError):
                GameEvents(name)
        with GameEvents("é" * 64) as game:
            with self.assertRaises(ValueError):
                game.update()
            for level in (-1, 1.01, float("nan"), float("inf"), True, "1"):
                with self.assertRaises(ValueError):
                    game.update(level=level)
            for rgb in ([1, 2], (1, 0, 256), (True, 1, 2), (0, 0, 2.0), "000"):
                with self.assertRaises(ValueError):
                    game.update(rgb=rgb)
            for token in ("", "a" * 65, "ą", "a b", "a\n", "/", 1):
                with self.assertRaises(ValueError):
                    game.event(token, "kill", 42)
                with self.assertRaises(ValueError):
                    game.event("m", token, 42)
            for bad in (-1, True, 2**64, 0.0):
                with self.assertRaises(ValueError):
                    game.event("m", "player_kill", bad)
                with self.assertRaises(ValueError):
                    read_events(bad)
        self.http.request.assert_not_called()

    def test_read_only_page_can_show_gaps_and_empty_new_session(self):
        page = {"session": 17, "gap": True, "events": [
            {"event_id": 12, "topic": "player.kill", "elapsed_ms": 500},
            {"event_id": 13, "topic": "round.end", "elapsed_ms": 1000},
        ]}
        reset = {"session": 18, "gap": False, "events": []}
        self.reply.read.side_effect = [json.dumps(p).encode() for p in (page, reset)]
        self.assertEqual(read_events(), page)
        self.assertEqual(read_events(after=13), reset)
        self.assertEqual(list(self.requests()), [
            ("/v1/events", {"after": 0}), ("/v1/events", {"after": 13}),
        ])
        self.assertEqual(self.http.close.call_count, 2)

    def test_reject_bad_history_shape_order_and_size(self):
        record = {"event_id": 5, "topic": "hit", "elapsed_ms": 8}
        page = {"session": 2, "gap": False, "events": [record]}
        for bad in [
            {"gap": 1}, {"session": 2**53}, {"events": [record, record]},
            {"events": [{**record, "event_id": 4}]}, {"events": [{**record, "elapsed_ms": -1}]},
            {"events": [{**record, "topic": "bad topic"}]},
            {"events": [{**record, "event_id": n} for n in range(5, 262)]},
        ]:
            self.reply.read.return_value = json.dumps({**page, **bad}).encode()
            with self.assertRaises(GameEventsError):
                read_events(4)
        self.reply.read.return_value = b" " * 65536 + json.dumps(page).encode()
        with self.assertRaises(GameEventsError):
            read_events()
        self.reply.read.assert_called_with(65537)

    def test_session_change_restarts_cursor_only_for_a_reported_gap(self):
        event = {"event_id": 1, "topic": "player.assist", "elapsed_ms": 1}
        page = {"session": 0, "gap": True, "events": [event]}
        self.reply.read.return_value = json.dumps(page).encode()
        self.assertEqual(read_events(95, session=2**53 - 1), page)
        with self.assertRaises(GameEventsError):
            read_events(95, session=0)
        self.assertEqual(list(self.requests()), [
            ("/v1/events", {"after": 95, "session": 2**53 - 1}),
            ("/v1/events", {"after": 95, "session": 0}),
        ])
        for invalid in [{"gap": False}, {"events": [event, event]}, {"events": [{**event, "event_id": 0}]}]:
            self.reply.read.return_value = json.dumps({**page, **invalid}).encode()
            with self.assertRaises(GameEventsError):
                read_events(95, session=23)

    def test_bad_receipts_are_rejected_and_stream_is_closed(self):
        for raw in [b"null", b"{", b'{"session":1,"event_id":true}', b'{"event_id":42}',
                    b'{"session":1,"event_id":0}', b" " * 4097]:
            self.reply.read.side_effect = [raw, b"{}"]
            with self.assertRaises(GameEventsError), GameEvents("Test") as game:
                game.event("M1", "kill", 0)
            self.assertEqual(list(self.requests())[-1], ("/v1/stop", {"game": "Test"}))

    def test_error_cleanup_and_no_redirects(self):
        with self.assertRaises(KeyboardInterrupt), GameEvents("Test") as game:
            game.update(level=1)
            self.http.request.side_effect = OSError("receiver offline")
            raise KeyboardInterrupt
        self.http.request.side_effect = None
        self.reply.status = 302
        with self.assertRaises(GameEventsError):
            read_events()
        self.assertEqual(self.http.request.call_count, 3)
        self.assertEqual(self.http.close.call_count, 2)


if __name__ == "__main__":
    unittest.main()
