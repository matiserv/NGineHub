# SPDX-License-Identifier: MIT
"""Podgląd w terminalu lub tymczasowa treść na wybranym ekranie OLED."""

import argparse

from oled import Canvas, OLED, OLEDError


def progress(image, percent):
    """Procentowy pasek dopasowany do rozmiaru ekranu."""
    if not 0 <= percent <= 100:
        raise ValueError("Procent musi należeć do zakresu 0–100")
    width, height = image.width, image.height
    if width < 7 or height < 7:
        raise ValueError("Pasek wymaga obrazu co najmniej 7 × 7 pikseli")
    top = min(height // 4, (height - 5) // 2)
    bar = height - 2 * top
    image.rect(0, top, width, bar)
    filled = round((width - 4) * percent / 100)
    if filled:
        image.rect(2, top + 2, filled, bar - 4, fill=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    target = parser.add_mutually_exclusive_group()
    target.add_argument("--list", action="store_true", help="pokaż dostępne ekrany")
    target.add_argument("--screen", help="identyfikator z --list, np. keyboard")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--text", help="wyświetl własny tekst")
    action.add_argument("--progress", type=int, default=65, help="wartość od 0 do 100")
    action.add_argument("--clear", action="store_true", help="przywróć zwykłą stronę")
    parser.add_argument("--ttl-ms", type=int, default=2000, help="czas widoczności w ms")
    args = parser.parse_args()

    if args.list:
        for screen in OLED().screens():
            print(f"{screen.id}  {screen.width}x{screen.height}  {screen.name}")
    elif not args.screen:
        if args.clear:
            parser.error("--clear wymaga --screen")
        if args.text is not None:
            print(args.text)
        else:
            image = Canvas(48, 12)
            progress(image, args.progress)
            print(image.preview())
    else:
        client = OLED()
        if args.clear:
            client.clear(args.screen)
        elif args.text is not None:
            client.text(args.screen, args.text, args.ttl_ms)
        else:
            screen = next((s for s in client.screens() if s.id == args.screen), None)
            if screen is None:
                raise OLEDError("unknown_screen")
            image = screen.canvas()
            progress(image, args.progress)
            client.frame(screen, image, args.ttl_ms)


if __name__ == "__main__":
    try:
        main()
    except (OLEDError, ValueError) as error:
        raise SystemExit(f"OLED SDK: {error}") from error
