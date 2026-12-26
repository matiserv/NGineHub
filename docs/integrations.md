# Add a brand to NGineHub

The hub owns the window, illustrations, tabs, effects, animation, live preview, saving and feedback. An integration describes the hardware and handles its protocol. Users get the same controls in the hub and in the standalone app.

## What to provide

| Need | Type | What the hub supplies |
| --- | --- | --- |
| Device list | `device_panel::Device` | Header, tabs and illustration |
| Onboard settings | `device::Connection`, `device::Settings` | Direct editing on the illustration, charts, save and undo |
| LED placement | `lights::Shape` | Effect gallery, painting and preview |
| Color output | `lights::Output` | Local effects and Shared RGB |
| Model-specific artwork | `artwork::Artwork` | Custom device page and list illustrations |
| Brand-specific controls | `device_panel::Editor` | Extra tab on the same page |
| PC audio processing | `Integration::sound` | Tabs on the common Audio page |
| Brand-wide options | `Integration::settings` | A tab in Settings |

Open the page with `device_panel::mount`, `mount_with` or `mount_from`. A standalone brand app is a small program under `launchers/src/bin`. It runs `nginehub.exe --only <id>`, loading the same `Integration` without the rest of the hub. The UI is installed once. Each brand adds its own protocols and artwork.

Use the lowercase integration name for the Windows executable. For example, `launchers/src/bin/nubingine.rs` builds `nubingine.exe` and passes the stable ID `nubi` to the hub. Add the ID and display name to `launchers/build.rs` and use the same executable name in the installer, portable package and any startup entry.

## Organize the controls

- The **device page** contains settings specific to that unit, its lights and its screen.
- **Audio** contains the mixer, equalizers and microphone controls. Pass onboard headset EQ as regular settings (`Setting::EqualiserBand`). The hub automatically moves those controls to Audio.
- **Settings** covers the engine, permissions and data transfer. Set `Integration::startup` to get a startup switch.
- When a brand editor complements existing settings, use `Editor::joins` to specify the topic. This keeps the OLED layout and brightness together, for example.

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
- Choose `Picture::Svg`, `Picture::Png` or `Picture::Drawn`, a drawing function that receives current LED colors. An SVG needs `width`, `height` and `viewBox` in its header.
- `Place::left` and `Place::right` draw a line to the label on that side. `Place::inside` puts a small tile on the image. Coordinates are fractions of image width and height.
- Set `buttons`, `zones` and `parts` only to override defaults. Use `LightZone::Extra` numbered from 1 for unnamed zones. Leave unknown button locations unspecified to show numbers below the image.
- For keyboards, draw the enclosure. `keys` identifies the start and column count of the key block. The hub draws the keys.
- Show LEDs unlit so the hub can overlay colors. Use light from the upper left and graphite plastics without a blue tint. Omit text, fonts and logos. Review the result at heights of 300 and 64 pixels against `#16181d`.
- Shared artwork lives in `core/ui/art`. `device_art.rs` overlays LEDs. Match the image aspect ratio to `dimensions`.
- Only contribute artwork you can redistribute. Manufacturer photos and images usually carry restrictions.

See [SteelSeries](../integrations/steel/panel/src/art.rs), [Logitech](../integrations/life/panel/src/art.rs) and [HyperX](../integrations/hyper/src/art.rs) for examples.

## Live lighting

- `lights::Renderer` computes effects. `lights.json` stores the selected look. The integration does not write that file.
- Color sources in descending priority are game, Shared RGB, local effect and device firmware.
- `live::Publisher` publishes each frame sent to the hardware so the preview matches the output.
- Live output must use commands that leave persistent memory untouched. Without such commands, use `lights: None` to show onboard effects. For models that require a persistent write to change color, `Lights.still` limits the panel to static effects.
- `shared_rgb: false` restricts a model with LEDs to local effects. Use this when external control disables some of its buttons.
- `lights::adopt` imports a previous version's look while preserving newer choices.

## Report state accurately

- `Origin::Device` indicates a hardware read, `Remembered` the app's last write and `Assumed` initial values.
- `Storage` indicates whether settings survive disconnection.
- Report models with unconfirmed protocols without `connection`. The hub shows them without issuing commands.
