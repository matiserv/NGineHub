# LogiNGine

A replacement for Logitech G HUB for G29 steering wheels and other Logitech G devices, written in Rust and GPUI.
It has two parts: an **engine** that runs in the background with an icon next to the clock, and a **window** that can be closed.

## Installation

Run `NGineHub-Setup-x64.exe`. It installs for the current user, without administrator rights.
Then turn off **Start G HUB with Windows** in the **Integration** tab.

**Do not uninstall G HUB.** Its driver and library provide force feedback, even if G HUB itself
is not running.

## Test coverage

The wired **Logitech G502 HERO** (`046D:C08B`) is supported and tested on Windows. A user confirmed detection and opened the mouse settings on physical hardware. This report covers the wired HERO only. Onboard writes and individual settings still need separate testing.

| Tested on G29 | Awaiting testing |
| --- | --- |
| range, spring, damping, force tests, position preview | pedals and buttons live |
| steering wheel axis sensitivity | pedal sensitivity |
| force via DirectInput without G HUB | force and lights in the actual game |
| exiting PS4 mode (test tool) | the same via the engine after reconnecting the cable |
| game profile, lights, and button hiding with simulated game | plug-in in a real ETS2 session |
| | other wheels, mice, keyboards and headsets |

Outstanding features include per-car steering range, switching keyboard game mode (the panel only shows its state), the MR key on HID++ keyboards, and editing onboard keyboard profiles.

## Structure

| Folder | Content |
| --- | --- |
| `core` | protocol, settings, window communication with engine, without hardware access |
| `device` | device access in Windows |
| `engine` | engine |
| `panel` | window |
| `ets2` | plug-in for Euro Truck Simulator 2 and American Truck Simulator |
| `probe` | test tool in the console |

Tests: `cargo test --workspace`. Settings are located next to the app in `lifengine.json`, and mouse memory copies
are in the `kopie` folder. Copies remain on the disk even after uninstallation.
For the plan and research results see [PLAN.md](PLAN.md), [URZADZENIA.md](URZADZENIA.md).
