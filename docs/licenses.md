# NGineHub licenses

[Project notice](../NOTICE.md#english) · [Device artwork guidelines](../CONTRIBUTING.md#device-artwork)

## Project code

The [Mozilla Public License 2.0](../LICENSE) covers the NGineHub source code in this repository, including the core, UI, release tools and built-in integrations SteelNGine, HyperNGine, LogiNGine, GigaNGine, GainNGine, RazeNGine, AsuNGine, CorsNGine, GeneNGine, DarkNGine, NubiNGine, MystNGine, CoolNGine, RocNGine, WootNGine, QmkNGine, EndoNGine, AimNGine, PadNGine, rgbNgine, LumiNGine and AudioNGine. The hub also includes the mobile server and the separate momentsNgine recorder. The SDK exceptions are listed below. Third-party libraries and assets retain their own licenses.

The [MIT license](../sdk/LICENSE) covers the following parts of the project.

| SDK | Files |
| --- | --- |
| External integrations | [Documentation](../sdk/README.md), scripts in [sdk/](../sdk/), [Sample Light](../sdk/sample-light/), [Sample Mouse](../sdk/sample-mouse/) and [Sample Device](../sdk/sample-device/) |
| RGB effects | [Documentation and examples](../sdk/rgb-effect/) |
| Local API | [Python client, example and tests](../sdk/hub-api/) and [documentation](api.md) |
| ChatMix | [Documentation](chatmix.md), [Python client](../examples/chatmix.py), [client tests](../examples/test_chatmix.py), [protocol](../core/runtime/src/chatmix.rs) and [command-line client](../integrations/steel/engine/src/chatmix_cli.rs) |
| OLED | [Protocol and server](../core/runtime/src/oled_sdk.rs) and [Python client, example, tests and documentation](../sdk/oled/) |
| ChatMix and OLED | [Shared Windows named pipe transport](../core/runtime/src/sdk_pipe.rs) |
| Game RGB | [Python clients, examples, tests and documentation](../sdk/game-rgb/) · [Chroma provider](../sdk/game-rgb/native/) · [LIGHTSYNC provider](../sdk/game-rgb/logitech/) |

The `MPL-2.0 AND MIT` expression in the Cargo manifests for `ngine-core` and `steelngine-engine` reflects the different licenses of individual files. [AudioNGine mixer handling](../integrations/steel/engine/src/chatmix.rs) and [external process handling in the hub](../core/runtime/src/extensions.rs) remain under MPL-2.0. Independent integration authors choose their own licenses. Keep the copyright notice and MIT license text when distributing copies or substantial portions of the SDK code.

## Windows releases

**Settings → About** shows the version number, a repository link and the full text of both licenses. **Open notices** opens the dependency notices file. If the file is missing next to the executable, the app links to the documentation on GitHub.

The installer and portable package include `THIRD-PARTY-NOTICES.txt`, which also contains the project licenses and source location. The [NGineHub repository](https://github.com/matiserv/NGineHub) provides the sources for each official release under the corresponding `vX.Y.Z` tag. If you distribute a modified build, make the source of the MPL-2.0 files available to recipients, including your changes, and tell them where to get it.

Run this command from the repository root in PowerShell with Cargo and Python 3.11 or newer on `PATH`.

```powershell
.\scripts\notices.ps1 -Out (Join-Path $PWD 'target\THIRD-PARTY-NOTICES.txt')
```

Include the generated file in the release. The script reads `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc` and the source files identified by Cargo. It covers the whole workspace, including tool and test dependencies, so the list can be longer than the set of libraries in the executable. Identical texts share a number. An unknown license, missing text without a documented exception, or a model change stops generation.

## Release contents

The Windows notices include the complete MIT notice from Project Nayuki's `qrcodegen` 1.8.0. This crate embeds the notice at the top of `src/lib.rs`. The [generator](../scripts/notices.py) checks the reviewed text before compiling the release. Review the header again when updating the crate.

| Component | Source and terms |
|---|---|
| Rust and libraries | The [standard library](https://rustc-dev-guide.rust-lang.org/licenses.html) generally uses MIT or Apache-2.0. Package information comes from manifests and license files. For `regex-syntax`, the notices also include the Unicode table license. |
| Frame measurements | Windows packages include the [standalone PresentMon 2.6.1 x64 console](../scripts/presentmon.py), `PresentMon-LICENSE.txt` and `PresentMon-THIRD_PARTY.txt`. The installer does not install a PresentMon service. |
| Voice filter | [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet/blob/7b14b895fe7fc42cab72b4a4c1e49c982bd6404b/README.md#license) provides code and weights under MIT or Apache-2.0. The script checks the revision, the active `default-model-ll` variant and the SHA-256 digest of `DeepFilterNet3_ll_onnx.tar.gz`. |
| OLED displays | Nine bitmap font variants come from [X.Org via embedded-graphics](https://github.com/embedded-graphics/embedded-graphics/tree/master/fonts/src). The script reads the public domain declarations in the BDF headers. NGineHub reads Segoe UI, Bahnschrift, Consolas and Impact from the user's computer under [Microsoft's font guidelines](https://learn.microsoft.com/en-us/typography/fonts/font-faq). Packages omit system font files. |
| Device data and imports | SteelSeries mouse descriptions come from [rivalcfg under WTFPL v2](https://github.com/flozz/rivalcfg/blob/master/LICENSE). The Genesis Thor 303 key table comes from [Genesis-Thor-303-TKL-Linux under MIT](../integrations/genesis/data/thor303-LICENSE.txt). Some Razer product numbers, names and capabilities come from [UnSynapsed under MIT](../integrations/razer/data/unsynapsed-LICENSE.txt). The rules for reading USB recordings were adapted from [PeriHub under MIT](../core/runtime/src/usb_record/perihub-LICENSE.txt). The SteelSeries magnetic switch tables come from [steelmc under MIT](../integrations/steel/core/data/switches-LICENSE.txt). The [SQLite](https://sqlite.org/copyright.html) code bundled with `libsqlite3-sys` is in the public domain. |
| Wooting One and Two | LED addresses and PWM values adapted from [wooting-rgb-sdk.c](https://github.com/WootingKb/wooting-rgb-sdk/blob/main/src/wooting-rgb-sdk.c). Copyright 2018 Wooting Technologies B.V. MPL-2.0. See the [implementation](../integrations/wooting/src/protocol/v1.rs) and generated package notices. |

## Hardware protocol references

The following projects document hardware behavior and compatibility. NGineHub implements the native report handling in Rust. Bundled OpenRGB and imported data have separate notices above. The reference links do not grant permission to import source code or tables.

- GPL-2.0 family includes [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), [OpenRazer's mouse driver](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c) and [Thor 230 measurements](https://github.com/tparzonka/thor230-rgb).
- GPL-3.0 family includes [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub), [LinkMystic](https://github.com/woo-jobradovic/linkmystic), [HeadsetControl](https://github.com/Sapd/HeadsetControl), [G-Helper](https://github.com/seerge/g-helper), [EasyRazer](https://github.com/janeblower/easyrazer) and [Wireless Device Battery Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor). [HaloBattery](https://github.com/HeyOkay/HaloBattery#license) reports GPL-3.0-only from v2 with an additional permission.
- AGPL-3.0 references include [OpenSynapse](https://github.com/A1mAssist/OpenSynapse) and OpenMouse [mouse](https://github.com/OpenMouse-Project/mouse-protocol) and [keyboard](https://github.com/OpenMouse-Project/keyboard-protocol) protocol notes.
- MIT references include [BatteryTray](https://github.com/qu1ncky/BatteryTray), copyright 2026 qu1ncky, and [Battery Hub](https://github.com/battery-hub/battery-hub), copyright 2026 Battery Hub contributors. They document battery reports of [headsets, keyboards, mice](review-aim.md#battery-only-devices) and [game controllers](review-pads.md#other-brands). NGineHub contains no code from either project.
- MIT references for [game controllers](review-pads.md#sources) include [dualshock-tools](https://github.com/dualshock-tools/dualshock-tools.github.io), copyright 2024 the_al, [dualsense-tester](https://github.com/daidr/dualsense-tester), copyright 2023 daidr, [jc_toolkit](https://github.com/CTCaer/jc_toolkit), [8bitdo-ultimate2-linux](https://github.com/MiguelSanzBr/8bitdo-ultimate2-linux) and [gamesir-cyclone2-linux](https://github.com/MiguelSanzBr/gamesir-cyclone2-linux), copyright 2026 Miguel Sanz, [Deadband](https://github.com/broroeror/deadband), copyright 2026 broroeror, [OpenVader](https://github.com/FilipVajgand/openvader), copyright 2026 OpenVader contributors, [openflydigi](https://github.com/mkaliaha/openflydigi) with CC0-1.0 documentation, and [trigger effect notes](https://gist.github.com/Nielk1/6d54cc2c00d2201ccb8c2720ad7538db) by Nielk1. [SDL](https://github.com/libsdl-org/SDL) uses the zlib license. NGineHub contains no code from these projects.
- [SignalRGB plugins](https://gitlab.com/signalrgb/signal-plugins) help identify model-specific endpoints and addresses. Redistribution terms for the individual referenced plugins were not verified. These plugins are not packaged with NGineHub.

## Exceptions and limitations

- The AccessKit, `embedded-graphics-core`, `lyon_geom`, `lyon_path`, `profiling`, `profiling-procmacros`, `svg_fmt`, `asn1-rs-impl`, `rtc-crypto`, `rtc-dtls` and `rtc-shared` archives omit license texts. We choose Apache-2.0 from the two available options. Standard Apache-2.0 and MIT texts come from the locked version of `anyhow`.
- The Linux notices list the dependencies of the `nginehub` package only. Their own exceptions are documented in [notices.py](../scripts/notices.py).
- For `taffy 0.16.1`, we supply the MIT header from the [Taffy repository](https://github.com/DioxusLabs/taffy/blob/main/LICENSE). [seahash 4.1.0](https://docs.rs/crate/seahash/4.1.0/source/Cargo.toml) lists MIT and the authors in its manifest. The package has no separate copyright notice, so we list the authors from the manifest alongside the MIT text.
- Verification covers Cargo declarations and the assets described above. Review new third-party files and changes to native code licenses before release. Hiding a GUI feature leaves its binary dependencies in place.
- The Windows and Linux packages include an unmodified [OpenRGB 1.1 release](https://openrgb.org/releases.html) as a separate program. See `OpenRGB-LICENSE.txt` and `OpenRGB-source.tar.gz` in the release directory for the upstream license and sources. [OpenRGB integration and version pin](rgb.md)
- VB-CABLE, NVIDIA Audio Effects SDK and its models, and vendor utilities ship separately. On Windows, NGineHub requests permission for the optional PawnIO download.
