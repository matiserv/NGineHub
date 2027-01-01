# DarkNGine on Windows

DarkNGine reads the settings of Dark Project keyboards and mice and saves them to their onboard memory. This brand uses several hardware platforms, each with its own protocol.

## Keyboards

| Keyboards | USB | Available settings |
| --- | --- | --- |
| ALU104, ALU68A Zenith, ALU85A | `05AC` and `0C45`, by USB product name | lighting, saved key colors, keys, Fn layer, macros, Snap Tap, game mode locks |
| Terra Nostra V2 | `0C45:8007` | the same, Mod-Tap and Toggle |
| ALU87 HE, ALU68A Relic, Terra Praesentis | `0C45:80AC`, `0C45:05AC`, `0C45:80F1` | the same, DKS, polling rate, actuation point, Rapid Trigger, and dead zones |
| ALU87B Gamma | `1CA4:0101` | lighting, saved key colors, four key layers, Snap Tap, actuation point, Rapid Trigger, dead zones, DKS, Mod-Tap, Toggle, END, macros, travel preview, calibration |
| ALU87A Violet, Midnight, Daylight, Bushido, Celestial, Delta, Fuji, Onionite | `342D:E40F`, `342D:E410` | three profiles, lighting, saved key colors, keys, Fn layer, macros, Snap Tap, debounce. Polling rate on wired models, sleep time on Onionite |
| ALU87A Onionite via receiver | `342D:E411` | saved lighting on the active profile and battery reading |
| DP One 87, ANSI and ISO | `1A2C:1514`, `1A2C:1513` | lighting, saved key colors, keys, macros, Snap Tap |
| KD98A Sunset, USB name `SUNS_ANSI_EN` | `05AC:024F`, `05AC:0250` | lighting, saved key colors, keys |
| KD98A, USB name `KD98` | `05AC:024F`, `05AC:0250` | lighting, saved key colors |
| KD68B, KD83A, KD87A, KD104A | `0416:C345` | lighting, keys, Fn layer, macros, Snap Tap |
| KD83A and KD87A BFG Edition | `342D:E392`, `342D:E393` | lighting, keys, Fn layer |
| Terra Nova and Terra Nostra with factory firmware | `0C45:8006`, `FEFE:003D` | lighting, saved key colors, keys, Fn layer, Snap Tap |
| Terra Nova and Terra Nostra with Vial firmware | `342D:E40B` | lighting, keys, Fn layer |
| KD3B rev.2 | `195D:2061` | live colors only |

Macros, DKS, Snap Tap, saved key colors and debounce appear only if the keyboard returns them in the expected form. If it does not, the rest of the page still works. SONiX, Gamma and factory Terra keyboards can also restore their factory settings from the panel.

The full list is in the [catalog](../integrations/dark/src/catalog.rs). For protocol details, see [SONiX](protocols/sonix.md), [QMK](protocols/qmk.md), and modules in [protocols/](../integrations/dark/src/protocols/).

### Snap Tap

Snap Tap is available for A + D and W + S. When it is on, you can choose what happens while both keys are held: the last pressed key wins, one chosen key always wins, or neither works. Gamma has only the first option. Pairs made in the manufacturer's app stay as they are.

### Macros

Open **Assignments → Hardware macros**, choose one of ten macros and add its steps. Then assign it to a key on the **Keys** tab. A step is a key press or release with a pause. Missing releases are added, so a macro never leaves a key held down. A macro with mouse clicks or other unknown steps is not shown and stays unchanged.

| Keyboards | Steps | Playback |
| --- | --- | --- |
| ALU104, ALU68A, ALU85A, ALU87 HE, Terra Nostra V2, Terra Praesentis | up to 64 in one macro, about 126 in all macros together | once, several times, until pressed again |
| ALU87A | up to 64 in one macro | once, several times, until pressed again, while held |
| DP One 87 | up to 64 in one macro | once, several times |
| KD68B, KD83A, KD87A, KD104A | up to 62 in one macro | once, several times, until pressed again, while held |

