# DarkNGine lighting

The **RGB test** tab shows the connection type and the USB ID. A Windows global macro works through the input system even if DarkNGine cannot address any LEDs. Include the model, cable or receiver, USB ID and firmware version in a lighting report. Close other lighting apps first.

## What works on each connection

| Keyboard | Connection | Onboard effects | NGineHub lighting |
|---|---|---|---|
| KD87A, KD104A, KD83A and KD68B on Witmod | cable, `0416:C345` plus exact model | read and write | per-key, one frame by request, streaming after the test below |
| KD83A and KD87A BFG | VIA cable, `342D:E392/E393` | read and write | one live color for the entire board, restores previous effect |
| ALU87A including wireless Onionite | Gsky cable, `342D:E40F/E410` | read and write, three profiles | uses the keyboard's saved map |
| ALU87A Onionite | receiver, `342D:E411` | active profile and battery | saved effects only, use USB for key assignments |
| DP One 87 | ANSI or ISO cable, `1A2C:1514/1513` | read and write | onboard only |
| SONiX models in the [catalog](../integrations/dark/src/catalog.rs), such as ALU104 V2 | USB | read and write | live per-key, the onboard effect returns by itself, not tested on hardware |
| The same SONiX models | supported 2.4 GHz receiver | read and write | live per-key with [separate commands](protocols/sonix.md#through-the-24-ghz-receiver), not tested on hardware, drains the battery faster |
| KD98A | USB name `KD98` | read and write | live per-key, last frame remains |
| KD98A Sunset | USB name `SUNS_ANSI_EN` | read and write, including saved key colors | onboard only |
| KD3B rev. 2 | USB, `195D:2061` | no safe settings read | live per-key, last frame remains |
| Terra Nova or Nostra | Vial cable, `342D:E40B` with Vial serial mark | read and write | live per-key, restores previous effect |
| Terra Nova `0C45:8006` and Terra Nostra `FEFE:003D` | cable, factory firmware | read and write, including saved key colors | onboard only |
| ALU87B Gamma | cable, `1CA4:0101` | read and write, including saved key colors | live per-key on [firmware 1.0.6 and 1.0.7](#gamma-live-colors), other versions after the [test below](#gamma-persistence-test), not tested on hardware |

SONiX uses a [separate command for live colors](protocols/sonix.md#live-colors). Gsky, DP One, KD98A Sunset and the factory Terra boards store lighting changes. Gamma stores them only when told to, see [Gamma live colors](#gamma-live-colors). On these platforms you can edit the colors saved in the keyboard after you choose its per-key effect. No frame loop writes their memory unless you allow it with the switch in **Lighting**, see [Animations despite memory writes](#animations-despite-memory-writes).

The [Web Lab](https://software.darkproject.eu/) Gsky wireless module uses
collection FF60/61. Ten 28-byte fragments carry a 256-byte profile, each
with a four-byte header and a numbered acknowledgement. The driver
verifies the active profile and its original contents before saving, then
reads it back. A missing acknowledgement stops the transfer. Battery
requests use a separate short transaction. These paths have fixture
coverage only. Wired access remains available if a receiver rejects them.

The same configurator lists a 128-position Sunset matrix that diverges
from the known KD98 live protocol, including the Escape and arrow indices.
It uses that matrix for the editor and does not demonstrate a volatile
Sunset frame. DarkNGine uses the same matrix for the saved colors and key
assignments. The factory Terra boards use HFD, an older relative of SONiX.
Gamma uses SparkLink. Neither the Dark Project configurator nor the chip
maker's [own page](https://hub.sparklinkplayjoy.com) and
[protocol package](https://www.npmjs.com/package/@sparklinkplayjoy/protocol-keyboard)
mentions a command that shows colors without storing them, but the firmware
[has a way](#gamma-live-colors). The author of
[OpenDriver](https://github.com/swrd1337/OpenDriver/blob/main/docs/PROTOCOL.md)
unplugged an AK680 MAX, which uses the same commands, and its key colors stayed.
Newer SparkLink keyboards on usage page `FFB0` do have live colors, but Gamma
reports only `FFA0`. The BFG VIA interface has no confirmed command for
streaming individual keys.

The configurator was read again on 1 January 2027 (build of 29 October 2026).
Its Gamma driver uses commands `00`, `01`, `12`, `18`, `20`, `23` to `2A` and
`2C`. Key colors go out only with `2A`.
`SyncFlag` in its model list is not used by any code. KD3B is not in the
configurator.

KD3B rev. 2 cannot serve as a template for Gamma. Its live frame is a pair of
256-byte reports `08 07` on usage page `FFC2`, while Gamma accepts only 64-byte
frames on `FFA0` from a different chip maker. DarkNGine sends KD3B the same
bytes as [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/tree/master/Controllers/DarkProject).

DP One shares its protocol with Red Square Keyrox TKL (`1A2C:1511`), which
[OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/tree/master/Controllers/RedSquareKeyroxController)
paints with the same command `07` and the same key positions. One report
carries the whole keyboard. OpenRGB does not say whether the colors survive a
power cycle, so DP One still counts as a board that stores them.

## Witmod setup and persistence test

1. Connect the keyboard directly by USB. In **RGB test**, choose **Check model and mode**. A failed match prevents all configuration and color writes. DarkNGine yields to external OpenRGB sessions.
2. In the keyboard's onboard lighting settings, select **Key colors**, set brightness above zero, and save to the device. Changing to that mode sends the first color to all mapped keys once. The effect selection may be permanent.
3. Use the lighting editor to paint keys. **Send colors once** on **RGB test** applies a snapshot of that device's saved look. There is no hardware readback of individual LEDs.
4. To check for retention, choose **Send test pattern**. The frame may persist. Verify red Esc, green Space and blue Right Arrow. Unplug the keyboard, wait until the app detects removal, and reconnect to the same USB port. Choose **Check model and mode** again. If needed, reselect **Key colors**.
5. Enable live RGB only if the pattern appeared and **did not survive** the power cycle. If it stayed, the pattern was wrong, or the result was unclear, keep manual control. The check is per USB instance, exact board code and firmware. Disconnecting again or exiting the app clears the permission. Colors in the editor are saved separately on the PC.

Once enabled, local or shared RGB sends only changed frames. Selecting another onboard mode suspends output. Releasing control closes the interface without saving another mode, so the last colors may remain. A visual power-cycle test checks retention, it cannot prove the absence of all internal flash operations.

## Gamma live colors

This section comes from reading the machine code of the official `GK8440`
firmware 1.0.6 and 1.0.7. Both versions handle key colors in the same way.
Nobody has watched it on a physical keyboard yet.

- `2A` with a first data byte of `01` changes up to 14 keys in a RAM table. The
  renderer draws the **Key colors** effect from that table, so the change is
  visible without a write to flash.
- The firmware stores the whole table only after a packet that carries exactly
  one key and is padded with `FF`. This erases one flash page. A packet that
  starts with `FE FE FE FE` does the same once for every unused entry, up to 14
  times. DarkNGine never sends it.
- Animation frames therefore never contain a single key. If one key changed, it
  is sent twice in the same packet.
- A save from the page ends with one key in its own packet, so it erases the
  page once no matter how many keys changed. During an animation the page first
  puts all your colors back, because the save covers the whole table.
- The keyboard confirms every packet. DarkNGine waits for that instead of a
  fixed pause, and sends only the keys that changed, at most 30 frames a second.

Live colors need the **Key colors** effect with brightness above zero. DarkNGine
does not select it for you, because that is a stored setting. Your key colors
return when control is released, and also after reconnecting.

On any other firmware version the keyboard has to pass the test below.

## Gamma persistence test

Gamma returns its key colors, so DarkNGine reads the result instead of asking you to judge it.

1. Connect the keyboard by cable. In its onboard lighting settings select **Key colors**, set brightness above zero and save to the device. Then choose **Check model and mode** on **RGB test**.
2. Choose **Send test pattern**. DarkNGine remembers your key colors first, so keep the app open until the test ends. If the keyboard does not return exactly the pattern, your colors go back at once and the test ends.
3. Wait at least 10 seconds, because some controllers save with a delay. Unplugging earlier cancels the test. This also applies to Witmod.
4. Unplug the keyboard, wait until it leaves the list, reconnect it to the same port and choose **Check model and mode** again.

If the pattern is still there, every animation frame would wear the memory. Your colors are written back, and shared RGB stays off unless you [allow it anyway](#animations-despite-memory-writes). If your own colors are back, you can enable live RGB until the keyboard is disconnected or the app exits. During live RGB the page keeps showing the colors you chose, and they return when control is released.

## Animations despite memory writes

ALU87A, DP One, KD98A Sunset, Witmod, the factory Terra boards and Gamma with unknown firmware have a switch in **Lighting** that allows animations and RGB Studio even though every color is saved. It is off by default and asks for confirmation.

- A moving effect writes up to five times a second, which is up to 18,000 writes an hour. Memory of this kind usually lasts for 10 to 100 thousand writes, so a constant animation can wear it out in half an hour to a few hours. This is a general figure, not a measurement of these keyboards.
- Boards that report their key colors are painted key by key. Witmod does not report them, so without its test the whole keyboard gets one color.
- NGineHub saves your lights on the PC before the first frame and writes them back afterwards.
- The path is covered by tests with simulated devices only.

## Key map without live control

A keyboard is drawn with its keys even when the app does not control its LEDs. The connection reports the layout with `Connection::keyboard_shape`. This covers SONiX, ALU87A, DP One, Gamma and the factory Terra boards. KD98A Sunset still shows a list, because nobody has confirmed where its keys are.

## Wire format and confidence

Interface 2, usage page `FF1B`, usage `0091`, report ID `01`. The model is the fifth comma-separated field in a `0D` reply. A matching PID, product name or prefix alone is insufficient because Red Square and other keyboards share the USB ID.

| Reported code | Layout | Evidence |
|---|---|---|
| `GK8110DPRGBEU`, `GK8110UKDPRGB` | KD87A ANSI, ISO | 87-key map cross-checked against the [KD87A driver](https://github.com/pavel-one/RGB-Keyboard-Driver) and [Witmod controller](https://gitlab.com/CalcProgrammer1/OpenRGB/-/tree/master/Controllers/WitmodKeyboardController) |
| `GK8120SKRGB` | KD104A ANSI | [OpenRGB !3411](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/3411) reports successful keypad testing on Windows 11 |
| `GK8170MDPRGBEU`, `K8170DPUKRGB` | KD83A ANSI, ISO | compact matrix from [Web Lab](https://software.darkproject.eu/) |
| `GK8150SKRGB`, `GK8150SKRGBEU`, `GK8151UKDPRGB` | KD68B ANSI, ISO | Web Lab uses the compact matrix with different legends. The Escape and right-column positions are inferred from the physical layout. |

The [Linux launcher](https://github.com/allllpina/darkproject-fix) includes a snapshot of the web configurator. Web Lab uses `09` for custom lighting. The KD87A driver and OpenRGB use `0F` for direct frames. They do not establish the persistence of every firmware version. NGineHub never sends `09`. It reads `07` with index 1 and changes the effect to `0A` only via a user-initiated settings save.

The hardware grid has 6 rows of 22 cells. Each cell occupies three bytes in RGB order. The 396 bytes go into eight 64-byte reports with a six-byte header. Byte 4 is the zero-based packet number, byte 5 the payload length, seven times 54 and finally 18. Empty cells stay black. The code derives addresses from the grid instead of copying a driver table. See [layout.rs](../integrations/dark/src/protocols/witmod/layout.rs) and [live.rs](../integrations/dark/src/protocols/witmod/live.rs).

**Verification** uses fake HID ports. No Dark Project hardware was tested in this release. Compact and ISO maps particularly need physical validation of Esc, navigation, ISO keys and the bottom row. External reports concern their authors' implementations. See [Eclipse](https://github.com/patryksztuczka/eclipse), [Fuji](https://github.com/CyberIce2077/fuji), [SONiX](protocols/sonix.md), [QMK](protocols/qmk.md) and the [device review](review-dark.md) for other platforms.
