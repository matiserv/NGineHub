# Add a brand to NGineHub

The hub owns the window, illustrations, tabs, effects, animation, live preview, saving and feedback. An integration describes the hardware and handles its protocol. Users get the same controls in the hub and in the standalone app.

> Wszystkie komponenty UI, zarówno podstawowe, jak i złożone, muszą należeć do wspólnej warstwy interfejsu. Integracje dostarczają dane, możliwości sprzętowe i składają widoki ze wspólnych komponentów. Jeśli brakuje komponentu, należy dodać go do core, zamiast implementować go wewnątrz integracji. Zasada obowiązuje wszystkie moduły NGineHub, bez wyjątków.

See the [shared UI contract](ui-architecture.md). A supplier provides a controller, device facts, protocol operations and artwork data. All layout, interaction and rendering live in core, including components currently used by only one device.

## What to provide

| Need | Type | What the hub supplies |
| --- | --- | --- |
| Device list | `device_panel::Device` | Header, tabs and illustration |
| Onboard settings | `device::Connection`, `device::Settings` | Direct editing on the illustration, charts, save and undo |
| LED placement | `lights::Shape` | Effect gallery, painting and preview |
| Color output | `lights::Output` | Local effects and Shared RGB |
| Model-specific artwork | `artwork::Artwork` | Custom device page and list illustrations |
| Related controls | `device_panel::Editor`, `TaskGroup` | A core panel grouped with related settings |
| Display capabilities | `screen::register_for` or `screen::workers` | The Screens editor, previews and ScreenNGine frames |
| Live data | `telemetry::Metric`, `telemetry::Snapshot` | Shared demand-driven sampling for dashboard and displays |
| Game controller | `Connection::gamepad`, `gamepad::Gamepad` | Button and stick test, vibration test, guided stick calibration with undo |
| Controller settings | `Setting::Stick`, `Travel`, `Motor`, `PadButton`, `PadExtra` | A card for each stick and trigger, vibration sliders and a grid of button assignments |
| PC audio processing | `Integration::sound` | Tabs on the common Audio page |
| Brand-wide options | `device_panel::Editor` in the hub, `Integration::settings` in a standalone app | An Integration tab on the device page, or Settings in standalone mode |

Open the page with `device_panel::mount`, `mount_with` or `mount_from`. A standalone brand app is a small program under `launchers/src/bin`. It runs `nginehub.exe --only <id>`, loading the same `Integration` without the rest of the hub. The UI is installed once. Each brand adds its own protocols and artwork.

Use the lowercase integration name for the Windows executable. For example, `launchers/src/bin/nubingine.rs` builds `nubingine.exe` and passes the stable ID `nubi` to the hub. Add the ID and display name to `launchers/build.rs` and use the same executable name in the installer, portable package and any startup entry.

## Organize the controls

- The **device page** contains settings specific to that unit, its lights and a shortcut to its display.
- **Audio** contains the mixer, equalizers and microphone controls. Pass onboard headset EQ as regular settings (`Setting::EqualiserBand`). The hub automatically moves those controls to Audio.
- **Settings** covers startup, permissions and data transfer. For shared engine options, use the device's existing controller with a gear tab named `device.integration`. Tell users that changes apply to all devices of the integration. Standalone apps expose the same controls through `Integration::settings`.
- Use `Editor::joins` for controls that complement an existing topic. Use `Editor::group` for the task family. The shared panel chooses the navigation layout. The controller provides `panel::Content`. Only core can construct a raw `PanelView`.
- **Tools → Screens** owns layouts, media, monitor settings and effects. Register the exact display ID and parent instance. For a multi-display device, each surface has its own ID. Send the resulting frame through the driver at the supported cadence. The optional legacy source supplies data only.
- **Dashboard** widgets and **Screens** share the same measurement descriptors. Expose data through core so the card and the pixel renderer can choose their own presentation. A missing measurement stays unavailable. Do not query hardware from a view.

## Cable and receiver

A cable and its receiver have separate USB IDs but are one device. Name the receiver after the model with ` (2.4 GHz)` at the end. The hub then hides an idle receiver and keeps the place on the desk.

If the receiver cannot name its device, pass both ends to `ngine_core::pairs::settle`. It remembers the pair, returns the model behind each receiver and moves the saved look. Report what the receiver says while the device is on the cable with `pairs::answered` or `pairs::silent`, so a wrong guess gets corrected. If the receiver names its device, use `pairs::confirmed`. If only a conversation shows whether a device has LEDs, pass the scan through `ngine_core::lit::settle`, so the device stays in Shared RGB after a restart and on its receiver. See [QmkNGine](../integrations/via/src/lib.rs) for an example.

## Own settings next to OpenRGB effects

A device can have settings from its own protocol and lights controlled by OpenRGB. Return `true` from `Connection::lacks_lighting` to show both on one card. The hub then sends each change only to the protocol it belongs to, and the effects stay available while the device sleeps. See the [Cooler Master mice](../integrations/coolermaster/src/mouse.rs).

## Batteries

Set `Settings::battery_percent` and `Settings::charging`. Use `None` for unknown charging status. Then supply a device list through `Integration`'s `batteries` field.

