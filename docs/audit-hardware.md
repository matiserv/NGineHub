# Hardware audit follow-up

The 48 numbered findings below cover the DRA, DRB and DRC groups. DRA-06 was listed under RGX-17 in the source review and is included here for cross-reference. Checks use protocol fixtures, simulated devices and code inspection. No physical peripheral has been certified by this work.

## Razer, Corsair and Cooler Master

| ID | Resolution and limits |
| --- | --- |
| DRA-01 | The LINK System Hub starts outside automatic shared RGB. Reading the layout opts in for the current attachment after a cooling warning. No speed or curve commands are sent. |
| DRA-02 | LINK drains pending packets and matches size and command headers within a deadline. An identical delayed command without a sequence field remains indistinguishable. |
| DRA-03 | Query the hub mode before switching. Unknown modes and a foreign software session prevent takeover. A failed release is retried only for a locally recorded obligation. A real firmware trace is still needed. |
| DRA-04 | A short mutex timeout defers the RGB frame. Release uses a separate longer wait and requires acknowledgment. |
| DRA-05 | Razer remembers the previous effect beyond a failed close and preserves the Barracuda ring release obligation across handle replacement. |
| DRA-06 / RGX-17 | A leftover custom mode can be used again if supported. The driver still checks competing owners. Missing historic colors cannot be reconstructed. |
| DRA-07 | The Barracuda MXIC path distinguishes unsolicited messages and retains the remote-mode cleanup path on errors. Passive monitoring avoids taking over the remote. |
| DRA-08 | Screen workers and LINK LCD check the recording handoff. Switchblade keeps the USB lease through the WinUSB handle lifetime and checks readiness before skipping a frame. |
| DRA-09 / SCR-08 | Zero-byte failures permit retry. A partial bulk transfer quarantines that screen until observed disconnect. This prevents continuing a broken frame in a new session. |
| DRA-10 / RGX-08 | SLIPSTREAM pairing is verified initially, periodically and before release. A per-instance gate prevents another Corsair device from stalling every frame. Pairing changes can take up to a second to surface. |
| DRA-11 | Razer serializes transfers per USB instance. Audio sources hold a selected reader. Protocol work on the same physical receiver still shares a lock. |
| DRA-12 | A zero mouse battery response is queried again before publication. Confirmed zero remains a valid level. |
| DRA-13 | Corsair special-device transactions skip unrelated events within fixed packet and time budgets. |
| DRA-14 | Node reply wait increased from 25 to 200 ms. Missing replies still trigger cleanup. |
| DRA-15 | Cooler Master checks operation and block echoes. CK720/721 require manual opt-in. The documented exit remains black when no safe previous-effect command is known. |
| DRA-16 | The LINK slot budget is capped at 66%, 33% or 10% above 238, 340 or 442 addresses on either port. These limits are estimates. |
| DRA-17 | XG3 HYBRID 0A/00 consumes a slot with zero LEDs. Unverified variable adapters still block layout-dependent writes. |
| DRA-18 | Corrected the Razer sleep register and documented the scope of LINK cooler lighting. |
| DRA-19 | Added [protocol source and import notices](licenses.md#hardware-protocol-references). Individual SignalRGB plugin licensing remains unverified. |

## Logitech, SteelSeries, ASUS and Wooting

| ID | Resolution and limits |
| --- | --- |
| DRB-01 | A resumed GamePanel invalidates its last color and retains the captured original. |
| DRB-02 | A failed lighting-only panel is closed and retried, even when no key events are enabled. Restoring a disconnected device can fail. |
| DRB-03 | G510 PID C22E uses the C22D model and physical key on the same port. The live PID still selects the correct interface. A different port or serial remains a separate key. |
| DRB-04 | Journal the actual readable F-key assignments before diverting. Restore on handoff or next startup only when the device still exposes the diverted map. No map is fabricated for previous versions that did not save it. |
| DRB-05 | Missing telemetry clears battery immediately. Three missed connection queries mark the headset offline. A positive offline report acts immediately. Loss of a dial no longer sends a centering command. |
| DRB-06 | A bad profile checksum leaves an unreadable entry in the verified HID++ directory. Activation and editing remain unavailable for that entry. A matching backup can still be restored. An invalid directory remains blocked. |
| DRB-07 | A50, ASUS and Razer reuse a selected reader. HyperX submits the read to the existing control writer. Failure or a changed source resets the reader. |
| DRB-08 | G HUB and legacy LGS ownership checks cover old mice, audio and GamePanel paths. |
| DRB-09 | Unchanged profile and macro data do not reset held G keys. |
| DRB-10 | New panels share one interface survey. Failed opens back off to two minutes. |
| DRB-11 | Legacy ASUS headset echoes reject FF AA before decoding payloads. |
| DRB-12 | Clavis reads the mode directly and sends black before the target color. Static black denotes off. No power-switch command is required. |
| DRB-13 | Strix Go voltage estimates include a low bin at 10% and 20 mV hysteresis. Uncertain charging flags stay unknown. The low threshold is an estimate. |
| DRB-14 | Balance writes invalidate only the matching USB source and discard reads across the write. A subsequent reading sets the reference. The picker marks experimental sources. |
| DRB-15 | Delta II X register scale and physical movement remain explicitly unverified in [the input matrix](chatmix-inputs.md). |
| DRB-16 | Restored the Wooting V1 attribution in source, the license inventory and generated package notices. |
| DRB-17 | Moved the Centurion comment. G300/G600 preserve the first complete report per instance and slot under pending-reports before writing. There is no automatic raw restore. [A50 documentation](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/logitech_astro_a50.hpp) describes setting the whole EQ. No verified current Q read was found. The existing warning and Q = 1 limitation remain. |

## Motherboards, ARGB, network lights and additional devices

| ID | Resolution and limits |
| --- | --- |
| DRC-01 / RGX-06 | MSI 761 adopts one unambiguous old look and asks for explicit header lengths. No address counts are guessed. JPIPE1 remains unsupported. |
| DRC-02 | Read setup 50 first. Only configured rows are modified. Release attempts restoration only for rows that still match our setup. Read failure prevents the setup write. |
| DRC-03 | Wired Kone XP Air journals the original and proposed four-part record. Failure triggers an immediate checked rollback. After a disconnect, only matching partial records offer explicit restoration. Unknown damage and receiver writes remain blocked. |
| DRC-04 | VIRO accepts a complete unchanged reply after repeating the request. Empty, truncated and invalid packets remain unavailable. |
| DRC-05 | The network editor owns E1.31 lengths and rejects overlapping universes before saving. ARGB active masks cannot enlarge the network footprint. |
| DRC-06 | Reimplemented the VIRO reader from RACE header, payload and status requirements. See [protocol reference licenses](licenses.md#hardware-protocol-references). |
| DRC-07 / RGX-15 | Reapply direct mode after a long gap. A released handle must reopen through board identity, topology and ownership checks before reporting success. |
| DRC-08 | The MSI USB inventory includes shared 0DB0:0076 for Linux rules. Board checks still govern all writes. |
| DRC-09 | Packaging tests cover broad USB rules shadowing a guarded match. See the [udev tests](../hub/tests/udev.rs) for the shared-ID checks. |
| DRC-10 | Elo USB waits 40 ms per output. Torch pauses 100 ms during setup and 7 ms before clearing its color packet. Syn keepalive is eight seconds. |
| DRC-11 | Endgame Gear V1 cannot shrink below the active stage. V2 can adjust the active stage together with the cycle. |
| DRC-12 | Thor 230 repeats a static frame after 1.7 seconds and then every five seconds. |
| DRC-13 | Corrected [Model O Eternal coverage](protocols/glorious.md) for the supported firmware and sensor. |

## What remains unverified

- A repeated, well-formed Razer battery reading of zero is accepted. A receiver that returns two valid empty payloads instead of reporting sleep cannot be distinguished from a discharged device by those replies alone. Turret 0904 checks the USB inventory on demand. A wired device suppresses the matching wireless role across all Turret receivers.
- Closing a driver can only restore an earlier effect while hardware remains accessible. A process crash can lose in-memory recovery state. The GamePanel key map and Kone XP Air profile journal are separate disk-backed recovery paths.
- Lock deadlines, polling intervals and LED limits are protocol safeguards. Real frame throughput, the interaction between LINK lighting mode and cooling firmware, and the behavior of different receiver revisions across suspend and resume still need hardware tests.
