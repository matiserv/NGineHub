# NGineHub session SDK v1

Use the session SDK for a temporary OLED or LCD view, a ChatMix controller or shared RGB. Separate read-only grants expose battery data and game profile summaries. The Python 3 examples use the standard library. The [older HTTP API](https://github.com/matiserv/NGineHub/blob/main/docs/api.md) remains available for existing clients. The [device SDK](https://github.com/matiserv/NGineHub/blob/main/sdk/README.md) is for adding hardware integrations.

## Try it locally

1. Enable the local API in **Settings → Programs**. Add a dedicated program key for each required permission. Save the secret when it is displayed. Removing the program revokes its active connections. Leave LAN access off unless an older HTTP integration needs it.
2. Keep the hub running. After configuration, `NGineHub.exe --sdk` starts the background host without opening the main window. The host still needs a local user session, the enabled API and the relevant integrations.
3. In this directory, set `NGINE_SCREEN_KEY` in your environment to a screens key. Run `python oled_text.py`. If more than one monochrome display is connected, set `NGINE_SCREEN_ID` to a value returned by `session.screens()`. The example releases the display after five seconds.
4. On Windows, turn on **Tools → Audio**, select its software slider and assign applications to Game and Chat. Set `NGINE_MIX_KEY` to a ChatMix key and run `python chatmix.py`. It favours Chat for five seconds and releases the mix. It preserves any subsequent user adjustment.

The [display example](oled_text.py) and [audio example](chatmix.py) run against a simulated host during `python -B -m unittest discover`. Keep keys out of log files and source control.

Alternatively, `from hub import saved` and `saved("Panel", scope="screens").session()`
pair interactively once per program name and permission. The client stores a private
key for that grant. After HTTP 401, call `saved()` again to start fresh pairing.
Do not reuse the previous key after revocation. A 403 leaves the key intact.

```python
import os
from hub import Hub

with Hub(os.environ["NGINE_RGB_KEY"]).session() as session:
    if "lighting" in session.capabilities:
        print(session.lighting())
        session.lighting(enabled=True, brightness=0.4, colour=[32, 90, 180])
        input("Press Enter to release shared RGB")
```

## Stable contract

Connect to IPv4 loopback on port 47325. Send the following HTTP/1.1 request with CRLF line endings and an empty line after the headers. Wait for status 101 before sending the first JSON line.

```http
POST /v1/sdk HTTP/1.1
Host: 127.0.0.1:47325
Authorization: Bearer YOUR_KEY
Connection: Upgrade
Upgrade: ngine-sdk/1
Content-Length: 0

```

Send `{"versions":[1]}`. The reply contains `version`, `capabilities`, `lease_ms`, `max_line` and `rate`. If no version matches, the host sends `{"error":"incompatible_version"}` and closes. A grant describes allowed operations. A particular device may still be unavailable. Inspect capabilities every time you connect. Clients should ignore additional response fields and unknown capabilities. Changes in the meaning or units of existing fields require a new protocol version. Private IPC, USB identifiers, file paths and engine messages are outside this contract.

Each command is a UTF-8 JSON object with an `op` field and one LF terminator. Responses arrive in order as `{"ok":...}` or `{"error":"code"}`. For example, `{"op":"balance","value":25}` requests a balance of +25. Send only fields defined for that operation.

| Grant | Capability | Operations |
| --- | --- | --- |
| `screens` | `screens` | `screens` lists opaque IDs, names, size, round and monochrome flags and occupancy. `show` takes `screen`, `widgets` and optional `background`, `rotation` and `brightness`. `release` takes `screen`. |
| `chatmix` | `chatmix` on Windows | `mix` returns `enabled`, `writable`, `balance`, `game` and `chat`. `balance` takes `value` from −100 (Game) to +100 (Chat). `step` takes `delta` from −200 to +200. `center` selects equal gains. `release_mix` ends control. |
| `screens_chatmix` | Both where available | The union of the two grants above |
| `lighting` | `lighting` | `lighting` reads shared RGB. `set_lighting` accepts optional `effect`, `enabled`, `brightness` from 0 to 1 and `colour` as three bytes. `release_lighting` releases the temporary scene. |
| `batteries` | `batteries` | `batteries` returns current entries with `id`, `name`, `percent` and `charging`. Absence of a sample omits the entry. Zero is a valid percentage. |
| `game_profiles` | `game_profiles` | `game_profiles` returns up to 256 profile rows with `provider`, executable filename, `enabled` and `audio`. It omits paths and macros. There is no profile write command. |

A display accepts at most 64 widgets. Use `kind` from `text`, `clock`, `date`, `cpu_load`, `cpu_temp`, `gpu_load`, `gpu_temp`, `ram`, `fps`, `rgb` or `track`. The optional `rect` is `[x,y,width,height]` in thousandths of the logical canvas, fully inside it. The default covers the whole screen. `color` and `background` are RGB bytes. Text accepts up to 1,024 UTF-8 bytes. Brightness is 0–100 and rotation is 0, 90, 180 or 270 degrees. Local media paths are restricted to the editor. An accepted layout still depends on the physical driver's refresh rate and connection.

## Arbitration and recovery

The legacy ChatMix CLI and public pipe still work without SDK keys in the same
Windows session. They accept only `get`, `step`, `set` and `center`. A user adjustment
ends the active temporary audio override. The engine keeps it in memory for up
to eight seconds after the last renewal and never saves it to the audio profile.

A saved look selected in RGB Studio takes priority and ends the external lighting
session. While an external program controls RGB, the hub defers the latest lighting
rule. Manual selection supersedes that pending rule.

The `game_profiles` list includes per-device assignments for devices in the latest
inventory. Their `provider` starts with `device/` followed by the integration ID, for example `device/razer` or `device/lifengine`. General shortcuts use `general`.
An unreadable profile file returns `unavailable`. A malformed handshake returns
`invalid_hello`. Optional unknown handshake fields are ignored.

- One writer can own a screen, the global mix or the shared lighting scene at a time. A competing write receives `busy`. Different screens can have different owners. The hardware ChatMix dial has priority over software changes. Screen notifications have priority over a temporary layout, followed by the user's saved layout. User idle blanking overrides all three.
- `ping` keeps a connection alive. The Python client sends it every two seconds. `close` or EOF ends a session without a reply. The current host allows three sessions per key, 30 requests per second per key and 32,768 bytes per incoming line including LF. A frame must finish within six seconds. Malformed commands, oversized frames and rate violations close the connection.
- Closing, revoking a key or timing out releases resources. The server discards queued work on revocation. A command already delivered to a device may have taken effect. Screen overrides also expire on disk after eight seconds. ChatMix and lighting restoration check for intervening changes. If a display disappears, expect `screen_disconnected` or `missing_screen`. Enumerate again and obtain a fresh lease.
- After a host restart, connect and negotiate again. Read state before retrying. Replaying a relative step can apply it twice. Handle `forbidden`, `inactive`, `unsupported`, `unavailable` and `invalid_value` explicitly.

The SDK has no raw driver transport, media capture or Game Clips command. Neither an old HTTP key nor a read-only session key grants additional capabilities.
