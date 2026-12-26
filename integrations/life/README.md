# LifeNgine

A replacement for Logitech G HUB for G29 steering wheels and other Logitech G devices, written in Rust and GPUI.
It has two parts: an **engine** that runs in the background with an icon next to the clock, and a **window** that can be closed.

## Installation

Run `NGineHub-Setup-x64.exe`. It installs for the current user, without administrator rights.
Then, in the Program tab, disable G HUB autostart.

**Do not uninstall G HUB.** Its driver and library provide force feedback, even if G HUB itself
is not running.

## Test coverage

| Tested on G29 | Awaiting testing |
| --- | --- |
| range, spring, damping, force tests, position preview | pedals and buttons live |
| steering wheel axis sensitivity | pedal sensitivity |
| force via DirectInput without G HUB | force and lights in the actual game |
| exiting PS4 mode (test tool) | the same via the engine after reconnecting the cable |
| game profile, lights, and button hiding with simulated game | plug-in in a real ETS2 session |
| | all other devices: steering wheels, mice, keyboards, headsets |

Outstanding features include per-car steering range, keyboard game mode and the MR key, and editing onboard keyboard profiles.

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
