# ScreenNGine on SteelSeries OLED displays

Open **Tools → Screens** in NGineHub on Windows. The standalone SteelNGine
window shows **Screens** in its title bar once a display is detected. The **Screens** shortcut on a supported
keyboard or station opens the same [layout editor](screen-devices.md#set-up-a-display).

## Import earlier pages

When a display has no saved ScreenNGine project, the editor can load a
copy of the earlier pages for its role. Connect a single supported keyboard
or a single supported station of that role for import. With two candidates
the editor cannot tell which one the old settings belonged to.

Review the page thumbnails, the active page and any skipped items.
Import leaves the original settings intact and starts with output and
app sharing off. Select **Use ScreenNGine** and **Apply** to send the
active page. Switching off **Use ScreenNGine** and applying again returns
control to the previous pages or the device, depending on its settings.

## Allow local apps

To use the [OLED SDK](../sdk/oled/README.md), choose the physical display,
turn on **Use ScreenNGine**, open **Display settings**, enable
**App content (OLED SDK)** and select **Apply**. This allows local apps to
show temporary text and images. Older approvals identified only a keyboard
or station role. Approve each display again after migration. Disabling
ScreenNGine and applying revokes this permission for that display.
The [session SDK](../sdk/hub-api/README.md) has its own permissions.

The OLED SDK exposes only the primary keyboard and primary station selected
by the engine. A secondary display can show its own project, but it does
not receive this stream. Run `python demo.py --list` in the OLED SDK folder
to check which of the two roles are available.

## Supported devices

The hub registers displays by a stable fingerprint of each USB instance,
including receivers. A radio receiver can remain visible when its keyboard
is asleep. The SteelNGine
process sends the frames. A background watcher checks the inventory and
active layouts every half second. It starts SteelNGine when a saved layout
or a temporary SDK layout becomes active, including on the first scan.
Stopping an already running engine by hand suppresses further starts until
the screen reconnects or its layout is enabled again. Existing SteelNGine
pages and GameSense belong to the primary keyboard and primary station.
Additional keyboards and stations can show independent ScreenNGine layouts
at the same time. Their worker opens only the exact additional OLED control
collection for an enabled layout. Unknown and ambiguous instances are
skipped. It releases all secondary displays before another primary can be
selected. A replacement unit has its own layout.

| Device | USB product IDs under vendor `1038` | Pixels | Existing transport |
| --- | --- | --- | --- |
| Apex 5, Apex 7 and Apex 7 TKL | 161C, 1650, 1612, 1652, 1618 | 128 × 40 | Horizontal rows |
| Apex Pro and Apex Pro TKL including 2023 | 1610, 1614, 1628 | 128 × 40 | Horizontal rows |
| Apex Pro Gen 3 and TKL Gen 3 | 1640, 1642 | 128 × 40 | Eight-row pages |
| Apex Pro TKL Wireless Gen 3 | 1644, 1646 | 128 × 40 | Eight parts with a model-specific command |
| Arctis Nova Pro wireless base stations | 12E0, 12E5, 225D | 128 × 64 | Two column blocks |
| Arctis Nova Pro wired stations | 12CB, 12CD, 12FA | 128 × 64 | Two column blocks |

The dimensions and product checks come from the existing
[keyboard](../integrations/steel/core/src/keyboards.rs) and
[station](../integrations/steel/core/src/nova.rs) drivers. Models with no
verified frame command, including Apex Pro Mini and the 2023 wireless TKL
receivers, remain excluded. An OLED mentioned in a product name does not
by itself supply a usable frame protocol.

## Page selection and handover

A shared layout replaces the rotating pages and pauses their rotation
clock. An approved OLED SDK frame takes priority over that layout until
the client clears it or its lifetime expires. The session SDK can temporarily
replace a saved layout under an [eight-second lease](screen-renderer.md#layout-and-ownership).
Temporary layouts cannot enable app sharing.

If earlier SteelNGine pages are enabled, GameSense frames and active
dial, battery or track overlays can cover the layout. The sleep policy
can also blank the display. ScreenNGine can drive the display and receive
approved OLED SDK content even if the earlier pages are off.

The engine reads layout changes at most ten times per second per connected
display and retains a renderer for animation. Static layouts are checked
at up to 10 FPS. Animated content and the OLED SDK can refresh at up to
25 FPS on a primary display, subject to transport limits. The engine checks the frame dimensions,
converts RGB to monochrome, then uses the existing packet packing, rate and
duplicate-frame controls. The primary display keeps its HID handle. Disabling ScreenNGine
returns to the former pages or to the device's release path. Removing the
device drops the renderer and its media state.

Fixture tests exercise the supported product list, ambiguous and duplicate
secondary collections, monochrome corners, frame
sizes, layout switching between instances, SDK and GameSense priority,
deduplication and release. No physical display was exercised for this change.

## Battery data

The engine timestamps battery answers independently of display refreshes.
Samples older than 75 seconds, timestamps in the future, missing replies
and out-of-range values are unavailable. A live receiver must match the
physical instance for a reading to reach the Hub. A receiver without an
instance identifier can only match a single unambiguous USB device.
An earbud pair reports the lower level of its connected members.

Zero percent is a valid result, including on a connected Nova headset.
On mice with the [Aerox step encoding](https://github.com/flozz/rivalcfg/blob/master/rivalcfg/devices/aerox3_wireless_wired.py#L163-L168)
the low seven bits encode steps 1 through 21. Step 1 means zero percent
and raw step 0 is outside the scale. Bit 7 is the charging flag.
