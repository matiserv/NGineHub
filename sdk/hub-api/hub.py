# SPDX-License-Identifier: MIT
"""Read devices, change shared RGB and report events in NGineHub."""

import json
import os
import time
from http.client import HTTPConnection, HTTPException
from pathlib import Path

PORT = 47325


class HubError(RuntimeError):
    """The hub is unavailable or refused the request."""


class Hub:
    def __init__(self, key=None, host="127.0.0.1", port=PORT):
        self.key, self.host, self.port = key, host, port

    def _open(self, method, path, body, timeout):
        headers = {"Authorization": f"Bearer {self.key}"} if self.key else {}
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers["Content-Type"] = "application/json"
        connection = HTTPConnection(self.host, self.port, timeout=timeout)
        try:
            connection.request(method, path, data, headers)
            return connection, connection.getresponse()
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
        if response.status != 200:
            raise HubError(answer.get("error", f"HTTP {response.status}"))
        return answer

    def pair(self, name, control=False, show=print, wait=180, *, scope=None):
        """Ask for access, show the code and wait until the user decides."""
        if scope is not None and (control or scope not in {"screens", "chatmix", "screens_chatmix", "lighting", "batteries", "game_profiles"}):
            raise ValueError("Choose a single SDK scope or use the existing control option.")
        access = scope or ("control" if control else "read")
        request = self.call("POST", "/v1/pair", {"name": name, "access": access})
        show(f"Compare this code in NGineHub and allow access: {request['code']}")
        end = time.monotonic() + wait
        while time.monotonic() < end:
            answer = self.call("GET", f"/v1/pair/{request['id']}")
            if answer["state"] == "allowed":
                self.key = answer["key"]
                return self.key
            if answer["state"] == "denied":
                raise HubError("Access was denied.")
            time.sleep(1)
        raise HubError("Nobody answered the request.")

    def session(self):
        """Open an exclusive-capable public v1 session on the local broker."""
        from ngine_sdk import Session
        return Session(self.key, self.host, self.port)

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


def saved(name, control=False):
    """A hub with a key kept in the user's profile. Asks for access once."""
    root = Path(os.environ.get("LOCALAPPDATA") or Path.home() / ".local/share")
    path = root / "NGineHub-programs" / f"{name}.key"
    hub = Hub()
    if path.exists():
        hub.key = path.read_text(encoding="ascii").strip()
        return hub
    hub.pair(name, control)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(hub.key, encoding="ascii")
    return hub