```rust
batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(connected()))),
```

- The hub builds the title bar indicators, tray icons and alerts from these readings.
- It polls every minute. For devices with slow full reads, implement a faster `Connection::battery`.
- If the brand runs an engine, return a `Reading` from its current state. Avoid starting it just for a battery reading.
- Match `instance` to the key returned by `detect` so clicking an indicator opens the correct page.

## Positions on the illustration

The hub derives positions from names. Integrations can omit button coordinates.

- Use `MouseButton` variants for mouse buttons. `Extra(n)` appears as a number below the picture.
- Use `LightZone` variants for lighting zones.
- Return the layout from `Connection::keyboard_shape` when the app does not control the LEDs of a keyboard, so its page still shows the keys. `lights::form::Form` has the positions for common cases. The same set of keys can be arranged in two ways, so choose the form per model and leave `None` if the layout is not confirmed.
- Return `true` from `Connection::paints_live` when the device takes live colors without storing them, even while it shows another effect. Its page then does not ask for permission to store animation frames.
- Use `Shape::Keys` for per-key lighting. For other layouts, use `Shape::board` with dimensions in key units. Add `Spot::under(HID_code)` if you know which key covers an LED.
- Use `Input::Range` for actuation points, DPI stages and EQ bands to display them as graphs.

## Model-specific artwork

Each device kind has a default illustration. Set `Integration`'s `artwork` field to override the picture and positions for selected models. The hub continues to handle labels, live colors, clicks and painting.

```rust
Artwork::new(
    DeviceKind::Mouse,
    &["Rival 5"],
    (516., 1010.),
    Picture::Svg(include_str!("../art/rival-5.svg")),
)
.buttons(&[(MouseButton::Back, Place::left(0.095, 0.564))])
.zones(&[(LightZone::Logo, Place::right(0.5, 0.903))])
```

- `models` matches whole words. “Rival 5” cannot match “Rival 500”. The longest matching name wins.
- Use `Picture::Svg` or `Picture::Png` for passive assets. For a keyboard with an auxiliary bank, use `Picture::Keyboard { shell, bank }`. Core owns the LED overlay. An SVG needs `width`, `height` and `viewBox` in its header.
- `Place::left` and `Place::right` draw a line to the label on that side. `Place::inside` puts a small tile on the image. Coordinates are fractions of image width and height.
- Set `buttons`, `zones` and `parts` only to override defaults. Use `LightZone::Extra` numbered from 1 for unnamed zones. Leave unknown button locations unspecified to show numbers below the image.
- For keyboards, draw the enclosure. `keys` identifies the start and column count of the key block. The hub draws the keys.
- Show LEDs unlit so the hub can overlay colors. Use light from the upper left and graphite plastics without a blue tint. Omit text, fonts and maker logos. Where the product carries a badge, draw the NGineHub monogram from `docs/images/nginehub.svg`. Review the result at heights of 300 and 64 pixels against `#16181d`.
- Shared artwork lives in `core/ui/art`. `device_art.rs` overlays LEDs. Match the image aspect ratio to `dimensions`. The 2D map stretches the picture to `Element::size` in [layout.rs](../core/runtime/src/layout.rs), the real size of the device, so a round part has to look round there.
- Only contribute artwork you can redistribute. Manufacturer photos and images usually carry restrictions.

See [SteelSeries](../integrations/steel/panel/src/art.rs), [Logitech](../integrations/life/panel/src/art.rs) and [HyperX](../integrations/hyper/src/art.rs) for examples.

## Live lighting

- `lights::Renderer` computes effects. `lights.json` stores the selected look. The integration does not write that file.
- Color sources in descending priority are game, Shared RGB, local effect and device firmware.
- `live::Publisher` publishes each frame sent to the hardware so the preview matches the output.
- Live output must use commands that leave persistent memory untouched. Without such commands, use `lights: None` to show onboard effects. For models that require a persistent write to change color, `Lights.still` limits the panel to static effects.
- The only exception is the user's own choice. On a device without live colors, the **Lighting** page offers a switch that is off by default and warns about memory wear. After the user agrees, core sends the picture through the device's ordinary lighting settings, at most five times a second. An integration does not implement this. It only has to report its effect and colors as settings. See [stored.rs](../core/runtime/src/lights/stored.rs) and [wear.rs](../core/runtime/src/lights/wear.rs).
- Core saves the user's own lights to `rgb-wear.json` before the first frame and writes them back when the effect ends, when the user withdraws consent, or at the next start after a crash. The device page keeps showing and editing the user's settings, not the current frame.
- The switch is not offered when `Lights` already reports live colors, or when a separate engine sends the colors, as with SteelSeries headsets.
- `shared_rgb: false` restricts a model with LEDs to local effects. Use this when external control disables some of its buttons.
- `lights::adopt` imports a previous version's look while preserving newer choices.

## Report state accurately

- `Origin::Device` indicates a hardware read, `Remembered` the app's last write and `Assumed` initial values.
- `Storage` indicates whether settings survive disconnection.
- Report models with unconfirmed protocols without `connection`. The hub shows them without issuing commands.
