# SPDX-License-Identifier: MIT
"""List devices, or flash all lights: python demo.py flash"""

import sys

from hub import HubError, saved

try:
    if sys.argv[1:] == ["flash"]:
        hub = saved("NGineHub API demo - control", control=True)
        # The previous look returns by itself after three seconds.
        hub.rgb(enabled=True, effect="solid", colour=[0, 200, 120], seconds=3)
    else:
        for device in saved("NGineHub API demo").devices():
            battery = device["battery"]
            level = f"{battery['percent']}%" if battery else "-"
            print(f"{device['name']:40} {device['kind']:12} {level}")
except HubError as error:
    sys.exit(str(error))