SONiX and ALU87A keyboards store the playback mode with the key, not with the macro. The setting therefore appears after you assign the macro and save, and it changes all keys with that macro. If those keys differ, it stays hidden. On ALU87A macros can be assigned only to the normal layer, because the manufacturer's app saves the Fn layer's playback mode in a different place than it reads it from.

Gamma has its own macros, described below.

### DKS, Mod-Tap and Toggle on SONiX

Choose a key on the response page. The magnetic keyboards ALU87 HE, ALU68A Relic and Terra Praesentis offer all three functions, Terra Nostra V2 offers Mod-Tap and Toggle. DKS also has two depths: where the press begins and where the key counts as fully pressed. A key with a function cannot belong to a Snap Tap pair. Choosing no function brings back the factory action. The manufacturer's limit of 40 such keys applies here too.

### ALU87B Gamma

The protocol comes from the manufacturer's [web configurator](https://software.darkproject.eu/). Nobody has tried DarkNGine with a physical Gamma yet. Save one ordinary setting first, such as the brightness, unplug the keyboard and check that it stayed. Only then use macros and calibration.

- **Key function.** Choose a key on the response page. DKS sends up to four keys at chosen moments of the press. Mod-Tap sends one key when you tap and another when you hold. Toggle and END send one selected key. A key has one function at a time, so choosing one hides its base assignment and its own actuation point. Choosing no function brings them back. W, A, S and D cannot combine a function with Snap Tap.
- **Macros.** There is room for seven macros of 32 steps. A step is a key press or release with a pause of up to 2 s after it. Missing releases are added, so a macro never leaves a key held down. Macros appear only if the keyboard can return what it has stored, because otherwise a save could not be checked. The manufacturer's app writes every macro to the same place. If two keys share one, DarkNGine gives the edited key its own copy. With no free place left, nothing is sent.
- **Calibration.** Select **Calibrate the keys**, start it and press every key slowly to the bottom. The page lists the keys that are left. Calibration ends when all keys are done, when you stop it or leave the page, and after 15 minutes. Unsaved changes have to be saved or discarded first.
- **Fn light.** Choose Fn on the drawing of the **Keys** tab to set its color. The key itself cannot be reassigned.
- MPT keys keep their settings and appear as **Other, from device**. The keyboard does not report MPT depths, so an edit would replace them blindly.

## Live colors

By default, shared effects use only commands that avoid persistent writes. Hardware testing is still pending.

