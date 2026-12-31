# NGine Chroma native provider

`ngine_chroma.dll` is an optional C ABI provider for a Windows client that **already supports choosing its RGB provider**. Select the library by its full path using that client's own provider setting. A client fixed to another vendor's service, library name or signature cannot select this provider. The project does not install a service or change the client's files.

Enable **Game → Game lighting** with Chroma input in [NGineHub](../README.md). From the repository root, build the architecture of the calling process with `cargo build -p ngine-chroma --release --locked`. The usual Windows output is `target/release/ngine_chroma.dll`. The [MIT license](../LICENSE) applies to this SDK.

## Calling convention

The exported names use the C calling convention (`__cdecl` on x86). Results and effect selectors are signed 32-bit integers. A Windows GUID occupies 16 bytes with 4-byte alignment.

1. Call `Init()` once or use `InitSDK(APPINFOTYPE*)` with the Unicode layout and a terminated UTF-16 title. Only the title is read. The legacy call uses the executable's file name. Registration sends at most 64 characters and 128 UTF-8 bytes.
2. Call a creation function with the selector, a pointer to the corresponding parameter block and an optional writable GUID pointer. Use a null output for immediate display. A supplied output stores the effect locally and returns its ID.
3. Pass the GUID **by value** to `SetEffect` to display a saved effect or to `DeleteEffect` to release it. Each loaded provider keeps up to 1,024 effects.
4. Stop issuing calls and call `UnInit()` before unloading the library. It discards every local ID even if the server is already gone. Avoid calling the provider from a DLL entry point.

The caller owns the buffers. They must be correctly sized, initialized, aligned and accessible throughout the call. Keep the output separate from the input. The provider checks page access on Windows and copies the input before returning. Page checks cannot verify object bounds or protect against concurrent deallocation.

## Supported effects

Selector `0` clears the surface and accepts a null parameter. A solid color is one `0x00BBGGRR` DWORD. Custom colors use contiguous row-major DWORDs. Keyboard key overrides use bit 24 to mark an active key.

| Export | Solid selector | Custom selector and input |
| --- | --- | --- |
| `CreateKeyboardEffect` | 4 | 2 for 6 × 22, 8 for 6 × 22 plus 6 × 22 key overrides, 9 for 8 × 24 plus 6 × 22 key overrides |
| `CreateMouseEffect` | 9, or 6 with an extra leading LED selector of `0xffff` | 8 for 9 × 7 |
| `CreateMousepadEffect` | 4 | 2 for 15 LEDs, 6 for 20 LEDs |
| `CreateKeypadEffect` | 5 | 2 for 4 × 5 |
| `CreateHeadsetEffect` | 1 | 4 for 5 LEDs |
| `CreateChromaLinkEffect` | 2 | 1 for 5 LEDs |
| `CreateEffect` with the desktop GUID by value first | 6 | 7 for the 19 × 37 desktop array |

Use the Desktop parameter layouts for the last row. Other device GUIDs return 4319. Device discovery, notification registration and unsupported effects return 50. Common results include 0 for success, 87 for invalid input, 1062 for an unavailable receiver, 1168 for an unknown effect, 1247 for repeated initialization and 5023 when uninitialized.

## Local transport and tests

The provider checks the NGineHub implementation marker at `http://127.0.0.1:54235/razer/chromasdk` before registering. This marker helps detect the wrong service and provides no authentication. Only the numeric session ID from registration is used. Redirects and server-provided destinations are ignored. Calls are synchronous. Each HTTP exchange has a 350 ms budget and an 8 KiB response limit.

An idle session expires after 15 seconds. The next display call renews it. To keep a static color active, send it again before expiry. The DLL starts no background thread.

Run `cargo test -p ngine-chroma --lib --locked` for the ABI and loopback tests. They use ephemeral ports. For a separate local test receiver, set `NGINE_CHROMA_PORT` in the client's environment before initialization. Only a decimal port in 1–65535 is accepted. The address stays on IPv4 loopback.

## Public interface references

The ABI follows Razer's published [function declarations](https://assets.razerzone.com/dev_portal/C%2B%2B/en/_rz_chroma_s_d_k_8h_source.html), [types and effect selectors](https://assets.razerzone.com/dev_portal/C%2B%2B/en/_rz_chroma_s_d_k_types_8h_source.html), [desktop identifier](https://assets.razerzone.com/dev_portal/C%2B%2B/en/_rz_chroma_s_d_k_devices_8h_source.html) and [result codes](https://assets.razerzone.com/dev_portal/C%2B%2B/en/_chroma_s_d_k_2_rz_errors_8h_source.html). The adapter translates this subset into [REST lighting effects](https://assets.razerzone.com/dev_portal/REST/html/pages.html) understood by NGineHub.
