# Gainward and Palit detection, telemetry and lighting

## What the identifier specifies

The `pci.sub_device_id` field has the format `0xssssvvvv`. The last four hexadecimal digits specify the subsystem manufacturer according to [PCI format](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/identifiers-for-pci-devices). Recognized values are [10B0 for Gainward](https://pcisig.com/membership/member-companies?combine=&order=field_vendor_id&page=2&sort=asc) and [1569 for Palit](https://kernel.googlesource.com/pub/scm/utils/pciutils/pciutils.git/%2B/5371aab4803635ddb5d1f53eeade17a598352593/pci.ids). An unrelated NVIDIA card is ignored. The absence of a readable identifier prevents assignment.

The manufacturer displayed based on this field originates from data reported by the card and the driver. A VBIOS from a different card can produce a mismatch with the physical branding. The identifier alone cannot determine fan characteristics, power limits, or LED control methods.

## RTX 5070 Ti with another manufacturer's BIOS

For the NVIDIA board `10DE:2C05` and subsystem `1569:F320`, the panel displays the **Gainward / Palit** group and the **Palit GameRock** BIOS profile. If the card bears a Gainward label, select **Mark as Gainward** in the **Label** tab. The label depends on the PCI address and does not change the driver's operation. The subsystem `1569:F320` also appears in the RTX 5080, so the integration checks both identifiers in the [OpenRGB PCI table 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/pci_ids/pci_ids.h).

[OpenRGB Detector 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/PalitGPUController/PalitGPUControllerDetect.cpp) searches for this variant under the name `Palit GeForce RTX 5070 Ti GameRock`. It uses the [NVIDIA Windows interface](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/i2c_smbus/Windows/i2c_smbus_nvapi.cpp) and additionally checks the controller response. Therefore, functional telemetry and matching PCI IDs do not guarantee lighting control. Effects appear on the card page only when the server reports its controller.

## Available interfaces

| Interface | Scope and decision |
|---|---|
| [NVIDIA System Management Interface](https://docs.nvidia.com/deploy/nvidia-smi/index.html) | A single query to the system's `nvidia-smi.exe` returns the name, identifiers, and PCI address, card and memory temperature, load, fan duty cycle as a percentage, power draw and limit, clocks, clock throttling reasons, and memory usage. If an older driver does not support some columns, the hub repeats a shorter query. Unavailable measurements are optional. The app does not provide a copy of the NVIDIA tool. |
| [Windows DXGI](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1) | If the tool is not available in System32 or does not return a matching card, Windows may provide its name and PCI identifiers. In this case, there are no measurements or label assignment because DXGI does not provide a bus address allowing differentiation between two identical cards. |
| [NVML](https://docs.nvidia.com/deploy/nvml-api/latest/api/group__nvmlDeviceQueries.html) | A candidate for more frequent measurements. NVIDIA recommends a library for stable API across driver releases. The current implementation limits the separate process to on-demand reading. |
| [EXPERTool](https://www.gainward.com/main/download.php?lang=en) | Official manufacturer tool. We did not find a documented SDK for universal lighting control by third-party applications in the public offering. The integration does not bundle EXPERTool or its drivers. |
| [ARGB SYNC](https://www.gainward.com/main/argbsync/index.php) | For selected manufacturer models, it describes synchronization with the motherboard or ARGB controller after activation in EXPERTool. This is a separate hardware path. Telemetry availability does not confirm ARGB support. |
| [OpenRGB](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/PalitGPUController/PalitGPUControllerDetect.cpp) | Version 1.1 supports, among others, Gainward RTX 3070 Phantom and RTX 3080 Phoenix. RTX 5070 Ti with the original Gainward Phoenix or Phoenix-S profile appears in later versions of the project source. [Lights connect automatically](rgb.md) after card detection. |

[OpenRGB Palit Driver v2](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/PalitGPUController/RGBController_PalitGPUv2.cpp) reports the shared manufacturer field also for Gainward and PNY variants. Therefore, the filter requires GPU type, at least one LED, and a name starting with the brand Gainward or Palit. The driver reports two Palit cards exactly as `NVIDIA GeForce RTX 2060 SUPER` and `NVIDIA GeForce RTX 2080 SUPER`. The filter accepts exactly these names and only from the manufacturer Palit. PNY and controllers with ambiguous names are ignored. Telemetry and controller lists are generated independently. The app does not send raw commands to SMBus, does not modify VBIOS, and does not set clocks.

## When your own OpenRGB server is running

On a tested computer, OpenRGB runs as a Windows service and reports the B550 board and SteelSeries keyboard, but not the Palit card. In this setup, the existing server controls the board, and the card gets [a dedicated server](rgb.md#your-openrgb-server) with only Palit and Gainward detectors. The list comes from reading without changing settings. This division has not yet been tested on hardware.

## Built-in effects

The panel allows selecting the card effect, its brightness, speed, direction, and colors. The list is provided by [Palit driver in OpenRGB](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/PalitGPUController). Palit and Gainward controllers **do not have a known write command**. The effect disappears after power is turned off, and the panel describes it as temporary, showing **Apply** instead of writing.

The hub now also includes detectors for Palit GTX 1060–1080 Ti, Gainward GTX 1080, and 1080 Ti Phoenix, both cards reported under the name NVIDIA and `Nvidia NvAPI Illumination`. For the GTX 10xx series, only the LED colors are available. The last detector [uses the NVIDIA interface](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/NVIDIAIlluminationController) and also finds cards from other brands, which the filter rejects. It does not provide the card address, so two identical cards block the write.

## Test coverage

We tested the actual format of the read response in Windows, including fractional temperature. The parser tests use local sample data, including the simultaneous presence of both brands and another GPU, unavailable measurements, corrupted lines, and controller filtering. We did not perform a physical color change test. The fan signal is a percentage, with no RPM reading.
