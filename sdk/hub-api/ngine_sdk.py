# SPDX-License-Identifier: MIT
"""NGineHub public session API v1. Python 3, no external dependencies."""
import json
import socket
import threading
import weakref


class SessionError(RuntimeError):
    """The broker refused a command or the connection closed."""


def _keepalive(ref, stopped):
    while not stopped.wait(2):
        session = ref()
        if session is None:
            return
        try:
            session.command("ping")
        except SessionError as error:
            if str(error) in {"screen_disconnected", "missing_screen", "unavailable", "busy", "inactive"}:
                continue
            session.close()
            return
        finally:
            del session


class Session:
    def __init__(self, key, host="127.0.0.1", port=47325):
        if host not in ("127.0.0.1", "localhost"):
            raise ValueError("SDK sessions only support loopback.")
        if not key or not key.isascii() or not key.isprintable():
            raise ValueError("A local SDK key is required.")
        self._stop = threading.Event()
        self._lock = threading.Lock()
        self._socket = self._reader = None
        try:
            # The broker can renew a lease before dispatching a command.
            self._socket = socket.create_connection(("127.0.0.1", port), timeout=8)
            self._reader = self._socket.makefile("rb")
            self._socket.sendall((
                f"POST /v1/sdk HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
                f"Authorization: Bearer {key}\r\nConnection: Upgrade\r\n"
                "Upgrade: ngine-sdk/1\r\nContent-Length: 0\r\n\r\n"
            ).encode("ascii"))
            status = self._reader.readline(1024)
            if status.startswith(b"HTTP/1.1 401 "):
                raise SessionError("unauthorized")
            if not status.startswith(b"HTTP/1.1 101 "):
                raise SessionError("SDK upgrade refused. Check the key and scope.")
            for _ in range(32):
                if self._reader.readline(2048) == b"\r\n":
                    break
            else:
                raise SessionError("Invalid protocol response.")
            self.limit = 32768
            hello = self._exchange({"versions": [1]})
            if type(hello.get("version")) is not int:
                raise SessionError("invalid_reply")
            if hello["version"] != 1:
                raise SessionError("incompatible_version")
            caps = hello.get("capabilities")
            if not isinstance(caps, list) or not all(isinstance(cap, str) for cap in caps):
                raise SessionError("invalid_reply")
            for field in ("max_line", "lease_ms", "rate"):
                if type(hello.get(field)) is not int or hello[field] <= 0:
                    raise SessionError("invalid_reply")
            self.version = 1
            self.capabilities = frozenset(caps)
            self.limit = min(self.limit, hello["max_line"])
            self.lease_ms = hello["lease_ms"]
            self.rate = hello["rate"]
        except OSError as error:
            self.close()
            raise SessionError("connection_failed") from error
        except Exception:
            self.close()
            raise
        self._worker = threading.Thread(target=_keepalive, daemon=True,
                                        args=(weakref.ref(self), self._stop))
        self._worker.start()

    def _exchange(self, data):
        wire = (json.dumps(data, ensure_ascii=False, allow_nan=False) + "\n").encode()
        if len(wire) > self.limit:
            raise ValueError("SDK command too large.")
        with self._lock:
            if self._stop.is_set():
                raise SessionError("closed")
            try:
                self._socket.sendall(wire)
                line = self._reader.readline(262145)
                if not line.endswith(b"\n"):
                    raise SessionError("disconnected")
                result = json.loads(line)
            except OSError as error:
                raise SessionError("connection_failed") from error
            except (ValueError, RecursionError) as error:
                raise SessionError("invalid_reply") from error
        if not isinstance(result, dict):
            raise SessionError("invalid_reply")
        if "error" in result:
            if not isinstance(result["error"], str):
                raise SessionError("invalid_reply")
            raise SessionError(result["error"])
        return result

    def command(self, op, **args):
        value = self._exchange(dict(args, op=op)).get("ok")
        if not isinstance(value, dict):
            raise SessionError("invalid_reply")
        return value

    def _rows(self, op, field):
        rows = self.command(op).get(field)
        if not isinstance(rows, list) or not all(isinstance(row, dict) for row in rows):
            raise SessionError("invalid_reply")
        return rows

    def lighting(self, **change):
        """Temporary shared RGB lease. An empty call reads the current scene."""
        return self.command("set_lighting" if change else "lighting", **change)

    def release_lighting(self):
        return self.command("release_lighting")

    def batteries(self):
        return self._rows("batteries", "batteries")

    def game_profiles(self):
        return self._rows("game_profiles", "profiles")

    def screens(self):
        return self._rows("screens", "screens")

    def show(self, screen, widgets, **options):
        return self.command("show", screen=screen, widgets=widgets, **options)

    def release(self, screen):
        return self.command("release", screen=screen)

    def mix(self):
        return self.command("mix")

    def balance(self, value):
        return self.command("balance", value=value)

    def step(self, delta):
        return self.command("step", delta=delta)

    def center(self):
        return self.command("center")

    def release_mix(self):
        return self.command("release_mix")

    def close(self):
        with self._lock:
            if self._stop.is_set():
                return
            self._stop.set()
            if self._socket is None:
                return
            try:
                self._socket.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            for resource in (self._reader, self._socket):
                if resource is not None:
                    try:
                        resource.close()
                    except OSError:
                        pass

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()
