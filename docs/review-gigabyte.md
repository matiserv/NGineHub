# GigaNGine for GIGABYTE and AORUS

## Integration scope

GigaNGine displays the motherboard model and graphics adapter names from the GIGABYTE subsystem. Readings come from Windows and operate without an RGB server. GigaNGine and GainNGine use the shared [SDK client](../core/runtime/src/openrgb.rs) and separate OpenRGB sessions.

Lights [connect automatically](rgb.md) upon hardware detection. The hub verifies the bundled OpenRGB 1.1 files and checks the owner of the private connection. Close any other OpenRGB instance first. The app also checks the server's mode and response, but it does not read the physical state of the LEDs. Effect frames are not written to the device's onboard memory. In our own session, we can only save the built-in effect.

Listing a card or board name does not mean the lighting is available. Installing the optional PawnIO requires user consent and UAC. GigaNGine does not directly control SMBus, change BIOS, voltages, clocks, or fans.

## Tested on hardware

A user runs NGineHub on Windows with a **B550 AORUS ELITE V2** motherboard and a **GIGABYTE GeForce RTX 3060 Ti** graphics card. Both appear in the hub under their own names and open in GigaNGine. Other boards and cards follow the same path but still need a hardware test. If yours behaves differently, [send a report](diagnostics.md).

## RGB Fusion 2 graphics cards

OpenRGB 1.1 uses [five fixed slots](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/release_1.1/Controllers/GigabyteRGBFusion2GPUController/RGBController_GigabyteRGBFusion2GPU.h) and [numbers the zones](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/release_1.1/Controllers/GigabyteRGBFusion2GPUController/RGBController_GigabyteRGBFusion2GPU.cpp) for the GPU driver. A board can have fewer physical lights.

A user reported that only channel 5 lights the GIGABYTE logo on an RTX 3060 Ti with PCI ID `10DE:2489` and subsystem `405E1458`. NGineHub uses that preset only with the matching PCI IDs, one matching GPU controller, an unambiguous adapter and five generic single-LED slots. Other models keep their outputs enabled. This mapping was tested with simulated controller data and needs confirmation on hardware.

Use **Settings → RGB zones and outputs** to override the preset or restore the defaults. Hidden outputs keep their original positions in the frame and receive black during NGineHub effects, including Shared RGB. These switches do not alter firmware, stored colors or hardware effects.

## Built-in effects and onboard storage

Every controller has the same settings panel as other integrations: effect, brightness, speed, direction, and colors. The OpenRGB driver for the specific device provides the list and ranges. When you apply a change, the hub updates the effect, reads it back from the server and compares the values. Details are in the [lighting description](rgb.md).

| Device | What is saved in memory |
|---|---|
| RGB Fusion 2 USB Boards | Every effect except LED colors. Both hardware and firmware must support persistent storage |
| RGB Fusion and RGB Fusion 2 Cards | Every effect for which the OpenRGB driver provides a manual save. The color cycle is an exception for RGB Fusion 2 |
| ATC800 cooler, C300 GLASS Case, 15BKF and 17X Laptops | OpenRGB provides an automatic save. The hub cannot confirm it, so it describes the change as temporary |
| SMBus and SuperIO Boards, RAM, WATERFORCE X II, M2 Mouse, K9 Optical Keyboard | Nothing. There is no known save command |

Saves are visible in the panel as **Save to device**. With an active effect that the hub has not saved in the current session, the panel warns that it does not know if the device remembers it. Confirmation comes from the OpenRGB server, because the controllers do not return the saved effect.

## Additional models

