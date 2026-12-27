# SPDX-License-Identifier: MIT
"""Read devices, change shared RGB and report events in NGineHub."""

import hashlib
import json
import os
import stat
import tempfile
import time
import warnings
from http.client import HTTPConnection, HTTPException
from pathlib import Path

PORT = 47325


def _access(control, scope):
    if scope is not None and (control or scope not in {"screens", "chatmix", "screens_chatmix", "lighting", "batteries", "game_profiles"}):
        raise ValueError("Choose a single SDK scope or use the existing control option.")
    return scope or ("control" if control else "read")


class HubError(RuntimeError):
    """The hub is unavailable or refused the request."""


class Hub:
    def __init__(self, key=None, host="127.0.0.1", port=PORT):
        self.key, self.host, self.port = key, host, port
        self._cache = None

    def _forget(self):
        if self._cache is None:
            return
        try:
            if _read_key(self._cache) == self.key:
                self._cache.unlink()
        except OSError as error:
            warnings.warn(f"Could not remove a revoked NGineHub key: {error}", RuntimeWarning)
        self.key = None

    def _open(self, method, path, body, timeout):
        headers = {"Authorization": f"Bearer {self.key}"} if self.key else {}
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        connection = HTTPConnection(self.host, self.port, timeout=timeout)
        try:
            connection.request(method, path, data, headers)
            response = connection.getresponse()
            if response.status == 401:
                self._forget()
            return connection, response
        except (OSError, HTTPException) as error:
            connection.close()
            raise HubError("Turn on the local API in NGineHub settings.") from error

    def call(self, method, path, body=None):
        connection, response = self._open(method, path, body, 5)
        try:
            answer = json.loads(response.read())
        except (OSError, HTTPException, ValueError) as error:
            raise HubError("The hub sent an incomplete answer.") from error
        finally:
            connection.close()
        if not isinstance(answer, dict):
            raise HubError("Invalid response from the hub.")
        if response.status != 200:
            raise HubError(answer.get("error", f"HTTP {response.status}"))
        return answer

    def pair(self, name, control=False, show=print, wait=180, *, scope=None):
        """Ask for access, show the code and wait until the user decides."""
        access = _access(control, scope)
        request = self.call("POST", "/v1/pair", {"name": name, "access": access})
        if not all(isinstance(request.get(k), str) for k in ("code", "id")):
            raise HubError("Invalid pairing response.")
        show(f"Compare this code in NGineHub and allow access: {request['code']}")
        end = time.monotonic() + wait
        while time.monotonic() < end:
            answer = self.call("GET", f"/v1/pair/{request['id']}")
            if answer.get("state") == "allowed" and isinstance(answer.get("key"), str):
                self.key = answer["key"]
                return self.key
            if answer.get("state") == "denied":
                raise HubError("Access was denied.")
            if answer.get("state") != "waiting":
                raise HubError("Invalid pairing response.")
            time.sleep(1)
        raise HubError("Nobody answered the request.")

    def session(self):
        """Open an exclusive-capable public v1 session on the local broker."""
        from ngine_sdk import Session, SessionError
        try:
            return Session(self.key, self.host, self.port)
        except SessionError as error:
            if str(error) == "unauthorized":
                self._forget()
            raise

    def devices(self):
        return self.call("GET", "/v1/devices")["devices"]

    def effects(self):
        return self.call("GET", "/v1/effects")["effects"]

    def scenes(self):
        return self.call("GET", "/v1/scenes")["scenes"]

    def rgb(self, **change):
        """Read shared RGB, or change only the named fields."""
        if change:
            return self.call("POST", "/v1/rgb", change)
        return self.call("GET", "/v1/rgb")

    def use_scene(self, scene, seconds=0):
        return self.call("POST", f"/v1/scenes/{int(scene)}", {"seconds": seconds})

    def event(self, name, title="", text=""):
        """Returns how many of the user's rules answered."""
        body = {"event": name, "title": title, "text": text}
        return self.call("POST", "/v1/events", body)["rules"]

    def stream(self):
        """Yield ("devices" | "rgb", data) until the hub closes the connection."""
        # The hub sends a comment every 20 seconds, so a longer silence is a lost link.
        connection, response = self._open("GET", "/v1/stream", None, 60)
        try:
            if response.status != 200:
                raise HubError(f"HTTP {response.status}")
            event = None
            for line in response:
                line = line.decode().rstrip("\r\n")
                if line.startswith("event: "):
                    event = line[7:]
                elif line.startswith("data: ") and event:
                    yield event, json.loads(line[6:])
        except (OSError, HTTPException) as error:
            raise HubError("The connection to the hub was lost.") from error
        finally:
            connection.close()


def _read_key(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return None
    if not stat.S_ISREG(info.st_mode):
        raise OSError("Expected a regular SDK key file.")
    if os.name == "posix" and (info.st_uid != os.getuid() or info.st_mode & 0o077):
        raise OSError("Expected a private SDK key file.")
    fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    with os.fdopen(fd, "rb") as file:
        key = file.read(257).strip()
    if not key or len(key) > 256 or not key.isascii() or not key.decode("ascii").isprintable():
        return None
    return key.decode("ascii")


def _store_key(path, key):
    # Never create a world-readable key, even between open and chmod.
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as file:
        temp = Path(file.name)
        try:
            file.write(key.encode("ascii"))
            file.close()
            os.replace(temp, path)
        finally:
            if temp.exists():
                temp.unlink()


def saved(name, control=False, *, scope=None):
    """Cache one key per program and permission. A future call re-pairs after 401."""
    root = Path(os.environ.get("LOCALAPPDATA") or Path.home() / ".local/share")
    access = _access(control, scope)
    identity = hashlib.sha256(name.encode("utf-8")).hexdigest()
    path = root / "NGineHub-programs" / f"{identity}-{access}.key"
    hub = Hub()
    try:
        path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        info = path.parent.lstat()
        if not stat.S_ISDIR(info.st_mode):
            raise OSError("Expected an SDK cache directory.")
        if os.name == "posix":
            if info.st_uid != os.getuid():
                raise OSError("Invalid SDK cache directory owner.")
            path.parent.chmod(0o700)
        hub.key = _read_key(path)
    except OSError as error:
        raise HubError("Unable to open the private SDK key cache.") from error
    hub._cache = path
    if hub.key:
        return hub
    hub.key = hub.pair(name, control, scope=scope)
    try:
        _store_key(path, hub.key)
    except OSError as error:
        warnings.warn(f"Paired successfully. Key could not be saved: {error}", RuntimeWarning)
    return hub