| Keyboard | LEDs | After releasing control |
| --- | --- | --- |
| KD98A with USB product name `KD98` | every key | the last frame remains |
| KD3B rev.2 `195D:2061` | every key | the last frame remains |
| Terra Nova and Terra Nostra with Vial | every key | the previous effect returns |
| KD83A and KD87A BFG Edition | one color for the entire keyboard | the previous effect returns |
| SONiX models over USB or a [compatible receiver](protocols/sonix.md#through-the-24-ghz-receiver) | every key | the onboard effect returns by itself |
| Witmod KD68B, KD83A, KD87A and KD104A after the [power-cycle test](dark-project.md) | per-key | the last colors may remain |
| ALU87B Gamma with [firmware 1.0.6 or 1.0.7](dark-project.md#gamma-live-colors), other versions after the [same test](dark-project.md#gamma-persistence-test) | every key | the saved key colors return |

- KD98A and KD3B restore their own effect after disconnection. KD98A can also be switched by saving a different effect in the panel. The panel warns about this under the keyboard name. Releasing control leaves persistent memory untouched to avoid wear.
- KD98A named `SUNS_ANSI_EN` has a different LED numbering that no one has checked with live colors, so shared RGB leaves it out. Its saved key colors can be edited.
- ALU87A, DP One and the factory Terra boards save every color to memory. Shared RGB leaves them out until you [allow it](dark-project.md#animations-despite-memory-writes). Witmod supports manual frames and requires checking retention on the connected board before streaming.
- SONiX has a [command for live colors](protocols/sonix.md#live-colors), taken from the manufacturer's page. The 2.4 GHz receiver has separate commands for the same purpose. Neither is confirmed on a Dark Project keyboard yet.

## Mice

| Mouse | Wired | Receiver | Maximum DPI |
| --- | --- | --- | ---: |
| Novus, Novus SE, Novus Pro | `3554:FB09`, `3554:FB06` | `3554:FB08`, `3554:FB0A`, `3554:FB07` | 26 000 |
| Novus Onionite | as above plus `3554:F511` | as above plus `3554:F5D5` | 26 000 or 10 000, depending on version |
| Nexus | `3554:F53D` | `3554:F53E` | 26 000 |
| Nexus Ultra | `3554:FB05` | `3554:FB07` | 26 000 |
| ME4 Wireless | `25A7:FA7B` | `25A7:FA7C` | 26 000 |
| ME4 One Wired | `2EA8:2203` | | 12 400 |

The panel shows DPI stages and colors, polling rate, lift-off distance, debounce, angle snapping, sleep and battery level. See the [mouse catalog](../integrations/dark/src/mice.rs) and [Compx implementation](../core/runtime/src/protocols/compx.rs).

Other brands use the same USB IDs. The hub marks an uncertain name with a question mark and asks for the vendor and model IDs before reading settings. A mismatch prevents writes.

- A mouse can also appear in GeneNGine because the Genesis Zircon XIII shares its USB ID with the ME4. Only the matching integration connects.
- We leave polling rates above 1000 Hz and DPI settings above the table limits untouched. Their encoding has not been verified.
- Lighting and button assignments of the Compx mice are unavailable. The manufacturer's apps do not describe the effects, and no source confirms the order of buttons in memory.
- ME4 One Wired uses its own protocol. The panel changes DPI stages, polling rate, debounce, angle snapping, ripple control and lighting. Every save sends the whole settings block together with the buttons. DarkNGine therefore writes only after a complete reading with the expected markers and sensor, sends the buttons back unchanged and compares them afterwards. The logo light, button assignments and macros are not available.
- The manufacturer's software does not identify which ID belongs to Novus SE and which to Pro.

## What is left out

| Model | Missing | Reason |
| --- | --- | --- |
| ALU87B Gamma | MPT | its depths cannot be read |
| ALU87A | polling rate on Onionite, macros on the Fn layer | on Onionite the same byte holds something else. The playback mode of the Fn layer has no certain place |
| ALU87 HE, ALU68A Relic, Terra Praesentis | Rapid Snap, calibration, travel preview | the saved copy of the manufacturer's page does not say how Rapid Snap decides or which of its two calibration commands a model needs |
| Terra Nostra V2 | the function named CB | its meaning is not described |
| ALU87A Onionite receiver | everything except lighting and battery | only this part of the wireless protocol is known |
| KD98A | Fn layer, and keys on the version named `KD98` | their places in memory are not known |
| Witmod | saved key colors | they can be written but not read back |
| Factory Terra | light direction, macros | the direction is not described. The manufacturer's app never reads macros back, so a save could not be checked |
| KD98A | macros, Snap Tap | the same about macros. The manufacturer's app has no Snap Tap for this keyboard |
| KD83A and KD87A BFG, Terra with Vial firmware | macros | NGineHub does not send macro contents to QMK keyboards |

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

- Tests use simulated devices. We have no results from physical units, including Gamma, factory Terra and ME4 One Wired.
- The number `0416:C345` is also used by Red Square keyboards. The app asks the keyboard for the model and does not save anything to unrelated devices.
- Two versions of Terra use numbers also found on numeric keypads. The exact USB product name determines this.
- DarkNGine leaves unknown key functions and macros alone. Witmod can show colors from the app using a separate direct command.
- The profile and effect of an ALU87A can change outside the panel. If the active profile is not the one on the page, the app writes nothing. Saving keys leaves the lighting alone.
- Writing ALU87A key assignments wears out flash memory, so it only occurs after clicking **Save to device**.

Run `cargo test --locked -p dark --lib`.
