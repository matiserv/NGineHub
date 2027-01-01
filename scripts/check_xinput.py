"""Read the public XInput slot in a process independent of NGineHub.

Examples:
  python scripts/check_xinput.py
  python scripts/check_xinput.py --index 0 --expect=-32768,32767,0,0,0,0
"""

import argparse
import ctypes
import sys
import time


class Gamepad(ctypes.Structure):
    _fields_ = [
        ("buttons", ctypes.c_uint16),
        ("lt", ctypes.c_uint8), ("rt", ctypes.c_uint8),
        ("lx", ctypes.c_int16), ("ly", ctypes.c_int16),
        ("rx", ctypes.c_int16), ("ry", ctypes.c_int16),
    ]

    def positions(self):
        return self.lx, self.ly, self.rx, self.ry, self.lt, self.rt


class State(ctypes.Structure):
    _fields_ = [("packet", ctypes.c_uint32), ("pad", Gamepad)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--index", type=int, choices=range(4))
    parser.add_argument("--expect", help="LX,LY,RX,RY,LT,RT")
    parser.add_argument("--seconds", type=float, default=1.0)
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("XInput requires Windows")
    if not 0 < args.seconds <= 300:
        parser.error("Duration must be between 0 and 300 seconds")
    expected = None
    if args.expect:
        if args.index is None:
            parser.error("Pass --index to check a specific controller")
        try:
            expected = tuple(int(n) for n in args.expect.split(","))
        except ValueError:
            parser.error("Use integer values")
        if len(expected) != 6:
            parser.error("Expected six values")
    get_state = ctypes.WinDLL("xinput1_4.dll", winmode=0x800).XInputGetState
    get_state.argtypes = [ctypes.c_uint32, ctypes.POINTER(State)]
    get_state.restype = ctypes.c_uint32
    slots = range(4) if args.index is None else [args.index]
    previous = {}
    deadline = time.monotonic() + args.seconds
    while time.monotonic() < deadline:
        for index in slots:
            state = State()
            code = get_state(index, ctypes.byref(state))
            if code == 1167:  # ERROR_DEVICE_NOT_CONNECTED
                previous.pop(index, None)
                continue
            if code:
                print(f"XInputGetState({index}) failed with 0x{code:08x}", file=sys.stderr)
                return 2
            axes = state.pad.positions()
            if previous.get(index) != axes:
                print(f"XInput {index}  LX LY RX RY LT RT  {axes}", flush=True)
                previous[index] = axes
            if axes == expected:
                return 0
        time.sleep(0.01)
    if not previous:
        print("No connected XInput controller in the selected slots.", file=sys.stderr)
    return 0 if previous and expected is None else 1


if __name__ == "__main__":
    sys.exit(main())
