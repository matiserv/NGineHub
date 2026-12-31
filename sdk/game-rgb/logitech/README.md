# NGineHub LIGHTSYNC for Windows

Games with a built-in LGS pipe client connect directly to [NGineHub](../README.md#existing-games). Other games ship a Logitech LED SDK wrapper that looks up a lighting provider in Windows. Both the installed and portable editions of NGineHub for x64 Windows include the provider for 32-bit and 64-bit games.

## Running without G HUB

1. Close the games. In RGB Studio, enable shared RGB and select **Image and game → Game**.
2. Set **Game source** to **Automatic** or **LIGHTSYNC (LGS)**. Choose **Game lighting** as the view. To test Logitech lighting in a game that supports multiple SDKs, select **LIGHTSYNC (LGS)** explicitly.
3. If the game needs a Windows LED SDK provider, turn on **LIGHTSYNC without G HUB** below **Game source**. Confirm the Windows User Account Control prompt. This registers NGine for all users of the computer, across all profiles and groups.
4. Start the game with its Logitech lighting support enabled. Leave the game files in place. Some games check for a receiver only at startup.

You can keep G HUB installed. Before registering its own provider, NGine saves the standard G HUB LED SDK entries separately for 32-bit and 64-bit games. An unrecognized provider for either architecture blocks activation for both.

To switch back, close the games, turn off the same switch and confirm the Windows prompt. For each architecture still pointing to NGine, the hub restores the saved G HUB entry or removes its own entry if there was no previous provider. If another program changed the registration in the meantime, NGine leaves that change in place. If the hub reports an older NGine provider, turn the switch off and back on to update it.

Only one listener can use the LGS session pipe. If G HUB already has it open, exit G HUB before starting shared RGB, then restart the game. NGine does not stop other applications or change game files.

## Compatibility

The provider implements the Windows C calling convention and the 32 export names in the [Logitech LED SDK 9.00](https://www.logitechg.com/en-us/programs/developer-alliance) header. It uses a local named pipe with a per-process client. Lighting functions support RGB percentages, target masks, 21 × 6 BGRA, per-key updates by KeyName, HID, scan or Quartz code, exclusions, saves, restores, flash and pulse. The configuration functions return false and leave the caller's defaults intact. The SDK's configuration panel and keys outside the standard matrix such as G1–G9 and logos have no NGine equivalent here.

The NGine receiver combines key and zone updates and sends one picture to the renderer. It can show different colors on the keyboard, mouse, mat, headset and speakers simultaneously. Keys use HID identity when available. Hardware without a matching zone uses the primary picture. A disconnected client releases its picture. Colors do not create an action or an automatic clip.

This covers applications using the standard provider lookup or LGS protocol. Games that require a running vendor application, a specific signed vendor binary or a different API need separate compatibility testing. No Logitech libraries are redistributed.

## Developer verification

From the repository root with MSVC Desktop C++, the Windows SDK and Rust installed, run the following in PowerShell with the LGS endpoint free.

```powershell
.\sdk\game-rgb\logitech\build.ps1 -Tests
cargo test --locked -p ngine-core --lib lightsync_sdk_process_roundtrip -- --ignored --nocapture
```

For the additional stock-wrapper check, set `NGINE_LOGITECH_SDK_DIR` to the absolute path of the official SDK's `LED\Lib\LogitechLedEnginesWrapper` directory before running the test. The directory must contain the original `x86` and `x64` subdirectories. The test process uses its own temporary registry view. It checks the provider loaded by the original wrapper, validates independent keyboard and mouse colors through the Rust listener, router and shared memory, and checks disconnect. It leaves the system-wide provider setting unchanged.

The NGine C++ provider and test client use the [MIT license](../LICENSE). The Rust receiver and Windows packaging use the project's MPL-2.0 license.
