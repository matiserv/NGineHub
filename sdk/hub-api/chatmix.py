# SPDX-License-Identifier: MIT
"""Temporarily favour chat, then return to the previous balance."""
import os
import time

from hub import Hub


def favour_chat(client, seconds=5):
    if not client.mix()["writable"]:
        raise RuntimeError("Enable AudioNGine and select the software slider.")
    client.balance(25)
    try:
        time.sleep(seconds)
    finally:
        client.release_mix()


if __name__ == "__main__":
    with Hub(os.environ["NGINE_MIX_KEY"]).session() as session:
        favour_chat(session)