- Via OpenRGB: [ATC800](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusCPUCoolerController) and [WATERFORCE X II 360](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteCastor3Controller) cooling, C300 GLASS case, M2 mouse, and keyboards and light strips on [AORUS 15BKF and 17X laptops](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusLaptopController). Coolers and the case are in the menu among light strips and accessories. The scanner recognizes them by USB IDs `1044:7A42`, `0414:7A5E`, and `1044:7A30`, so their lights connect automatically even without a GIGABYTE board and card.
- Without OpenRGB: **AORUS K9 Optical** keyboard (`1044:7A35`). The [protocol description](https://github.com/Igoryok95/signalrgb-aorus-k9/blob/main/docs/protocol.md) was created from USB recordings. The hub only sends recorded commands: solid color, breathing, rainbow wave, circles, and flash upon pressing. The second speed is known only for the wave. The keyboard confirms the command number but does not provide the current effect.
- M2 mouse provides color and a zero color limit in OpenRGB 1.1. The server rejects such effects, so they are not on the list.
- The `Gigabyte RGB` SuperIO detector only supports **X570 UD** and **Z390 DESIGNARE-CF** boards, but [sends commands to the chip](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteSuperIORGBController) before checking the model. The hub enables it only on these two boards.
- The first generation WATERFORCE X (`1044:7A4D`) is omitted. Public descriptions are incomplete and vary in color order.

## B550 GAMING X V2

On a tested computer, the RGB Fusion 2 controller operates via HID USB `048D:5702`. It has the usage page `FF89` and usage `00CC`, according to the [OpenRGB detector](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBControllerDetect.cpp#L18-49). PawnIO is not needed for this path. The USB HID label in the panel comes from the current PnP list.

The previous OpenRGB 1.0rc2 profile contained 14 LEDs on the `D_LED2 Top` output. The [OpenRGB 1.1 layout](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteFusion2USB_Devices.cpp) assigns this board layout 24, with shorter names and a changed order. The [RGB Fusion 2 USB driver](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/RGBController_GigabyteRGBFusion2USB.cpp#L1298-1313) skips zero-length outputs. Previously, the private session started with empty outputs.

[The zones module](../core/runtime/src/openrgb/zones.rs) moves the size of `D_LED2 Top` to `D_LED2` after checking the model and HID path. The number 14 belongs to this particular setup. Other systems may have a different LED count or an unused header.

## Digital LED on B550 AORUS ELITE V2 and other boards

[OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteFusion2USB_Devices.cpp) gives the B550 AORUS ELITE V2 two variable outputs, `D_LED1` and `D_LED2`, alongside five fixed zones. Both outputs appear on the board page even when their lengths are unknown. An empty output contributes zero pixels to the SDK frame.

When the hub starts a private Gigabyte session, it requests a Gen2 scan on eligible USB controllers. [The driver](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBController.cpp) checks the controller and firmware capabilities and reads the strip report. A successful [Gen2 scan](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/RGBController_GigabyteRGBFusion2USB.cpp) produces a segmented zone with a fixed LED count. Support depends on both the controller and the connected lights. This path was tested with simulated SDK responses.

If the driver cannot obtain a count, follow the [Digital LED instructions](rgb.md#digital-led-lengths). The hub keeps each configured count separately by physical connector, even if the SDK changes the order of the connectors. It never uses the maximum LED count as the installed length.

## Sources and limitations

- The manufacturer describes [RGB Fusion 2.0](https://www.gigabyte.com/microsite/512/rgb2.html), [device list](https://www.gigabyte.com/microsite/512/support.html), and [Control Center](https://www.gigabyte.com/us/Consumer/Software/GIGABYTE-Control-Center). It mentions boards X670, B650, and Z790, and RTX 30, RTX 40, and RX 6000. Compatibility with the manufacturer's software does not guarantee compatibility with OpenRGB.
- [RGB Fusion SDK](https://www.gigabyte.com/us/mb/rgb/sdk) describes controlling motherboard lighting. The public page does not clarify library redistribution terms or confirm support for every device in GIGABYTE Control Center. The NGineHub package does not include these libraries or OpenRGB copies. Our client uses the [OpenRGB 1.1 network protocol](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Documentation/OpenRGBSDK.md).
- Device reading uses the `BaseBoardManufacturer` and `BaseBoardProduct` fields in the Windows registry. For graphics cards, we check [DXGI_ADAPTER_DESC1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1) and the [PCI subsystem manufacturer identifier](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/identifiers-for-pci-devices) [1458](https://devicehunt.com/view/type/pci/vendor/1458). The DXGI description may only contain the graphics chip model.
- Selecting an RGB device requires the brand GIGABYTE or AORUS in the manufacturer field. If the field is empty or marked ITE, the brand must appear in the controller name. The ITE chipset itself, bus name, or an addendum about RGB Fusion compatibility is not sufficient.

## Verification without hardware

Tests use a mock server on free loopback ports. They check version negotiation, device selection, list changes, duplicates, mode selection, color comparison with the server buffer, several frames on one connection, truncated reports, invalid headers, and limit overruns. Additional cases include delayed detection, process identity mismatch, and LED count migration from older formats. The client limits a single operation to 2 seconds, response to 1 MiB, total response in an operation to 4 MiB, controller count to 64, and LED count per controller to 8192.

Before sending, the client re-fetches the device description and compares the name, manufacturer, location, type, and LED count. Two identical descriptions block the write. The index in the SDK may change right after the last read, so do not perform device rediscovery when changing colors. The read test of the older profile confirmed the LED count. The [tested board and card](#tested-on-hardware) confirm detection and the panel, while each effect and output still needs its own check.
