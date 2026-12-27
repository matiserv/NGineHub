# SPDX-License-Identifier: MIT
import json
import socketserver
import threading
import unittest
from unittest.mock import Mock, patch

from hub import Hub
from chatmix import favour_chat
from oled_text import show_message
from ngine_sdk import SessionError, _keepalive


class Broker(socketserver.StreamRequestHandler):
    def handle(self):
        while self.rfile.readline().strip():
            pass
        self.wfile.write(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: ngine-sdk/1\r\n\r\n")
        if json.loads(self.rfile.readline())["versions"] != [1]:
            return
        hello = dict(version=1, capabilities=["screens", "chatmix"], lease_ms=6000, max_line=32768, rate=30)
        self.wfile.write(json.dumps(hello).encode() + b"\n")
        for line in self.rfile:
            request = json.loads(line)
            self.server.calls.append(request)
            if request["op"] == "screens":
                data = {"ok": {"screens": [{"id": "test", "width": 128, "monochrome": True}]}}
            elif request["op"] == "batteries":
                data = {"ok": {"batteries": [{"percent": 0, "charging": None}]}}
            elif request["op"] == "game_profiles":
                data = {"ok": {"profiles": [{"executable": "game.exe"}]}}
            elif request["op"] == "mix":
                data = {"ok": {"writable": True}}
            elif request["op"] == "center":
                data = {"error": "forbidden"}
            else:
                data = {"ok": {}}
            self.wfile.write(json.dumps(data).encode() + b"\n")
        self.server.closed.set()


class PublicSession(unittest.TestCase):
    def test_negotiates_and_releases_without_hardware(self):
        with socketserver.TCPServer(("127.0.0.1", 0), Broker) as broker:
            broker.calls, broker.closed = [], threading.Event()
            worker = threading.Thread(target=broker.handle_request, daemon=True)
            worker.start()
            hub = Hub("fixture", port=broker.server_address[1])
            with hub.session() as client:
                self.assertEqual(client.capabilities, {"screens", "chatmix"})
                target = client.screens()[0]["id"]
                client.show(target, [{"kind": "text", "text": "Łódź"}])
                show_message(client, seconds=0)
                favour_chat(client, seconds=0)
                self.assertEqual(client.batteries()[0]["percent"], 0)
                self.assertEqual(client.game_profiles()[0]["executable"], "game.exe")
                client.lighting(brightness=0.25)
                client.release_lighting()
                with self.assertRaisesRegex(SessionError, "forbidden"):
                    client.center()
                with self.assertRaises(ValueError):
                    client.show(target, [{"kind": "text", "text": "x" * 32768}])
            self.assertTrue(broker.closed.wait(2))
            worker.join(2)
            self.assertEqual([x["op"] for x in broker.calls if x["op"] != "ping"],
                             ["screens", "show", "screens", "show", "release",
                              "mix", "balance", "release_mix", "batteries", "game_profiles",
                              "set_lighting", "release_lighting", "center"])
            self.assertEqual(broker.calls[1]["widgets"][0]["text"], "Łódź")

    def test_rejects_remote_or_injected_session_before_connect(self):
        with self.assertRaises(ValueError):
            Hub("fixture", host="example.org").session()
        with self.assertRaises(ValueError):
            Hub("bad\r\nHost: test").session()

    def test_denial_disconnect_and_malformed_hello_have_session_errors(self):
        with patch("ngine_sdk.socket.create_connection", side_effect=ConnectionRefusedError()) as opening:
            with self.assertRaisesRegex(SessionError, "connection_failed"):
                Hub("fixture").session()
            self.assertGreaterEqual(opening.call_args[1]["timeout"], 7)
        with patch("ngine_sdk.socket.create_connection") as opening:
            reader = opening.return_value.makefile.return_value
            reader.readline.side_effect = [b"HTTP/1.1 401 Unauthorized\r\n"]
            with self.assertRaisesRegex(SessionError, "unauthorized"):
                Hub("fixture").session()
            reader.readline.side_effect = [b"HTTP/1.1 101 Switching Protocols\r\n", b"\r\n", b'{"version":1}\n']
            with self.assertRaisesRegex(SessionError, "invalid_reply"):
                Hub("fixture").session()

    def test_keepalive_survives_loss_of_one_resource(self):
        stopped, session = Mock(), Mock()
        stopped.wait.side_effect = [False, False, True]
        session.command.side_effect = [SessionError("screen_disconnected"), {}]
        _keepalive(lambda: session, stopped)
        self.assertEqual(session.command.call_count, 2)
        session.close.assert_not_called()


if __name__ == "__main__":
    unittest.main()
