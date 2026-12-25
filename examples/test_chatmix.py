# SPDX-License-Identifier: MIT
# Copyright (c) 2026 matiserv and NGineHub contributors. See sdk/LICENSE.

import io
import json
import os
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

import chatmix
from chatmix import ChatMix, ChatMixError


STATE = {"audio_enabled": True, "source": "slider", "balance": 25, "game": 75, "chat": 100}
OK = json.dumps({"version": 1, "ok": True, "state": STATE, "error": None}) + "\n"


class ChatMixTests(unittest.TestCase):
    def setUp(self):
        mock = patch("chatmix.subprocess.Popen")
        self.addCleanup(mock.stop)
        self.popen = mock.start()
        self.process = self.popen.return_value
        self.exe = Path("test client", "ngine-chatmix.exe").resolve()

    def commands(self):
        return [json.loads(call.args[0]) for call in self.process.stdin.write.call_args_list]

    def test_one_process_for_multiple_commands(self):
        self.process.stdout.readline.return_value = OK
        with ChatMix(self.exe) as mixer:
            self.assertEqual(mixer.get(), STATE)
            self.assertEqual(mixer.set(-100), STATE)
            self.assertEqual(mixer.step(200), STATE)
            self.assertEqual(mixer.center(), STATE)
        self.popen.assert_called_once()
        self.assertEqual(self.popen.call_args.args[0], [str(self.exe), "stream"])
        self.assertEqual(self.commands(), [
            {"op": "get"}, {"op": "set", "balance": -100},
            {"op": "step", "delta": 200}, {"op": "center"},
        ])
        self.assertEqual(self.process.stdin.flush.call_count, 4)
        self.process.stdin.close.assert_called_once()
        self.process.stdout.close.assert_called_once()
        self.process.wait.assert_called_once()
        self.process.kill.assert_not_called()

    def test_script_prefers_local_client_and_only_reads(self):
        self.process.stdout.readline.return_value = OK
        local = Path(chatmix.__file__).resolve().with_name("ngine-chatmix.exe")
        output = io.StringIO()
        with patch.object(Path, "is_file", return_value=True), patch("sys.stdout", output):
            chatmix.main()
            self.assertEqual(json.loads(output.getvalue()), STATE)
        self.assertEqual(self.popen.call_args.args[0][0], str(local))
        self.assertEqual(self.commands(), [{"op": "get"}])

    def test_installed_client_and_missing_executable(self):
        appdata = Path("Local").resolve()
        with patch.dict(os.environ, {"LOCALAPPDATA": str(appdata)}):
            with patch.object(Path, "is_file", side_effect=[False, True]):
                ChatMix().close()
            expected = appdata / "NGineHub" / "ngine-chatmix.exe"
            self.assertEqual(self.popen.call_args.args[0][0], str(expected))
            with patch.object(Path, "is_file", return_value=False):
                with self.assertRaises(FileNotFoundError):
                    ChatMix()
        self.popen.assert_called_once()

    def test_invalid_values_are_never_sent(self):
        with ChatMix(self.exe) as mixer:
            for operation, limit in [(mixer.set, 100), (mixer.step, 200)]:
                for bad in [True, 1.0, "2", None]:
                    with self.assertRaises(TypeError):
                        operation(bad)
                for bad in [-limit - 1, limit + 1]:
                    with self.assertRaises(ValueError):
                        operation(bad)
        self.process.stdin.write.assert_not_called()

    def test_engine_errors_keep_stream_alive_without_repeating_steps(self):
        for code, state in [("hardware_dial", STATE), ("timeout", None)]:
            error = {"version": 1, "ok": False, "error": code, "state": state}
            self.process.stdout.readline.side_effect = [json.dumps(error) + "\n", OK]
            with ChatMix(self.exe) as mixer:
                with self.assertRaises(ChatMixError) as raised:
                    mixer.step(-3)
                self.assertEqual(raised.exception.code, code)
                self.assertEqual(raised.exception.state, state)
                self.assertEqual(mixer.get(), STATE)
        self.assertEqual(self.commands(), [{"op": "step", "delta": -3}, {"op": "get"}] * 2)

    def test_corrupt_or_lost_reply_closes_stream(self):
        for reply in [
            "", "oops\n", OK.rstrip(), "null\n", '{"version":2}\n',
            '{"version":1,"ok":true}\n', '{"version":1,"ok":true,"state":{}}\n',
            OK.replace('"balance": 25', '"balance": 101'),
            OK.replace('"version": 1', '"version": true'),
            " " * 513 + OK,
        ]:
            with self.subTest(reply=reply), ChatMix(self.exe) as mixer:
                self.process.stdout.readline.return_value = reply
                with self.assertRaises(ChatMixError) as raised:
                    mixer.get()
                self.assertEqual(raised.exception.code, "invalid_reply" if reply else "disconnected")
                with self.assertRaisesRegex(ChatMixError, "closed"):
                    mixer.get()

    def test_broken_pipe_and_idempotent_close(self):
        self.process.stdin.flush.side_effect = BrokenPipeError
        self.process.stdin.close.side_effect = BrokenPipeError
        self.process.wait.side_effect = [subprocess.TimeoutExpired("stream", 2), 0]
        with ChatMix(self.exe) as mixer:
            with self.assertRaisesRegex(ChatMixError, "disconnected"):
                mixer.center()
        mixer.close()
        self.process.kill.assert_called_once()
        self.process.stdout.close.assert_called_once()
        self.assertEqual(self.process.wait.call_count, 2)


if __name__ == "__main__":
    unittest.main()
