# NGineHub guides

[Project overview](../README.md) · [Wiki](https://github.com/matiserv/NGineHub/wiki) · [Report a problem](https://github.com/matiserv/NGineHub/issues/new/choose)

Most pages are in English. Pages marked PL are in Polish.

## Use the app

| Topic | Guide |
| --- | --- |
| Devices | [Find a device, read the drawing and recover a setting](device-panels.md) |
| RGB Studio | [Arrange a desk, preview an effect and set up groups](rgb.md#rgb-studio) |
| Lighting | [OpenRGB, drivers, images and troubleshooting](rgb.md) · [ARGB outputs](argb-outputs.md) · [Which driver controls a device](rgb-ownership.md) · [Write your own effect](../sdk/rgb-effect/README.md) |
| Games | [Record and edit clips](../README.md#momentsngine-game-clips) · [Overlay, FPS and memory](../README.md#in-game-overlay-and-monitoring) · [Game SDK compatibility](../sdk/game-rgb/README.md#existing-games) |
| Android | [Pair a phone](v0.5.0.md#manage-the-hub-from-android) · [NgineApp controls, permissions and protocol (PL)](ngineapp.md) |
| Screens | [Set up a display and check model limits](screen-devices.md) · [Widgets, media and sensors](screen-renderer.md) · [SteelSeries OLED](screen-oled.md) |
| Audio | [ChatMix input devices](chatmix-inputs.md) · [ChatMix from a script](chatmix.md) · [Volume recovery and removal](audio-restore.md) |
| Razer | [Profiles, buttons and macros](razer-profiles.md) · [Onboard settings](razer-settings.md) |
| Keyboards | [Magnetic switches, layers and stock firmware](keyboard-controls.md) · [Wooting DKS and SOCD](review-wooting.md#dks-and-socd) · [Apex Pro TKL (PL)](steel-keys.md) |
| Windows input profiles | [Analogue Xbox axes and XInput](keyboard-controls.md#analogue-xbox-axes-on-windows) · [Mouse gestures and layers](razer-profiles.md#mouse-gestures-and-dpi-shift) · [DPI Shift](dpi-shift.md) |
| App | [Updates on Windows](updates.md) · [Problem reports and privacy](diagnostics.md) · [Linux](linux.md) |

## Check your hardware

Start with the [catalogue of all models](../checked.md). It is generated from the code and shows what was tested, what should work and what is only detected.

See the [device illustration review](artwork-review/README.md) for reference images and model differences. The [illustration index](device-artwork.csv) identifies the picture and layout for each model and device type. The [USB review](usb-117.csv) lists the evidence available for 117 names. See [what the offline tests cover](v0.4.4.md#what-the-usb-tests-cover) before relying on a particular setting.

| Brand | Overview | More detail |
| --- | --- | --- |
| SteelSeries | [SteelNGine](review-steel.md) | [Installation and features](../integrations/steel/README.md) |
| HyperX | [HyperNGine](review-hyper.md) | [Installation and features](../integrations/hyper/README.md) |
| Logitech G | [LogiNGine](review-life.md) | [Older USB devices and ASTRO](logitech-coverage.md) · [Installation and features](../integrations/life/README.md) |
| Razer | [RazeNGine](review-razer.md) | [Coverage by USB ID](razer-coverage.md) |
| GIGABYTE / AORUS | [GigaNGine](review-gigabyte.md) | |
| Gainward / Palit | [GainNGine](review-gainward.md) | |
| ASUS / ROG / TUF Gaming | [AsuNGine](review-asus.md) | |
| Corsair | [CorsNGine](review-corsair.md) | [Additional peripherals](corsair-coverage.md) · [Lighting nodes](corsair-nodes.md) · [iCUE LINK](corsair-link.md) |
| Genesis | [GeneNGine](review-genesis.md) | |
| Dark Project | [DarkNGine](review-dark.md) | [Lighting](dark-project.md) |
| Nubi / AJAZZ | [NubiNGine](review-nubi.md) | [AJAZZ limits](v0.4.3.md#ajazz) |
| MSI | [MystNGine](review-msi.md) | [Mystic Light 761](msi-761.md), [VERSA PRO WIRELESS](protocols/msi-versa.md) |
| Cooler Master | [CoolNGine](review-coolermaster.md) | |
| ROCCAT / Turtle Beach | [RocNGine](review-roccat.md) | [Additional models](roccat-coverage.md) |
| Wooting | [WootNGine](review-wooting.md) | [Keyboard controls](keyboard-controls.md#wootngine) |
| QMK / VIA / Vial and others | [QmkNGine](review-via.md) | [Keyboard coverage](keyboard-coverage.md) |
| Endorfy / SPC Gear | [EndoNGine](review-endorfy.md) | |
| Mice from Lamzu, Pulsar and other brands, battery of Audeze, JBL, Jabra, CHERRY and other devices | [AimNGine](review-aim.md) | [Coverage by model (PL)](aim-coverage.md) |
| Game controllers | [PadNGine](review-pads.md) | |
| Additional OpenRGB devices | [rgbNgine](rgb.md#rgbngine) | [Driver selection](rgb-ownership.md) |
| Smart lights | [LumiNGine](review-network.md) | |

## Build something

| Goal | Guide |
| --- | --- |
| Read devices and control lighting from another program | [Local API](api.md) · [Session SDK](../sdk/hub-api/README.md) |
| Add a device without changing NGineHub | [Integration SDK](../sdk/README.md) |
| Inspect the virtual Xbox controller | [NGinePad protocol](nginepad-protocol.md) · [Driver build, signing and test requirements](../drivers/nginepad/DEPLOY.md) |
| Draw on a SteelSeries OLED or send game data | [OLED SDK](../sdk/oled/README.md) · [Game RGB SDK](../sdk/game-rgb/README.md) |
| Add a brand to NGineHub | [Integration contract](integrations.md) · [UI architecture (PL)](ui-architecture.md) · [Contributing](../CONTRIBUTING.md) |
| Look up a device protocol | [Compx](protocols/compx.md) · [Glorious](protocols/glorious.md) · [Philips Hue](protocols/hue.md) · [Pulsar Sonix](protocols/pulsar-sonix.md) · [QMK](protocols/qmk.md) · [SONiX](protocols/sonix.md) · [Logitech](../integrations/life/URZADZENIA.md) |
| Check licenses | [License scope and distribution notes](licenses.md) |

## Releases and reviews

- Changes in [0.5.1](v0.5.1.md), [0.5.0](v0.5.0.md), [0.4.6](v0.4.6.md), [0.4.5](v0.4.5.md), [0.4.4](v0.4.4.md), [0.4.3](v0.4.3.md) and [0.4.2](v0.4.2.md), with [release notes](releases/)
- Reviews made for 0.4.2 and 0.4.3. They describe the state on the day they were written: [hardware](audit-hardware.md), [additional USB devices](coverage-extra.md), [screens and SDK](audit-screen-sdk.md), [audio and installer (PL)](audit-audio-install.md), [readings, privacy and lighting (PL)](audit-rgb-probe.md), interface [one](ui-review-independent.md), [two](ui-review-final.md) and [three](ui-ux-review.md) (PL)
