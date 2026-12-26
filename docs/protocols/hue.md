# Philips Hue

LumiNgine uses this protocol. The code is in [hue.rs](../../integrations/network/src/hue.rs) and the [hue](../../integrations/network/src/hue/) directory.

The description was created from the public code of other programs. We did not read the official Entertainment API documentation because it requires an account. We did not test the connection with a real bridge.

## Finding the bridge

The app queries the local network for the `_hue._tcp.local` service via mDNS. The bridge ID is in the `bridgeid` TXT record. The address comes from an A record, or otherwise from the response sender. Addresses outside the home network are ignored. The app does not use the `discovery.meethue.com` site because it would send a query to an external service.

## Pairing

After pressing a button on the bridge, the app sends a `POST /api` with `devicetype` and `generateclientkey` fields. The response contains:

| Field | Purpose |
| --- | --- |
| `username` | program key, sent in the `hue-application-key` header |
| `clientkey` | 32 hexadecimal digits, which is the stream key |

Error `101` means no one pressed the button.

## Certificate

The bridge certificate identifies the bridge by ID. During pairing, the app remembers its SHA-256 fingerprint and subsequently accepts only that certificate. It checks this before sending the key. This check cannot protect the initial pairing. The app could pin an impersonator’s certificate during that step.

Updating the bridge may change the certificate. The app will then refuse the connection, and the bridge must be paired again.

## Zones

All paths are in API 2 and go over HTTPS.

| Query | Result |
| --- | --- |
| `GET /auth/v1` | program ID in the `hue-application-id` header |
| `GET /clip/v2/resource/entertainment_configuration` | zones, channels, lamp positions, and status |
| `PUT …/entertainment_configuration/{id}` with `{"action":"start"}` | turns on the stream |
| the same address with `{"action":"stop"}` | turns off the stream |

These are the only commands the app sends. It does not change lamps, scenes, or bridge settings.

The position has axes from −1 to 1: `x` from left to right, `y` from back to front, `z` from floor to ceiling. The map shows the room from above, with the front at the top. When lamps vary more by height than by distance, for example around a screen, the map shows them from the front.

When `status` is `active`, the `active_streamer.rid` field indicates which program is lighting the zone. If it is not us, the app does nothing.

## Stream

Streaming uses UDP port 2100 and DTLS 1.2 with cipher suite `TLS_PSK_WITH_AES_128_GCM_SHA256`. The key identity comes from `hue-application-id`. Decoding the hexadecimal `clientkey` gives the 16-byte key. Inside are HueStream 2 frames:

| Bytes | Content |
| --- | --- |
| 0–8 | text `HueStream` |
| 9–10 | version `02 00` |
| 11 | sequence number |
| 12–13 | zeros |
| 14 | `00`, which is RGB colors |
| 15 | zero |
| 16–51 | zone number as text, 36 characters |
| from 52 | 7 bytes per channel: number and R, G, B in 16 bits, big-endian |

One frame holds 20 channels. The app divides larger zones into several frames.

- The hub sends a frame only upon change, and the bridge ends the stream after 10 seconds of silence. A separate thread thus repeats the last frame: for one second after change every 20–30 ms, and then four times per second.
- Every 15 seconds, the app checks if the zone still belongs to it. If it was turned off or taken, it releases it and waits for a change in appearance.
- Upon network failure or computer sleep, it reconnects every 10 seconds.
- When releasing lights, it sends a DTLS close notification and `stop`. Restoring the previous lamp state belongs to the bridge.

## DTLS library

| Library | Rating as of December 2026 |
| --- | --- |
| `rtc-dtls` 0.21 | selected: has the required cipher suite, does not require async environment, frequent releases (latest from December 2026), MIT or Apache-2.0 |
| `dimpl` 0.10 | active, but with PSK key only has AES-CCM-8 and ChaCha20 |
| `webrtc-dtls` 0.12 | has this suite, but requires Tokio, and the latest release is from May 2025 |
| `mbedtls` 0.13 | builds C library via CMake |
| `openssl` | requires building OpenSSL |

The project review found no RustSec advisories for `rtc-dtls` at the time. We also did not find information about independent audits. `aws-lc-rs` provides cryptography for DTLS and HTTPS.

The client connected on the same computer using `openssl s_server` (OpenSSL 3.5): with DTLS cookie, with key name hint and without it, and without the Extended Master Secret extension. Tests in the repository use a mock bridge, where the other side of DTLS is the same library.

## Open questions

- Whether the bridge accepts the connection exactly like OpenSSL.
- Whether the bridge sends a DTLS close notification when the zone is taken by another program. Therefore, the app checks for the zone separately.
- Whether Bridge Pro holds more than 20 channels in a frame.

## Sources

- [Hyperion](https://github.com/hyperion-project/hyperion.ng/blob/master/libsrc/leddevice/dev_net/LedDevicePhilipsHue.cpp): frames, `/auth/v1`, port, cipher, 10 seconds silence and 20 channels
- [Q42.HueApi](https://github.com/michielpost/Q42.HueApi/tree/master/src/HueApi.Entertainment): frames, division by 20 channels and axis meanings
- [hue-entertainment-pykit](https://github.com/hrdasdominik/hue-entertainment-pykit): stream key name
- [HueEntertainmentKit](https://github.com/adeze/HueEntertainmentKit): zone owner
- [OpenHue API](https://github.com/openhue/openhue-api/tree/main/src/entertainment_configuration): zone fields and `start` and `stop` commands
- [aiohue](https://github.com/home-assistant-libs/aiohue): pairing and `active_streamer`
- [diyHue](https://github.com/diyhue/diyHue/blob/master/BridgeEmulator/services/entertainment.py): reading frames on the bridge side
- [RFC 6762](https://www.rfc-editor.org/rfc/rfc6762), [RFC 6347](https://www.rfc-editor.org/rfc/rfc6347), [RFC 4279](https://www.rfc-editor.org/rfc/rfc4279) and [RFC 5487](https://www.rfc-editor.org/rfc/rfc5487): mDNS, DTLS 1.2 and PSK keys
