# SPDX-License-Identifier: MIT
"""Display a temporary message on a monochrome screen selected by ID."""
import os
import time

from hub import Hub


def show_message(client, screen_id=None, seconds=5):
    screens = [s for s in client.screens() if s["monochrome"]]
    if screen_id:
        screens = [s for s in screens if s["id"] == screen_id]
    if len(screens) != 1:
        raise ValueError(f"Select one OLED with NGINE_SCREEN_ID. Available screens: {screens}")
    target = screens[0]["id"]
    client.show(target, [{"kind": "text", "text": "Hello NGineHub!"}])
    try:
        time.sleep(seconds)
    finally:
        client.release(target)


if __name__ == "__main__":
    with Hub(os.environ["NGINE_SCREEN_KEY"]).session() as session:
        show_message(session, os.getenv("NGINE_SCREEN_ID"))
