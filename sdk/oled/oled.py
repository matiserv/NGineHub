# SPDX-License-Identifier: MIT
# Copyright (c) 2026 matiserv and NGineHub contributors
"""NGineHub OLED SDK v1. Canvas działa również bez Windows i bez huba."""

import json
import math
import re
import time
import unicodedata
from contextlib import suppress
from dataclasses import dataclass

try:
    import _winapi as win
except ImportError:
    win = None

MAX_LINE = 16_384
IDENTIFIER = re.compile(r"[a-z0-9_-]{1,48}")


class OLEDError(RuntimeError):
    """Kod błędu protokołu, np. unknown_screen, unavailable lub timeout."""

    def __init__(self, code):
        self.code = code
        super().__init__(code)


def _integer(value, low, high):
    return type(value) is int and low <= value <= high


def _size(width, height):
    return (_integer(width, 1, 512) and _integer(height, 1, 256)
            and ((width + 7) // 8) * height <= 4096)


def _id(value):
    if not isinstance(value, str) or not IDENTIFIER.fullmatch(value):
        raise ValueError("Niepoprawny identyfikator")
    return value


def _printable(text):
    return all(unicodedata.category(c) not in ("Cc", "Cs") for c in text)


class Canvas:
    """Czarno-biały obraz. Współrzędne liczymy od lewego górnego rogu."""

    def __init__(self, width, height):
        if not _size(width, height):
            raise ValueError("Niepoprawny rozmiar obrazu OLED")
        self.width, self.height = width, height
        self._stride = (width + 7) // 8
        self._data = bytearray(self._stride * height)

    def _check(self, x, y):
        if not _integer(x, 0, self.width - 1) or not _integer(y, 0, self.height - 1):
            raise ValueError("Punkt poza obrazem")

    def pixel(self, x, y, on=True):
        self._check(x, y)
        index = y * self._stride + x // 8
        mask = 0x80 >> (x % 8)
        if on:
            self._data[index] |= mask
        else:
            self._data[index] &= ~mask

    def line(self, x, y, end_x, end_y, on=True):
        """Linia Bresenhama wraz z oboma końcami."""
        self._check(x, y)
        self._check(end_x, end_y)
        dx, dy = abs(end_x - x), -abs(end_y - y)
        sx, sy = (1 if x < end_x else -1), (1 if y < end_y else -1)
        error = dx + dy
        while True:
            self.pixel(x, y, on)
            if x == end_x and y == end_y:
                return
            step = 2 * error
            if step >= dy:
                error += dy
                x += sx
            if step <= dx:
                error += dx
                y += sy

    def rect(self, x, y, width, height, *, fill=False, on=True):
        self._check(x, y)
        if not _integer(width, 1, self.width - x) or not _integer(height, 1, self.height - y):
            raise ValueError("Prostokąt poza obrazem")
        right, bottom = x + width - 1, y + height - 1
        for row in range(y, bottom + 1):
            if fill or row in (y, bottom):
                self.line(x, row, right, row, on)
            else:
                self.pixel(x, row, on)
                self.pixel(right, row, on)

    def hex(self):
        return self._data.hex()

    def preview(self):
        def cell(x, y):
            byte = self._data[y * self._stride + x // 8]
            return "#" if byte & (0x80 >> (x % 8)) else "."
        return "\n".join("".join(cell(x, y) for x in range(self.width)) for y in range(self.height))


@dataclass(frozen=True)
class Screen:
    id: str
    name: str
    width: int
    height: int

    def canvas(self):
        return Canvas(self.width, self.height)


def _remaining(deadline):
    ms = math.ceil((deadline - time.monotonic()) * 1000)
    if ms <= 0:
        raise OLEDError("timeout")
    return ms


def _open(path, deadline):
    # SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION.
    flags = win.FILE_FLAG_OVERLAPPED | 0x00100000 | 0x00010000
    while True:
        try:
            return win.CreateFile(path, win.GENERIC_READ | win.GENERIC_WRITE, 0,
                                  win.NULL, win.OPEN_EXISTING, flags, win.NULL)
        except OSError as error:
            if error.winerror != win.ERROR_PIPE_BUSY:
                raise
            win.WaitNamedPipe(path, _remaining(deadline))


def _complete(operation, status, deadline):
    if status == win.ERROR_IO_PENDING:
        try:
            if win.WaitForSingleObject(operation.event, _remaining(deadline)) != win.WAIT_OBJECT_0:
                raise OLEDError("timeout")
        except BaseException:
            # Bufor należy do operacji aż do potwierdzenia anulowania.
            with suppress(OSError):
                operation.cancel()
                operation.GetOverlappedResult(True)
            raise
    count, status = operation.GetOverlappedResult(False)
    if status:
        raise OLEDError("unavailable")
    return count


def _exchange(path, request):
    if win is None:
        raise OLEDError("unavailable")
    deadline = time.monotonic() + 2
    handle = _open(path, deadline)

    def write(data):
        op, status = win.WriteFile(handle, data, overlapped=True)
        if _complete(op, status, deadline) != len(data):
            raise OLEDError("unavailable")

    try:
        write(request + b"\n")
        line = bytearray()
        while len(line) <= MAX_LINE:
            _remaining(deadline)
            op, status = win.ReadFile(handle, MAX_LINE + 1 - len(line), overlapped=True)
            if not _complete(op, status, deadline):
                raise OLEDError("unavailable")
            line.extend(op.getbuffer())
            if b"\n" in line:
                write(b"\n")  # ACK również dla odpowiedzi z błędem.
                body, _, extra = line.partition(b"\n")
                if extra:
                    raise OLEDError("invalid_reply")
                return body
        raise OLEDError("line_too_long")
    finally:
        win.CloseHandle(handle)


def _reply(data, listing):
    try:
        reply = json.loads(data.decode("utf-8"))
        if (not isinstance(reply, dict) or not _integer(reply["version"], 1, 1)
                or type(reply["ok"]) is not bool):
            raise ValueError
        if not reply["ok"]:
            raise OLEDError(_id(reply["error"]))
        items = reply["screens"]
        if (reply["error"] is not None or not isinstance(items, list)
                or len(items) > 16 or (items and not listing)):
            raise ValueError
        screens = []
        for item in items:
            name, width, height = item["name"], item["width"], item["height"]
            if (not isinstance(name, str) or not name.strip() or len(name.encode()) > 160
                    or not _printable(name) or not _size(width, height)):
                raise ValueError
            screens.append(Screen(_id(item["id"]), name, width, height))
        if len({s.id for s in screens}) != len(screens):
            raise ValueError
        return screens
    except (ValueError, KeyError, TypeError, RecursionError) as error:
        raise OLEDError("invalid_reply") from error


class OLED:
    """Każda operacja otwiera osobne połączenie z lokalnym serwerem."""

    def __init__(self, provider="steelngine"):
        self._path = rf"\\.\pipe\nginehub-oled-v1-{_id(provider)}"

    def _call(self, op, **fields):
        if "screen" in fields:
            screen = fields["screen"]
            fields["screen"] = _id(screen.id if isinstance(screen, Screen) else screen)
        if "ttl_ms" in fields and not _integer(fields["ttl_ms"], 100, 30_000):
            raise ValueError("ttl_ms musi należeć do zakresu 100–30000")
        request = json.dumps({"op": op, **fields}, ensure_ascii=False, separators=(",", ":")).encode()
        if len(request) > MAX_LINE:
            raise OLEDError("line_too_long")
        try:
            return _reply(_exchange(self._path, request), op == "list")
        except OSError as error:
            code = "timeout" if getattr(error, "winerror", None) == 121 else "unavailable"
            raise OLEDError(code) from error

    def screens(self):
        return self._call("list")

    def text(self, screen, text, ttl_ms=2000):
        if (not isinstance(text, str) or not text.strip() or len(text) > 256
                or text.count("\n") > 3 or not _printable(text.replace("\n", ""))):
            raise ValueError("Podaj do 256 znaków w 1–4 wierszach rozdzielonych LF")
        self._call("text", screen=screen, text=text, ttl_ms=ttl_ms)

    def frame(self, screen, canvas, ttl_ms=2000):
        if not isinstance(canvas, Canvas):
            raise TypeError("Oczekiwano obiektu Canvas")
        if isinstance(screen, Screen) and (screen.width, screen.height) != (canvas.width, canvas.height):
            raise ValueError("Rozmiar obrazu różni się od rozmiaru ekranu")
        self._call("frame", screen=screen, hex=canvas.hex(), ttl_ms=ttl_ms)

    def clear(self, screen):
        self._call("clear", screen=screen)
