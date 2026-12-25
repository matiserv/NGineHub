# SPDX-License-Identifier: MIT
"""Sprawdzenie protokołu z osobnym serwerem demonstracyjnym w Rust."""

import argparse
import time

from oled import OLED, OLEDError


def run(provider):
    if provider != "demo":
        raise ValueError("Test działa wyłącznie z serwerem demo")
    client = OLED(provider)
    deadline = time.monotonic() + 3
    while True:
        try:
            screens = client.screens()
            break
        except OLEDError as error:
            if error.code != "unavailable" or time.monotonic() >= deadline:
                raise
            time.sleep(0.05)

    sizes = {s.id: (s.width, s.height) for s in screens}
    if sizes != {"keyboard": (128, 40), "station": (128, 64)}:
        raise RuntimeError(f"Nieoczekiwane ekrany demo: {sizes}")
    try:
        for screen in screens:
            client.text(screen, "Zażółć\nOLED SDK", ttl_ms=100)
            image = screen.canvas()
            image.line(0, 0, screen.width - 1, screen.height - 1)
            client.frame(screen, image, ttl_ms=30_000)
        try:
            client.clear("unknown")
        except OLEDError as error:
            if error.code != "unknown_screen":
                raise
        else:
            raise RuntimeError("Serwer zaakceptował nieznany ekran")
    finally:
        for screen in screens:
            client.clear(screen)
    print("OLED SDK OK: list, UTF-8, frame, unknown_screen, clear")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("provider", choices=["demo"])
    run(parser.parse_args().provider)
