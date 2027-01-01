# DPI Shift

On Windows, choose a mouse in [Bindings](razer-profiles.md). In **Add action** mode, assign **DPI Shift** to a physical mouse button and set the target sensitivity. Hold the button to use that sensitivity and release it to return to the previous one. The closest supported value or enabled level is used. A second hold on that mouse cannot take ownership while the first one is active. Two mice can have independent holds.

The action changes the sensor on the selected USB device. It leaves Windows pointer speed and onboard profile storage alone. Input handling only queues work. The device worker or the integration engine handles USB communication and restoration.

## Device support

The following paths are implemented and covered by software tests. Physical verification is pending. USB product IDs are hexadecimal.

| Mouse | Conditions and resolution |
| --- | --- |
| SteelSeries Rival 5 (`183C`, `183E`), Rival 3 (`1824`, `184C`), Rival 3 Gen 2 (`1870`) | Wired, one active level applied in this SteelNGine session. |
| SteelSeries Prime (`182A`, `182E`, `1856`), Prime+ (`182C`), Prime Mini (`184D`), Sensei TEN (`1832`, `1834`), Aerox 3 (`1836`), Aerox 5 (`1850`) | Same one-level requirement. The model determines the range and resolution. |
| Logitech G502 HERO (`C08B` in the simulated reports) and other direct USB HID++ mice | LogiNGine must be managing the device in a full session with G HUB closed. The mouse must expose the current resolution and valid choices through HID++ `2201`. If it has onboard profiles, LogiNGine must already control it in host mode and be able to read the current profile. Receiver slots and `2202` sensors with extended settings are excluded. |
| Logitech G400 (`C245`) | 400, 800, 1800 or 3600 DPI. Firmware-locked mode is excluded. |
| Logitech G500s (`C24E`) and G700s (`C07C`) | Direct USB, identifiable profile and equal X/Y. 50 to 8200 DPI in steps of 50. |
| Razer Basilisk 2017 (`0064`), Lancehead Tournament Edition (`0060`), Basilisk V3 35K (`00CB`), Basilisk V4 HyperSpeed receiver (`00EA`) | Supported USB IDs only. 100 to the model limit of 16000, 16000, 35000 or 32000 DPI respectively, in steps of 50. Requires readable live axes and stage table. |
| MSI VERSA PRO WIRELESS (`0DB0:1FC6`) | Selects the nearest existing level with matching X/Y in the current profile. The mouse can have five levels of 100 to 26000 DPI. |
| HyperX Pulsefire FPS Pro (`0951:1729`, `03F0:0693`) and Pulsefire Dart (`03F0:088E`, `03F0:068E`) | HyperNGine must have applied a single level in this session. 200 to 16000 DPI in steps of 50. |
| HyperX Pulsefire Haste 2 (`0B97`), Haste 2 Wireless cable (`0D97`), Haste 2 Mini Wireless (`0BA0`, `0DA0`), Haste 2 Pro (`0ABD`, `0CBD`), Haste 2 S Wireless (`0AB8`, `0BB8`), Saga (`0EBE`) | Same one-level requirement, vendor `03F0`. 200 to 26000 DPI in steps of 50. |
| HyperX Pulsefire Haste 2 Core Wireless (`03F0:0AB5`) and Fuse Wireless (`03F0:0FBD`) | Same one-level requirement. 200 to 12000 DPI in steps of 50. |
| Corsair NIGHTSWORD RGB (`1B5C`) and wired IRONCLAW RGB (`1B5D`) | With several enabled levels, selects the nearest existing level with equal X/Y. With one enabled level, uses the live resolution. The reserved sniper slot stays untouched. |
| Corsair KATAR PRO Wireless (`1B94`) and KATAR PRO V2 / ELITE Wireless (`1BBA`) | Paired and identified device. 200 to 10000 DPI in steps of 50. |
| A4Tech Bloody R36 Ultra (`09DA:FA38`) | Receiver awake, linked X/Y, readable live CPI. 132 to 11264 in steps of 44. |

### SteelSeries setup

Start SteelNGine and apply a single DPI level to the mouse or activate a game profile with a single level. Repeat after reconnecting or restarting the engine. These mice do not report the active stage, so the engine needs a successful transfer of the one-level table on the same connection. A saved configuration alone is insufficient. A manual save restores the base sensitivity before storing any settings. A new game table replaces the previous one. Changes made concurrently by another vendor utility cannot be detected on this protocol.

### HyperX setup

Start HyperNGine and apply a DPI value in the device panel. The [single-level Pulsefire commands](review-hyper.md) provide no sensor readback. The writer needs a successful transfer on this connection before accepting the binding. The Universal command retains the polling rate and targets RAM. The Radio command updates the one active level. A new panel setting takes precedence. Sleep invalidates the baseline until the regular setting is applied again. The Haste 2 Wireless receiver `0F98`, the original Pulsefire Haste Wireless and Saga Pro have different memory protocols and are excluded.

### Razer and MSI protocol limits

Razer requires access to the settings interface with Synapse and external OpenRGB control inactive. A hold uses the live scalar at address zero. On release the driver checks the live stage table, both axes and the available profile number before restoring the original X and Y independently. OpenSnek documents the [USB storage selectors and model-specific readbacks](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md#class-0x04---dpi) and the [Basilisk V4 HyperSpeed receiver tests](https://github.com/gh123man/OpenSnek/blob/main/docs/research/BASILISK_V4_HYPERSPEED_USB.md#verified-commands). Its cable ID `00EB` and shared HyperPolling dongles do not qualify. A normal DPI edit in the device panel still uses the [stored settings protocol](razer-settings.md).

On the [MSI VERSA PRO WIRELESS](protocols/msi-versa.md#commands) the only write during a hold or release is the active level command `00 06`. The driver rechecks the profile, active level and selected X/Y values. A regular settings save first ends any temporary selection. The radio needs time for several queries, especially when waking up. A tap can end before the change is ready.

## Restoration and limitations

Releasing the button, cancelling the binding or closing its client requests restoration. On devices with readback, the worker checks the current sensitivity and available profile information before restoring. A different level, profile or manual DPI change takes precedence. Disconnecting the device invalidates the old hold. A lost USB connection, a power failure or a terminated hardware engine can prevent restoration. Reconnect or apply the desired level again in that case.

The presence of an ordinary DPI slider does not guarantee a reversible command. Drivers that can only save to persistent memory, expose a guessed starting value or lack a safe restore path stay outside this feature.

## Physical checks

1. Compare a known base sensitivity with the held and released values. Check another connected mouse and Windows pointer speed.
2. Release while the device is waking up, then hold again. Check cancellation on profile change and normal application exit.
3. Change the DPI using the mouse or its panel while holding. Check that release preserves the new setting on readback-capable devices.
4. Disconnect during a hold, reconnect and verify that a late release cannot write to the new session.
5. On SteelSeries, also test multiple levels, a one-level game profile and saving an unrelated setting while holding.
6. On Razer, start with different values on each axis. Verify both original values and the unchanged stage table after release. On MSI, save another setting during a hold and verify that the temporary level was not stored. On HyperX, check sleep, wakeup, manual DPI and reporting rate.
