# NGinePad protocol

NGinePad exposes one virtual controller per active device. Its only inputs are two signed thumbsticks and two independent unsigned triggers. A game reads the controller through the system XInput library. The device exposes the XUSB interface `{EC87F1E3-C13B-4100-B5F7-8B84D54260CB}` while NGineHub owns its control port. Windows assigns the player slot. Device-local slot zero does not select player one.

The [XUSB codec](../drivers/nginepad/xusb.h) is a standalone C++17 implementation. It serializes little-endian fields explicitly, including unaligned fields. The [UMDF driver](../drivers/nginepad/driver.cpp) handles discovery, file lifetime, serialization of requests, timers and cancellation. The codec has no system calls, timers or heap allocations.

## Control port

The [control contract](../drivers/nginepad/control.h) is separate from the XUSB requests used by games. All multi-byte fields below are little-endian.

| Request | Input bytes | Effect |
|---|---|---|
| `0x8011A000` claim | ASCII `NGP1`, then a nonzero 32-bit token | Claims an idle port for the calling file handle and publishes a neutral state with this initial packet number. |
| `0x8011A004` submit | Signed 16-bit LX, LY, RX, RY, then 8-bit LT, RT | Replaces the owner's sample and increments the unsigned packet counter modulo 2³². |

The initial packet helps the client identify the XInput slot before its first submission. The token is visible to readers. Ownership follows the open file, so knowing the packet number grants no write access. If a non-neutral sample goes unrefreshed for 600 ms, the watchdog submits a neutral sample. Closing the owner clears state and withdraws the XUSB interface.

## XUSB requests

The layouts follow the public [OpenXInput field descriptions](https://github.com/Nemirtingas/OpenXinput/blob/OpenXinput1_4/src/OpenXinput.cpp#L56-L242), [control numbers](https://github.com/Nemirtingas/OpenXinput/blob/OpenXinput1_4/src/OpenXinput.cpp#L400-L412) and [request selection](https://github.com/Nemirtingas/OpenXinput/blob/OpenXinput1_4/src/OpenXinput.cpp#L2190-L2300). A selector contains a 16-bit protocol version followed by device-local index `0`. The codec accepts selector versions `0x0101` through `0x0104`. Its advertised protocol version is `0x0103`. The local software identifiers are `0000:4E47`, revision `0100`. They carry no physical USB vendor allocation.

| IOCTL | Input | Reply |
|---|---|---|
| `0x80006000` information | Empty | 12 bytes with protocol version, one slot and the local identifiers |
| `0x8000E004` capabilities | Selector | 24 bytes for version `0101`, 36 bytes for `0102` and later including identifiers and revision |
| `0x8000E008` LED state | Selector | 3 bytes with version `0101` and the stored player indicator |
| `0x8000E00C` state | Selector or a single legacy index byte | 29 or 20 bytes respectively |
| `0x8000A010` set state | Index, LED mode, left motor, right motor, update flags | No payload. Bit 0 stores modes 0–14 and bit 1 acknowledges motor output without driving motors. |
| `0x8000E018` battery | Selector plus accessory byte | 4 bytes with version `0102`. Accessory 0 reports wired and full, accessory 1 reports a disconnected headset. |
| `0x8000E3AC` wait for input | Queued by UMDF | The same 29-byte state as a versioned read, serialized when the request completes |

The state reply follows the [published XUSB report notes](https://github.com/hifihedgehog/HIDMaestro/blob/master/driver/companion.c). The packet number passes through unchanged on both read paths. Repeated reads and LED changes leave it untouched.

| Field | Versioned byte offset | Legacy byte offset |
|---|---|---|
| Protocol version | 0–1 | Absent |
| Connected, local slot, no headset | 2–4 | 0–2 |
| Packet number | 5–8 | 3–6 |
| Embedded report ID and length | 9–10, values `00 14` hex | Byte 7 reserved |
| Buttons, always zero | 11–12 | 8–9 |
| LT, RT | 13–14 | 10–11 |
| LX, LY, RX, RY | 15–22 | 12–19 |
| Reserved and extra buttons, zero | 23–28 | Absent |

The codec prepares each reply before writing it to a potentially shared input/output buffer. Short outputs, invalid selectors and unsupported operations return zero completed bytes without a partial reply. Unknown controls are unsupported, including guide-button waits, power management, audio endpoints and extended bus descriptors.

## Compatibility and validation

The target clients are XInput 1.4 and 9.1.0. DLL versions and XUSB wire versions are independent. In particular, [XInput 9.1.0 reports fixed capabilities](https://learn.microsoft.com/en-us/windows/win32/xinput/xinput-versions). The device's own [capability masks](https://learn.microsoft.com/en-us/windows/win32/api/xinput/ns-xinput-xinput_capabilities) indicate the six axes at full resolution and no buttons or motors. No physical rumble, headset or battery is present.

This is a subset of an undocumented Windows device protocol. [HIDMaestro's discovery notes](https://github.com/hifihedgehog/HIDMaestro/blob/master/docs/INTERNALS.md) describe additional device-class checks for Windows.Gaming.Input. XUSB support alone gives no guarantee for that API, GameInput, DirectInput, browser gamepads or games that require a specific HID or USB identity.

Run the portable [tests](../drivers/nginepad/xusb_tests.cpp) from a Visual Studio Native Tools prompt in the repository root. They require a C++17 compiler and no WDK or installation.

```bat
if not exist target\nginepad-check mkdir target\nginepad-check
cl /nologo /std:c++17 /EHsc /permissive- /W4 /WX /O2 /Fo:target\nginepad-check\xusb_tests.obj /Fe:target\nginepad-check\xusb_tests.exe drivers\nginepad\xusb_tests.cpp
target\nginepad-check\xusb_tests.exe
```

These tests cover exact reply bytes, shared buffers, malformed requests, packet wraparound, separate owners, stale samples and release. A Windows integration test still needs to exercise signed driver loading, discovery from both XInput libraries, matching the initial token, simultaneous devices, pending read cancellation and removal from a live game.
