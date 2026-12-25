# SPDX-License-Identifier: MIT
"""A six-second charge meter. With no --send, preview one frame offline."""

import argparse
import math
import re
import sys
import time

from game_rgb import GameRGB, GameRGBError, HEIGHT, WIDTH, ZONES


def mix(a, b, amount):
    return tuple(round(x + (y - x) * amount) for x, y in zip(a, b))


def draw(level, primary, secondary, background):
    """Draw a curved meter across the keyboard, then continue onto the mouse."""
    width = WIDTH + len(ZONES)

    def pixel(x, y):
        distance = level * (width + 1) - x - abs(y - (HEIGHT - 1) / 2) * 0.4
        fill = min(1.0, max(0.0, distance))
        color = mix(primary, secondary, x / (width - 1))
        return mix(background, color, fill)

    keys = [pixel(x, y) for y in range(HEIGHT) for x in range(WIDTH)]
    mouse = [pixel(WIDTH + i, (HEIGHT - 1) / 2) for i in range(len(ZONES))]
    return keys, mouse


def preview(keys, mouse):
    def paint(rgb):
        red, green, blue = rgb
        if sys.stdout.isatty():
            return f"\033[48;2;{red};{green};{blue}m  \033[0m"
        return f"#{red:02X}{green:02X}{blue:02X} "

    print("Keyboard (22 x 6)")
    for row in range(HEIGHT):
        start = row * WIDTH
        print("".join(map(paint, keys[start:start + WIDTH])))
    print("Mouse (10 zones)")
    print("".join(map(paint, mouse)))


def color(text):
    if not re.fullmatch(r"#?[0-9a-fA-F]{6}", text):
        raise argparse.ArgumentTypeError("Use six hex digits, for example 22BBFF")
    return tuple(bytes.fromhex(text.lstrip("#")))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--send", choices=("shared", "steel"),
                        help="shared sends a level, steel adds local lighting frames")
    parser.add_argument("--primary", type=color, default="15ECC9")
    parser.add_argument("--secondary", type=color, default="FF508D")
    parser.add_argument("--background", type=color, default="10152E")
    args = parser.parse_args()
    palette = args.primary, args.secondary, args.background
    if not args.send:
        preview(*draw(0.84, *palette))
        return

    local = args.send == "steel"
    if not local:
        print("Shared colors and background are configured in NGineHub.")
    with GameRGB("NGH_CHARGE_DEMO", "Charge demo", keyboard=local, mouse=local) as game:
        # Skip missed frames instead of queuing updates behind slow I/O.
        started = time.monotonic()
        while (elapsed := time.monotonic() - started) < 6:
            level = (1 - math.cos(math.tau * elapsed / 6)) / 2
            if local:
                keys, mouse = draw(level, *palette)
                game.send(level * 100, keyboard=keys, mouse=mouse)
            else:
                game.send(level * 100)
            time.sleep(1 / 20)


if __name__ == "__main__":
    try:
        main()
    except GameRGBError as error:
        raise SystemExit(str(error)) from error
    except KeyboardInterrupt:
        pass
