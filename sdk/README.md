# NGineHub External Integration SDK

For apps that use hardware already managed by the hub, see the [session SDK and Python examples](https://github.com/matiserv/NGineHub/blob/main/sdk/hub-api/README.md). This guide covers packages that add hardware support.

You can write an integration in **any language**. Provide a Windows program named `provider.exe` that reads JSON from standard input and responds to standard output. The hub draws controls, handles Shared RGB, and directs commands to the appropriate instance. Your program detects devices, reads their status, and executes changes.

There are two versions. **V1** has Shared RGB and simple controls: switch, slider, button, and text. **V2** adds [settings, battery, profiles, and custom drawing](#version-2-full-device-page), and the device receives the same page as the built-in brands. V1 packages work without changes.

If your hardware uses a protocol the hub already knows, or if you only want to replace the drawing, [you do not need a program](#device-package).

## License

This SDK, along with the Sample Light, Sample Mouse and Sample Device examples, is available under the [MIT license](LICENSE). You can use the examples in your own project, including commercial ones. When distributing copies or significant parts, include the license text with a copyright notice.

## Run the examples without the hub

There are two examples with a program: [Sample Light](sample-light/Provider.cs) for v1 and [Sample Mouse](sample-mouse/Provider.cs) for v2. [Sample Device](sample-device/integration.json) is a [package without one](#device-package).

[Sample Light](sample-light/Provider.cs) simulates a mouse pad with eight LEDs. It does not open any devices. It requires the `csc.exe` compiler with .NET Framework 4 and the `System.Web.Extensions` system library. Scripts do not download dependencies.

Unzip `NGineHub-Integration-SDK.zip` to an empty directory. Open PowerShell in the directory where you see the `sdk` folder. If you are using a repository, start in its root directory. Run

```powershell
.\sdk\test.ps1
```

[Test](test.ps1) compiles both examples, runs Sample Light in its package directory, and acts as a hub. It checks the scan, four languages, setting changes, erroneous requests, the last RGB frame, setting restoration, and process termination. To compile both examples without running tests, use `.\sdk\build.ps1`. Scripts save the result to `target\sdk\`. Neither script installs the integration.

You can also send commands to a single provider process.

```powershell
$scan = '{"op":"scan","api":1,"language":"en"}'
@(
    $scan
    '{"op":"set","device":"pad1","control":"brightness","value":35}'
    '{"op":"rgb","device":"pad1","colors":[[255,0,0],[255,80,0],[255,210,0],[0,255,0],[0,255,255],[0,0,255],[90,0,255],[255,0,180]]}'
    $scan
    '{"op":"rgb","device":"pad1","colors":[]}'
    $scan
) | & .\target\sdk\sample-light\provider.exe
```

In the second scan, the **State** field shows eight colors in the `#RRGGBB` format. After an empty frame, it returns **Online**, and **Brightness** remains at level 35. The **Test** button increases the counter in the **State** field. The example only remembers settings for the process lifetime.

## Build and install an executable package

1. Select a stable package identifier, e.g., `sample-light`. Every identifier in the API must be 1 to 48 characters, start with a lowercase ASCII letter, and contain only `a-z`, `0-9`, and `-`. The pattern is `^[a-z][a-z0-9-]{0,47}$`.
2. Create a directory with the same name. Place [integration.json](sample-light/integration.json) in UTF-8 with exactly four fields (and `artwork` in v2) and your own `provider.exe`. For interpreted languages, provide a Windows executable with the necessary environment. The hub runs the EXE directly **without arguments**, with the package directory as the working directory.
3. Copy the directory to `%LOCALAPPDATA%\NGineHub\integrations\`. The hub recognizes up to 32 packages. The manifest may take up to 64 KiB, and the EXE up to 128 MiB. Use plain files and directories without symbolic links.
4. Refresh the hub and enable the package in **Integrations → External integrations**. Approve only the apps you trust. If you change the EXE or manifest, the hub requires re-enabling. Before updating or removing the package, disable it in the hub.

The app runs with user permissions, including file and network access. A Job Object is used to terminate the process and its helpers along with the hub. It does not restrict system access. Approval covers the hashes of the manifest, the main EXE and the artwork. Independently verify additional libraries and remaining files from the provider.

Manifest example

```json
{"api":1,"id":"sample-light","name":"Sample Light","vendor":"Example"}
```

After building the example, install it for the first time in the same PowerShell window.

```powershell
$root = Join-Path $env:LOCALAPPDATA 'NGineHub\integrations'
$dest = Join-Path $root 'sample-light'
if (Test-Path -LiteralPath $dest) { throw 'The sample-light package already exists' }
New-Item -ItemType Directory -Path $dest | Out-Null
Copy-Item -LiteralPath '.\target\sdk\sample-light\integration.json', '.\target\sdk\sample-light\provider.exe', '.\target\sdk\sample-light\LICENSE' -Destination $dest
```

## NDJSON Protocol

One process handles multiple requests. Read from `stdin` until LF, process the request, write exactly one JSON object to a single line on `stdout`, terminate with LF, and flush the buffer. Encoding is UTF-8 without BOM. Each object can be up to **65 536 bytes**, excluding the line terminator. The **2 second** limit includes sending the request and receiving the response. Terminate the process upon EOF.

Do not send spontaneous notifications, logs, or empty lines to `stdout`. In the hub-run mode, `stderr` is omitted. The hub may terminate the process upon a transport error. Upon a specific command error, return, for example, `{"ok":false,"error":"Device not found"}` and wait for the next line.

### `scan` — detection, language, and settings

Request

```json
{"op":"scan","api":1,"language":"en"}
```

Answer

```json
{"ok":true,"devices":[{"id":"pad1","kind":"mousepad","name":"Example Pad","leds":8,"controls":[{"id":"power","label":"Power","type":"toggle","value":true},{"id":"brightness","label":"Brightness","type":"slider","min":0,"max":100,"value":75},{"id":"test","label":"Test","type":"button"},{"id":"state","label":"State","type":"text","value":"Online"}]}]}
```

- Return up to 32 connected devices. If no hardware is available, respond with `{"ok":true,"devices":[]}`.
- `device.id` identifies a specific instance in the package. For two identical mice, maintain separate, stable identifiers, e.g., assigned to serial numbers. Detection order may change after restart.
- `kind` types are `keyboard`, `mouse`, `mousepad`, `headset`, `microphone`, `motherboard`, `gpu`, `wheel`, `speakers`, and `strip` (LED strip).
- `leds` indicates the number of independent RGB points from 0 to 512. A value of 0 disables frame transmission for this device.
- Up to 32 controls are assigned to the device. Each has a unique `id` within the device. Translate `label` and status texts according to `language` (`pl`, `en`, `de`, `fr`). Preserve the same identifiers when changing the language. Names, labels, and text values must be non-empty, without control characters, and up to 180 UTF-8 bytes.

### `set` — change setting

```json
{"op":"set","device":"pad1","control":"power","value":false}
```

| Type | Data in `scan` | `value` in `set` |
|---|---|---|
| `toggle` | `value` as a boolean value | `true` or `false` |
| `slider` | integers `min`, `max`, `value`, where −100000 ≤ min < max ≤ 100000 | integer from `min` to `max` inclusive |
| `button` | no `value` field | `null` |
| `text` | `value` as status text | read only |

Check the device, control and value type before changing. Respond with `{"ok":true}` after a successful operation. In the next scan, return the current settings.

### `rgb` — Shared RGB

```json
{"op":"rgb","device":"pad1","colors":[[255,0,0],[255,80,0],[255,210,0],[0,255,0],[0,255,255],[0,0,255],[90,0,255],[255,0,180]]}
```

The frame contains exactly `leds` triplets of `[R,G,B]` in a fixed order. Channels are integers from 0 to 255. Check the entire frame before sending data to the hardware. Preserve local settings independently of subsequent frames.

```json
{"op":"rgb","device":"pad1","colors":[]}
```

An empty array ends synchronization and restores local control. To turn off all LEDs during synchronization, send a full zero frame. For both operations, confirm success with the response `{"ok":true}`.

## Version 2: full device page

Include `"api":2` in the manifest. The hub will then send `{"op":"scan","api":2,…}`, and `set` and `rgb` commands function as in v1. A complete example is [Sample Mouse](sample-mouse/Provider.cs).

### Additional fields in `scan`

```json
{"id":"mouse1","kind":"mouse","name":"Example Mouse","leds":2,
 "lights":[{"x":0.5,"y":0.22,"zone":"wheel"},{"x":0.5,"y":0.76,"zone":"logo"}],
 "settings":true,"battery":true,"note":"Wireless connection"}
```

| Field | Meaning |
|---|---|
| `lights` | Location of each LED in the order of `rgb`. `x` and `y` from 0 to 1, `y` increases downwards. Optionally `zone` (`logo`, `wheel`, `top`, `middle`, `bottom`, `left`, `right`, `extra:1`…) and `key`, which is the HID key code above the LED. Without this list, LEDs are in a single line. |
| `board` | Keyboard: `{"columns":18.25,"first_row":0}`. Width in standard keys. `first_row` is 1 if the F row is missing. |
| `single_colour` | LEDs have one color, so the hub hides the color selection. |
| `still` | Each frame is saved to the device's onboard memory. The hub then only proposes effects without movement. |
| `settings` | The device responds to `read` and `write`. |
| `battery` | The device responds to `battery`. The hub shows the level on the title bar, in the system tray, and in notifications. |
| `note` | A short note under the name. |

Controls from v1 (`controls`) go to the **Manufacturer Settings** tab. Use them only for things not in the settings table below.

### `read`: settings

```json
{"op":"read","device":"mouse1"}
```

```json
{"ok":true,"storage":"device","origin":"device",
 "battery":{"percent":72,"charging":false},
 "profiles":{"active":1,"count":2},"factory_reset":true,
 "lists":{"actions":[{"value":4,"label":"Back"},{"value":5,"label":"Forward"}]},
 "settings":[
  {"setting":"dpi_stage:1","type":"range","value":800,"min":100,"max":26000,"step":100,"unit":"dpi"},
  {"setting":"polling_rate","type":"choice","value":1000,"options":[{"value":500,"label":"500 Hz"},{"value":1000,"label":"1000 Hz"}]},
  {"setting":"button:forward","type":"choice","value":5,"options":"actions"},
  {"setting":"angle_snapping","type":"toggle","value":false},
  {"setting":"zone_colour:logo","type":"colour","value":[0,120,255]}]}
```

Provide values and ranges. The hub supplies setting names, ordering, tabs and translations. Only `settings` is required. All other fields are optional.

- Use `storage` = `device` for persistent settings or `until_reconnected` for temporary ones.
- Use `origin` = `device` for values read from the device, `remembered` for values cached by the provider, or `assumed` for defaults.
- `notice` describes a side effect of writing a setting. `model` supplies a model name discovered during the read. Always return it for a receiver that serves several models: the hub does not restore the settings of one model in another.
- `lists` lets multiple settings share a list of choices, so a keyboard with 100 keys can fit within the 64 KiB limit.
- Valid `unit` values are `level`, `dpi`, `percent`, `milliseconds`, `seconds_or_off`, `minutes_or_off`, `half_decibels` (include `zero` to specify the step that corresponds to 0 dB) and `hundredths_of_millimetre`.
- The limits are 256 settings and 512 list entries. The hub rejects the entire response if any entry is invalid, so a partial response cannot make settings appear to be missing.

| Tab | Setting names |
|---|---|
| Sensitivity, or Mouse settings for a mouse | `active_dpi_stage`, `dpi_stage_count`, `dpi_stage:N`, `dpi_stage_vertical:N`, `dpi_stage_colour:N`, `lift_off`, `angle_snapping` |
| Response, or Mouse settings for a mouse | `polling_rate`, `debounce`, `actuation_point`, `rapid_trigger`, `rapid_trigger_press`, `rapid_trigger_release`, `top_dead_zone`, `bottom_dead_zone`, `stability_mode`, `auto_calibration` |
| Lighting | `effect`, `brightness`, `idle_brightness`, `speed`, `direction`, `random_colour`, `colour:N`, `zone_colour:ZONE`, `reactive_colour`, `power_on_effect` |
| Game mode | `game_mode`, `lock_windows_key`, `lock_alt_tab`, `lock_alt_f4`, `snap_tap:left_right`, `snap_tap:forward_back` |
| Keys | `key:HID_CODE` |
| Fn layer | `fn_key:HID_CODE` |
| Buttons and wheel | `button:BUTTON`, `button_modifiers:BUTTON`, `wheel_mode`, `wheel_acceleration`, `smart_wheel` |
| Sound | `volume`, `high_gain`, `sidetone`, `noise_cancelling`, `noise_cancelling_level`, `ambient_volume`, `volume_limiter`, `surround`, `game_chat_balance`, `microphone_volume`, `microphone_mute`, `polar_pattern`, `high_pass_filter`, `microphone_noise_reduction`, `microphone_gate`, `microphone_levelling`, `line_output`, `stream_level:computer`, `stream_level:line_input`, `stream_level:microphone`, `bluetooth_at_start`, `bluetooth_calls`, `voice_prompts`, `wear_detection` |
| Equalizer, under AudioNGine in the hub | `equaliser_preset`, `equaliser_band:HZ` |
| Screen | `screen_brightness`, `screen_timeout` |
| Power | `microphone_light`, `transmitter_light`, `radio_mode`, `lighting_timeout`, `sleep_time`, `low_battery_warning` |

`BUTTON` is `left`, `right`, `middle`, `back`, `forward`, `dpi`, `wheel_up`, `wheel_down`, `tilt_left`, `tilt_right`, `sniper`, `side:PLATE:NUMBER` or `extra:N`.

### `write`, `battery`, `profile`, `factory`

```json
{"op":"write","device":"mouse1","changes":[{"setting":"dpi_stage:1","value":1600}]}
{"op":"battery","device":"mouse1"}
{"op":"profile","device":"mouse1","number":2}
{"op":"factory","device":"mouse1"}
```

`changes` contains only what the user changed. For `write`, `profile`, and `factory`, respond like `read`, with values **read after saving**. The hub will compare them with the request and inform the user if the device did not accept them. For `battery`, respond with `{"ok":true,"battery":{"percent":72,"charging":false}}`, and for a wired device use `{"ok":true,"battery":null}`. Omit `charging` if the device does not provide it. The hub polls the battery approximately every minute.

You have **10 seconds** for these four commands and `read`. During this time, the hub does not send RGB frames to your program.

On error, return `{"ok":false,"error":"asleep"}`. The hub knows the codes `asleep`, `unavailable`, `not_confirmed`, `changed_meanwhile`, `empty_profile`, `other_model`, `not_paired`, and `unexpected_reply`. Other texts are shown as connection loss.

### Custom artwork

For both integrations and device packages, draw your own schematic views of the hardware. Keep manufacturer logos, official product photos and marketing renders out of the package. Put brand and model names in the manifest to identify compatible devices.

Add an SVG or PNG file to the package directory and describe it in the [manifest](sample-mouse/integration.json) in the `artwork` field. `models` are model names, `width` and `height` are image proportions, and `buttons`, `zones`, and `parts` are locations on it. The `side` field indicates where to place the label: `left`, `right`, or `inside` (directly on the drawing). Headset and microphone parts are `headband`, `left_cup`, `right_cup`, `microphone`, `mute`, `gain`, and `pattern`. The keyboard provides `keys` with `x`, `y`, `width`, and `columns` fields, and the hub draws the keycaps.

The limit is 16 drawings of 512 KiB, PNG up to 4096 × 4096. The file name must follow the same pattern as the identifier. SVG must have a `viewBox` and cannot reference other files or the network.

## Device package

Many keyboards and mice from different brands use the same electronics. In this case, simply provide a description in `integration.json` with `"api": 2`, without `provider.exe`. The hub communicates with the device, so the device page, settings and battery status work just as they do for built-in integrations. The package cannot send its own bytes. User consent is still required and includes the description and drawings.

A ready example is [Sample Device](sample-device/integration.json).

```json
{
  "api": 2, "id": "my-keyboard", "name": "My keyboard", "vendor": "Example",
  "hardware": [{
    "name": "Brand Model 65",
    "usb": [
      { "vid": "0c45", "pid": "80af", "names": ["USB product name in Windows"] },
      { "vid": "0c45", "pid": "fefe", "names": ["Receiver product name"], "receiver": true }
    ],
    "protocol": { "type": "sonix", "layout": "65-iso", "magnetic": 3.2 }
  }]
}
```

- `usb` accepts up to 16 pairs of USB IDs per model. Use four hexadecimal digits for each ID. `names` are the exact USB product names. Provide them when the number belongs to multiple brands.
- Use `"receiver": true` for a wireless receiver. When the cable and receiver are connected together, the hub shows one device.
- If a built-in integration recognizes the same physical device, its entry takes precedence.
- A package can describe up to 64 models.

| `type` | Fields | Source |
|---|---|---|
| `sonix` | `layout`: `65`, `65-iso`, `65-home`, `65-home-iso`, `75`, `75-iso`, `81`, `85`, `tkl`, `tkl-iso`, `full`, `full-iso`. Optionally `magnetic` (key travel in mm, 1–4), `white_only`, `light_levels` (1–10, usually 5) and `key_delay`. `names` is required | manufacturer's web configurator |
| `compx` | `cid`, `mids`, `transport` (`feature` or `output`), `highest_dpi`, `dpi_stages` (1–8), `highest_rate` (1000, 2000, 4000, 8000). Optionally `main_lighting` and `buttons`, e.g., `{"left": 0, "right": 1}` | [protocol description](https://github.com/matiserv/NGineHub/blob/main/docs/protocols/compx.md) |
| `recognised` | `kind`, e.g., `keyboard` | device without a known protocol: name and drawing only |

A `compx` mouse reports its own `cid` and `mids`. If the values differ, the hub refuses to write. A VIA or Vial keyboard does not need a description because the hub recognizes it automatically.

**Drawings only.** Omit `hardware` and provide only `artwork`. Such a drawing will replace the appearance of every model with a matching name, including those from the built-in brand. For field descriptions, see [Custom artwork](#custom-artwork).
