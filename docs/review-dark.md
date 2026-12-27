# DarkNGine on Windows

DarkNGine reads the settings of Dark Project keyboards and mice and saves them to their onboard memory. This brand uses several hardware platforms, each with its own protocol.

## Keyboards

| Keyboards | USB | Available settings |
| --- | --- | --- |
| ALU104, ALU68A Zenith, ALU85A, Terra Nostra V2 | `05AC` and `0C45`, by USB product name | lighting, keys, Fn layer, Snap Tap, game mode locks |
| ALU87 HE, ALU68A Relic, Terra Praesentis | `0C45:80AC`, `0C45:05AC`, `0C45:80F1` | the same, polling rate, actuation point, Rapid Trigger, and dead zones |
| ALU87A Violet, Midnight, Daylight, Bushido, Celestial, Delta, Fuji, Onionite | `342D:E40F`, `342D:E410` | three profiles, lighting, keys, and Fn layer |
| ALU87A Onionite via receiver | `342D:E411` | saved lighting on the active profile and battery reading |
| DP One 87, ANSI and ISO | `1A2C:1514`, `1A2C:1513` | lighting and keys |
| KD98A Sunset | `05AC:024F`, `05AC:0250` | lighting |
| KD68B, KD83A, KD87A, KD104A | `0416:C345` | lighting |
| KD83A and KD87A BFG Edition | `342D:E392`, `342D:E393` | lighting |
| Terra Nova and Terra Nostra with Vial firmware | `342D:E40B` | lighting |

The full list is in the [catalog](../integrations/dark/src/catalog.rs). For protocol details, see [SONiX](protocols/sonix.md), [QMK](protocols/qmk.md), and modules in [protocols/](../integrations/dark/src/protocols/).

## Live colors

We send shared effects only through known commands that avoid persistent writes. Hardware testing is still pending.

| Keyboard | LEDs | After releasing control |
| --- | --- | --- |
| KD98A with USB product name `KD98` | every key | the last frame remains |
| KD3B rev.2 `195D:2061` | every key | the last frame remains |
| Terra Nova and Terra Nostra with Vial | every key | the previous effect returns |
| KD83A and KD87A BFG Edition | one color for the entire keyboard | the previous effect returns |
| Witmod KD68B, KD83A, KD87A and KD104A after the [power-cycle test](dark-project.md) | per-key | the last colors may remain |

- KD98A and KD3B restore their own effect after disconnection. KD98A can also be switched by saving a different effect in the panel. The panel warns about this under the keyboard name. Releasing control leaves persistent memory untouched to avoid wear.
- KD98A named `SUNS_ANSI_EN` has a different LED numbering that no one has checked, so it remains with onboard effects.
- ALU87A and DP One save every color to memory. SONiX lacks a confirmed volatile command. Witmod supports manual frames and requires checking retention on the connected board before streaming.

## Mice

| Mouse | Wired | Receiver | Maximum DPI |
| --- | --- | --- | ---: |
| Novus, Novus SE, Novus Pro | `3554:FB09`, `3554:FB06` | `3554:FB08`, `3554:FB0A`, `3554:FB07` | 26 000 |
| Novus Onionite | as above plus `3554:F511` | as above plus `3554:F5D5` | 26 000 or 10 000, depending on version |
| Nexus | `3554:F53D` | `3554:F53E` | 26 000 |
| Nexus Ultra | `3554:FB05` | `3554:FB07` | 26 000 |
| ME4 Wireless | `25A7:FA7B` | `25A7:FA7C` | 26 000 |

The panel shows DPI stages and colors, polling rate, lift-off distance, debounce, angle snapping, sleep and battery level. See the [mouse catalog](../integrations/dark/src/mice.rs) and [Compx implementation](../core/runtime/src/protocols/compx.rs).

Other brands use the same USB IDs. The hub marks an uncertain name with a question mark and asks for the vendor and model IDs before reading settings. A mismatch prevents writes.

- A mouse can also appear in GeneNGine because the Genesis Zircon XIII shares its USB ID with the ME4. Only the matching integration connects.
- We leave polling rates above 1000 Hz and DPI settings above the table limits untouched. Their encoding has not been verified.
- Mouse lighting and button assignments are unavailable. The manufacturer's apps do not describe the effects, and no source confirms the order of buttons in memory.
- The manufacturer's software does not identify which ID belongs to Novus SE and which to Pro.

## Detection only

| Model | Reason |
| --- | --- |
| Terra Nova `0C45:8006` and Terra Nostra `FEFE:003D` with factory firmware | older, different protocol variant |
| ALU87B Gamma | it is unknown if the settings are permanent |
| Mouse ME4 One Wired `2EA8:2203` | saving overwrites all settings along with buttons, and the reading layout has not been confirmed |

KD3B accepts live colors. Settings are read-protected, so the hub leaves them alone. A blind write would erase existing settings.

The app does not detect headsets and microphones. The manufacturer does not publish their USB IDs. We also skip the configurator hub.darkproject.ru because its creators forbid code analysis.

## Sources

- [Eclipse](https://github.com/patryksztuczka/eclipse), tested by author on ALU87A Onionite. Writing a normal key layer is lost if the keyboard does not receive an Fn layer immediately after. Integration always sends both.
- [Fuji](https://github.com/CyberIce2077/fuji), tested by author on DP One 87 ISO. Confirms persistent saving of effects and keys.
- [KD98 in OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/3951). Confirms persistent saving of lighting and transient live colors.
- [darkproject-kd3b-control](https://github.com/Akseleron/darkproject-kd3b-control), tested by author on KD3B rev.2, and [OpenRGB driver](https://gitlab.com/CalcProgrammer1/OpenRGB/-/tree/master/Controllers/DarkProject). Only describe live colors.
- [KD104A in OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/3411) and configurator [software.darkproject.eu](https://software.darkproject.eu/).
- Mouse programs from [darkproject.eu/drivers](https://darkproject.eu/drivers). We unpacked and read the files without running them. They contain USB IDs, model numbers, and DPI ranges, and the Novus program library confirms the setting location in memory.

## Limitations

- Tests use simulated devices. We have no results from physical units.
- The number `0416:C345` is also used by Red Square keyboards. The app asks the keyboard for the model and does not save anything to unrelated devices.
- Two versions of Terra use numbers also found on numeric keypads. The exact USB product name determines this.
- DarkNGine leaves onboard macros and existing color maps alone. Witmod can show colors from the app using a separate direct command.
- The profile and effect of an ALU87A can change outside the panel. If the active profile is not the one on the page, the app writes nothing. Saving keys leaves the lighting alone.
- Writing ALU87A key assignments wears out flash memory, so it only occurs after clicking **Save to device**.

Run `cargo test --locked -p dark --lib`.
