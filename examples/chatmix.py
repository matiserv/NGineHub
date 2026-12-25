# SPDX-License-Identifier: MIT
# MIT License
#
# Copyright (c) 2026 matiserv and NGineHub contributors
#
# Permission is hereby granted, free of charge, to any person obtaining a
# copy of this software and associated documentation files (the "Software"),
# to deal in the Software without restriction, including without limitation
# the rights to use, copy, modify, merge, publish, distribute, sublicense,
# and/or sell copies of the Software, and to permit persons to whom the
# Software is furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
# THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
# FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
# DEALINGS IN THE SOFTWARE.

"""Synchroniczny klient NGineHub ChatMix v1 dla skryptów i enkoderów."""

import json
import os
import subprocess
from contextlib import suppress
from pathlib import Path
from threading import RLock

MAX_LINE = 512


class ChatMixError(RuntimeError):
    """Kod błędu i opcjonalny stan zwrócony przez silnik."""

    def __init__(self, code, state=None):
        super().__init__(code)
        self.code = code
        self.state = state


def _default_executable():
    name = "ngine-chatmix.exe"
    local = Path(__file__).resolve().with_name(name)
    if local.is_file():
        return local
    appdata = os.environ.get("LOCALAPPDATA")
    if appdata:
        installed = Path(appdata) / "NGineHub" / name
        if installed.is_file():
            return installed
    raise FileNotFoundError(f"Nie znaleziono {name}. Podaj ścieżkę w ChatMix(executable=...).")


def _check_range(value, limit):
    if type(value) is not int:
        raise TypeError("ChatMix wymaga liczby całkowitej")
    if not -limit <= value <= limit:
        raise ValueError(f"Wartość poza zakresem od {-limit} do {limit}")


def _valid_state(state):
    if not isinstance(state, dict) or type(state.get("audio_enabled")) is not bool:
        return False
    if state.get("source") not in ("dial", "slider"):
        return False
    for key, minimum in (("balance", -100), ("game", 0), ("chat", 0)):
        value = state.get(key)
        if type(value) is not int or not minimum <= value <= 100:
            return False
    return True


class ChatMix:
    """Jedna sesja stream. Każde polecenie zwraca słownik bieżącego stanu."""

    def __init__(self, executable=None):
        path = _default_executable() if executable is None else Path(executable).resolve()
        self._lock = RLock()
        self._process = subprocess.Popen(
            [str(path), "stream"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc_value, traceback):
        self.close()

    def close(self):
        """Zamknij klienta. Silnik Audio pracuje dalej."""
        with self._lock:
            process = self._process
            if process is None:
                return
            self._process = None
            with suppress(OSError):
                process.stdin.close()
            process.stdout.close()
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()

    def get(self):
        return self._request("get")

    def set(self, balance):
        """Ustaw balans od −100 (Gra) do 100 (Czat)."""
        _check_range(balance, 100)
        return self._request("set", balance=balance)

    def step(self, delta):
        """Przesuń balans o liczbę jednostek od −200 do 200."""
        _check_range(delta, 200)
        return self._request("step", delta=delta)

    def center(self):
        return self._request("center")

    def _request(self, op, **params):
        # Równoczesne wywołania z różnych przycisków muszą odebrać własne odpowiedzi.
        with self._lock:
            process = self._process
            if process is None:
                raise ChatMixError("closed")
            try:
                process.stdin.write(json.dumps({"op": op, **params}) + "\n")
                process.stdin.flush()
                line = process.stdout.readline(MAX_LINE + 2)
                if not line:
                    raise EOFError
                if not line.endswith("\n") or len(line) > MAX_LINE + 1:
                    raise ValueError
                reply = json.loads(line)
            except (OSError, EOFError) as error:
                self.close()
                raise ChatMixError("disconnected") from error
            except ValueError as error:
                self.close()
                raise ChatMixError("invalid_reply") from error

            version = reply.get("version") if isinstance(reply, dict) else None
            if type(version) is int and version == 1:
                state = reply.get("state")
                if reply.get("ok") is True and _valid_state(state):
                    return state
                if reply.get("ok") is False and isinstance(reply.get("error"), str):
                    raise ChatMixError(reply["error"], state)
            self.close()
            raise ChatMixError("invalid_reply")


def main():
    """Uruchomienie przykładu tylko wyświetla stan."""
    try:
        with ChatMix() as mixer:
            print(json.dumps(mixer.get()))
    except (OSError, ChatMixError) as error:
        raise SystemExit(f"ChatMix: {error}") from error


if __name__ == "__main__":
    main()
