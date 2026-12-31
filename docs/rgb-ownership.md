# Lighting ownership

NGineHub chooses a lighting driver per physical instance during discovery. A product name, battery reading, macro assignment, DPI setting or recognition-only catalog entry cannot claim the LEDs. The same product can appear twice on the desk with different routes. The rules below concern lighting. They do not authorize fan curves or cooling changes.

## Driver selection

| Capability of this instance | Driver | When it is used |
| --- | --- | --- |
| Native RGB | The integration's direct driver | The integration reports shared lighting or registers a manual lighting driver for this instance. This takes precedence over a matching SDK controller. |
| Manual native RGB | The integration's direct driver | Models with button or mode side effects stay out of automatic shared RGB. An explicit effect can take control. |
| Dedicated lighting engine | That integration | A shared lighting engine reserves the device it reports. |
| Supported OpenRGB model | Private OpenRGB server for that family | The integration reports SDK lighting for this instance. The server must pass both its detector restrictions and the integration's identity checks. |
| Additional controllers discovered by [rgbNgine](rgb.md#rgbngine) | Separate private OpenRGB session, opt-in | Dedicated OpenRGB families, native lighting and independent engines take priority in either scan order. A settings-only provider keeps the card. The hub adds lighting to that card when it can uniquely match the physical device. |
| Unclaimed Windows Dynamic Lighting device | Windows LampArray | The system reports an available array and no other driver owns its LEDs. Discovery reads geometry without enabling the LEDs. |
| Recognition or settings only | No reservation | A compatible SDK integration or Windows Dynamic Lighting can still claim the instance. |

A complete scan replaces the previous assignments. The worker, controller roster and panel check these assignments. If the device is busy, disconnected, has changed identity, or a protocol check fails during opening, NGineHub waits for the selected driver or for a new scan. It does not probe an unverified second protocol after a failed write.

Windows associates HID collections and LampArray with their physical USB parent. Local instance keys use the first 128 bits of SHA-256 over the normalized device identifier. Resolving a container from such a key requires exactly one matching, currently present physical node. Full paths and serial-bearing IDs stay in memory for the OS call. Interfaces without a verified USB parent, including virtual endpoints using the PC name, only contribute anonymous diagnostic counts. They cannot open a lighting session. Duplicate array identities are also skipped.

## Private OpenRGB detector audit

Each of the six dedicated families limits detection to its own drivers. When enabled, rgbNgine starts a separate session with OpenRGB's default detection and disables detectors in use by active dedicated families. The hub merges the resulting SDK controllers with its [device inventory](../core/ui/src/devices.rs). An SDK index identifies a slot in the current scan and can change on reconnect. A matching name alone cannot establish ownership.

Updating the bundled OpenRGB package requires another check of detector names, dedicated family restrictions and duplicate handling. Detection itself can open devices before the hub evaluates their ownership.

| Family | Boundary |
| --- | --- |
| Cooler Master | MK850 `2516:0069`, SK620 Black `2516:0157` and White `2516:0159`, CK720 `2516:016B` and CK721 `2516:016D` use direct HID. The dedicated session excludes their keyboard detectors. Other supported keyboards and ARGB controllers can use OpenRGB. |
| MSI | The native 761-byte controller requires a supported motherboard identity and one matching `0DB0:0076` USB device. The shared USB ID alone is insufficient. Board-specific SDK restrictions remain in force. |
| Razer | The [live driver](../integrations/razer/src/settings/protocol/live.rs) registers supported USB instances. Matching uses the actual PID. Leviathan V2 `05A3` is native while the SDK detector remains available for `0532` with the same product name. |
| ASUS, Gigabyte, Gainward | Native settings or telemetry alone do not take lighting away from a supported SDK controller. |
| Genesis and Glorious | Thor 230 `331A:5020` reserves direct lighting. Model O Eternal `3794:A000` has mouse settings in Aim. Its lighting is available to rgbNgine if detected, then to Windows Dynamic Lighting. |
| rgbNgine | The [controller mapping](../core/runtime/src/openrgb/usb.rs) uses the current SDK data. Each new model is eligible without registration in an NGineHub model list. A dedicated provider retains its LEDs even if another scan reports the same device. |
| Corsair, ROCCAT, Turtle Beach, Dark Project and other brands outside the dedicated detector lists | rgbNgine can provide lighting if OpenRGB reports an unclaimed controller. See [Corsair](corsair-coverage.md), [ROCCAT](roccat-coverage.md) and [Dark Project](dark-project.md) for model and connection limits. |

Native ARGB zones use configured physical port lengths, including empty ports. Reducing the active range changes the effect mask. The following port retains its physical offset.

## Other programs and release

- A detected external OpenRGB process, occupied default SDK port or inability to establish ownership prevents private server startup. NGineHub does not attach to that server. A conflict pauses direct lighting workers and blocks mutations over an already connected SDK socket. This pause covers locally controlled lighting, including HID++ and SteelSeries. On release, static frames are requeued once. Independent LAN routes such as WLED, Hue and Nanoleaf continue to run. Avoid assigning the same network light to a second application.
- The process check is cached for up to one second. On Windows, Corsair also checks iCUE with a two-second cache. These are polling intervals. External programs may start between checks. They are not terminated by NGineHub.
- Normal shutdown releases the selected output. Individual device protocols determine whether a previous effect can be restored. A worker that detects another owner stops writing, including restore commands that would overwrite the new owner's effect. Windows LampArray releases its own enablement through the OS broker.
- Proprietary applications outside the supported process checks and external engines cannot be locked universally. Avoid enabling the same hardware in multiple lighting applications.

## Verification

Automated tests cover simulated driver selection, two instances of one product, unresolved interfaces, container lookup, detector lists, empty ARGB ports, test SDK sockets and blocked writes during a simulated ownership change. No physical device or live handoff between lighting programs was tested for this change.

## Windows Dynamic Lighting availability

The unpackaged desktop build can request foreground control of a verified LampArray. Windows can withdraw control when focus moves to another program. This distribution has no package identity or `com.microsoft.windows.lighting` extension and does not promise ambient control in the background. See [Microsoft’s ambient lighting requirements](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/lighting-dynamic-lamparray). Check Settings → Personalization → Dynamic Lighting on Windows 11.

The hub listens for `AvailabilityChanged` even while a device is unavailable. It refreshes the inventory and checks USB identity, ownership, recording status and geometry again before sending a frame. A notification never enables a light by itself.
