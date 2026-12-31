# ARGB outputs

Choose **Settings → RGB zones and outputs** and identify the physical unit, then the connector. The profile belongs to that instance and output. Two units with the same model name can use different geometry. If the OS assigns a new identity, check the layout again.

- Set the physical length to the address count of the complete chain where the controller supports manual length. Use the detected count for fixed or self-measuring hardware. **Port defaults** under **Options** returns the port to its discovered or driver default geometry. When hardware cannot count LEDs and the default is zero, enter a length before starting lighting.
- Record strip, fan, AIO or custom type, number of devices and wiring. For a chain, add consecutive addresses. For a splitter that sends the same data to all branches, use the longest branch. Branches show the same pattern and cannot be individually addressed. Device count describes the installation. It never multiplies a manually entered address count.
- Use the active count to light a prefix of the physical range. The rest is sent as black. Zero active LEDs darkens the range. Reversing direction affects only that prefix. An adjacent port keeps its offset. Apply the RGB channel order appropriate to each port, including GRB or BRG.
- Run the LED test for four seconds. Every active LED lights up dim white, the first one red and the last one green before any channel correction. An LED that stays dark is outside the saved range or not reached by the chain. At one LED only the first marker fits. The test only reaches an available active driver.
- The hub stores port settings in `argb-outputs.json`. Channel order and the [private OpenRGB resize transaction](rgb.md#digital-led-lengths) use their respective existing settings. OpenRGB changes require its managed session. A fixed array retains its physical length even with a shorter effect.

## Physical limits

| Device path | Behavior |
| --- | --- |
| [Corsair controllers](corsair-nodes.md) | Node CORE has one sequential chain across six sockets. Node PRO and Commander PRO expose two channels. Shared budgets and model-specific steps are validated before sending. |
| [iCUE LINK](corsair-link.md) | The hub reports a module layout. Active ranges fit verified slots. An unknown adapter cannot safely accept an arbitrary physical size. |
| [Mystic Light 761](msi-761.md) | Four explicitly sized ports with up to 240 addresses each |
| E1.31 | Edit LED count under [network lights](review-network.md). Active masks keep the same universe allocation. |
| Cooler Master ARGB Gen 2 A1 and V2, Mini | On a verified Gen1 header the minimum is 6 and the maximum is 60. A1 and V2 expose three connectors, Mini one. Gen2 uses the reported geometry. |
| Dedicated OpenRGB integrations | Only supported controller families expose length changes. Controller identity, the reported limits and zone shape determine whether a port can be resized. |
| [rgbNgine](rgb.md#rgbngine) | Uses the reported LED counts. The generic integration leaves the physical length unchanged. |
| Network, LampArray and integration outputs | Protocol-specific lengths or detected geometry take precedence. Logical zones without a physical LED map cannot expose independent pixels. |

For shared ownership and fallbacks see [lighting drivers](rgb-ownership.md). The [Cooler Master reference](https://gitlab.com/CalcProgrammer1/OpenRGB/-/tree/release_1.1/Controllers/CoolerMasterController/CMARGBGen2A1Controller) and the integration notes describe protocol capabilities. The new port tests use simulated arrays.
