# SPDX-License-Identifier: MIT
import json
import os
import stat
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from unittest.mock import patch

from hub import Hub, HubError, saved
from ngine_sdk import SessionError

KEY = "ngine_test"


class FakeHub(BaseHTTPRequestHandler):
    asked = 0

    def log_message(self, *_):
        pass

    def reply(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/v1/pair/abc":
            type(self).asked += 1
            allowed = {"state": "allowed", "key": KEY}
            return self.reply(200, allowed if self.asked > 1 else {"state": "waiting"})
        if self.headers.get("Authorization") != f"Bearer {KEY}":
            return self.reply(401, {"error": "missing or unknown key"})
        if self.path == "/v1/stream":
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b':\n\nevent: rgb\ndata: {"effect": "wave"}\n\n')
            return None
        return self.reply(200, {"devices": [{"name": "Mouse"}]})

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/v1/pair":
            return self.reply(200, {"id": "abc", "code": "123 456"})
        if self.path == "/v1/events":
            return self.reply(200, {"rules": 1 if body["event"] == "build" else 0})
        return self.reply(200, body)


class HubTest(unittest.TestCase):
    def setUp(self):
        FakeHub.asked = 0
        self.server = HTTPServer(("127.0.0.1", 0), FakeHub)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.hub = Hub(port=self.server.server_port)

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()

    def test_pairs_and_uses_the_key(self):
        with self.assertRaisesRegex(HubError, "missing or unknown key"):
            self.hub.devices()
        shown = []
        self.assertEqual(self.hub.pair("Test", show=shown.append), KEY)
        self.assertIn("123 456", shown[0])
        self.assertEqual(self.hub.devices(), [{"name": "Mouse"}])

    def test_sends_only_named_fields(self):
        self.hub.key = KEY
        self.assertEqual(self.hub.rgb(effect="wave", seconds=2), {"effect": "wave", "seconds": 2})
        self.assertEqual(self.hub.event("build"), 1)
        self.assertEqual(list(self.hub.stream()), [("rgb", {"effect": "wave"})])

    def test_private_grants_repair_only_the_revoked_scope(self):
        with tempfile.TemporaryDirectory() as root, patch.dict(os.environ, LOCALAPPDATA=root), \
                patch.object(Hub, "pair", side_effect=["read", "control", "screen", "new"]) as pair:
            reader = saved("../Panel")
            writer = saved("../Panel", True)
            display = saved("../Panel", scope="screens")
            self.assertEqual(saved("../Panel", scope="screens").key, "screen")
            self.assertEqual(pair.call_count, 3)
            if os.name == "posix":
                self.assertEqual(stat.S_IMODE(reader._cache.stat().st_mode), 0o600)
                self.assertEqual(stat.S_IMODE(reader._cache.parent.stat().st_mode), 0o700)
            reader.port = self.hub.port
            with self.assertRaises(HubError):
                reader.devices()
            self.assertFalse(reader._cache.exists())
            self.assertEqual(saved("../Panel").key, "new")
            with patch("ngine_sdk.Session", side_effect=SessionError("unauthorized")):
                with self.assertRaises(SessionError):
                    display.session()
            self.assertFalse(display._cache.exists())
            self.assertTrue(writer._cache.exists())


if __name__ == "__main__":
    unittest.main()
