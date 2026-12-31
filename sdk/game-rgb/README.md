# NGineHub Game RGB SDK

Show a level, a lighting frame or a flash for a specific game event across brands. The examples use Python 3.11+ with only the standard library. Live input requires a Windows build with the **Game source** selector and the SteelNGine engine. Shared RGB works without SteelSeries hardware.

Open a terminal in the folder containing `demo.py`. Try the offline preview first.

```powershell
python demo.py --primary 00D1B2 --secondary F96D9C --background 12162C
```

The preview draws one frame in a true-color terminal and prints hex colors when redirected. It opens no connection. To change the shape, edit `draw()` in [demo.py](demo.py). It draws a curved charge meter from the left edge of the keyboard through the ten logical mouse zones.

## Choose an input

In **RGB Studio → 2D layout**, show the devices you want to light. Open **Effects** and select **Profile effect** under **Editing** if available. Choose **Image and game → Game**, set **Game source** and **View**, then **Enable shared RGB**. If a device group overrides the profile, choose **Use profile effect** for that group. The editor can preview sample data. An event flash lasts 350 ms. Repeating the same occurrence does not restart this interval. On live devices the background remains visible while waiting for input.

**All games** is the default. One profile accepts any game using a supported SDK input. There is no game allowlist. You can optionally pin a detected executable to a layer. The picker shows live and recently detected titles while shared game RGB is enabled. Its size does not limit the games that can connect. Each group has its own view. **Pulse at low levels** activates below the configured percentage, initially 25%. The game lighting view can average a picture across zones. The event view can select all actions, kills, deaths or assists. A preview never publishes an event.

| Game source | View | Local protocol |
|---|---|---|
| **GameSense** (existing profiles) | **Level bar**, **Pulse at low levels**, **Game lighting** for per-key colors, device zones, gradients and keyboard bitmaps, **Event flash** for recognized actions | GameSense JSON via `coreProps.json` |
| **Razer Chroma** | **Game lighting** | HTTP 54235, HTTPS 54236, WSS 13339 and an optional Windows provider DLL |
| **LIGHTSYNC (LGS)** | **Game lighting** | Logitech LED SDK pipe on Windows, optional NGine bridge on port 49381 |
| **NGine** | **Level bar**, **Pulse at low levels**, **Game lighting** for a solid color, **Event flash** | NGine v1 on port 49381 |

## Existing games

1. Enable **All games → Automatic → Game lighting** in RGB Studio before starting the game. Keep the game's own RGB integration enabled. Compatible games do not need scripts, patches or NGine metadata.
2. **Chroma** clients using `http://localhost:54235/razer/chromasdk` can use their usual [REST discovery](https://assets.razerzone.com/dev_portal/REST/html/index.html), including the older [Unity REST client](https://github.com/razerofficial/UnityChromaSDK/blob/master/Assets/ChromaSDK/SDK/Scripts/ChromaConnectionManager.cs). See [local Chroma without Synapse](#local-chroma-without-synapse) for TLS and DLL compatibility.
3. **LIGHTSYNC** clients can talk directly to the [LGS session pipe](https://github.com/Aurora-RGB/Aurora/blob/24d0fd5ada16c4b94c2233212d04830625499dea/Project-Aurora/Project-Aurora/Modules/Logitech/LogitechSdkListener.cs#L62-L92). For games using the standard Windows LED SDK lookup, close the games and turn on **LIGHTSYNC without G HUB** below **Game source**. The switch is available with **Automatic** or **LIGHTSYNC (LGS)** selected. Windows asks for administrator approval because the [32-bit and 64-bit providers](logitech/README.md) apply to all users. NGine saves standard G HUB registrations separately for each architecture. Turning the switch off restores them wherever NGine is still registered. An unrecognized provider blocks activation.
4. Only one server can own an endpoint. Close a competing receiver such as G HUB before starting shared RGB, then restart the game. The hub leaves services and game files untouched. HTTP listeners bind to `127.0.0.1`. Tests cover the original Logitech LED SDK 9.00 wrappers with a process-local test registration. Compatibility with individual released games still needs validation.

The server groups direct Windows clients by process ID and creation time even when SDK titles differ. A proxy appears as its own process. If identification fails, the fallback is the SDK name with whitespace trimmed, ASCII case folded and a final `.exe` removed. The foreground executable takes priority, otherwise the first active game keeps control. In **Automatic**, the first live picture stays selected until it is removed or expires. Other live pictures are kept on standby. A heartbeat can only extend a live stream. In **Game lighting**, **Automatic** uses a level bar if there is only a meter, with NGine ahead of GameSense. A real frame from any SDK, including a black frame, always takes precedence. Selecting GameSense directly also allows a meter fallback. Unnamed LGS clients with no readable process can still publish colors in separate pipe sessions.

**Event flash** uses a separate history. For GameSense, `KILL` or `PLAYER_KILL` with a positive or omitted value is a pulse. `KILLS` and `PLAYER_KILLS` are counters. Only a step of exactly one after an established baseline emits a pulse. Repetition, reset, initial value, gaps and resuming after timeout never replay earlier kills. Hyphens and underscores are accepted. When both forms exist, the first representation wins for the current lease. These are name conventions. They cannot establish game semantics or player identity. A pulse has no replay key, so two consecutive pulses from the same owner count twice. No action is inferred from a color or vendor effect identifier.

The same pulse and counter rules apply to `DEATH`, `DEATHS`, `ASSIST` and `ASSISTS` and their `PLAYER_` variants. A manual source for an action applies to all groups. A title-specific rule precedes a general one, then an exact topic precedes the catch-all. Ties use profile order, starting with the master. A report from a standby SDK before the first receipt cannot start a flash.

### Game diagnostics

With shared RGB enabled, expand **Game diagnostics** in **RGB Studio → Effects → Image and game → Game**. The report count is the sum of new events, duplicates with a recognized key, skipped standby reports and errors in rejected batches. Only action reports reaching the [router](../../core/runtime/src/game/router.rs) for the selected session count. Frames, heartbeats, unchanged counters and the preview do not increment the counters. The last four reports show the source, action, outcome, batch time and event ID when available.

The [timing window](../../core/runtime/src/game/stats.rs) covers up to 128 batches, with one sample per batch regardless of how many actions it contains. The latest time, p50 and p95 include routing and any receipt commit. They exclude network transport, SDK decoding, rendering and device latency. Statistics are held in memory for up to 16 sessions and expire after ten minutes without action reports. Disabling shared RGB or restarting the engine clears them. The persistent receipt store is separate.

### Protocol coverage and examples

Try a previously unseen game with its own event and process names. Verify each input separately, then enable all three. Check one active picture, standby after disconnect, and one event for a recognized action. Test with and without a keyboard bitmap. [GameSense lighting handlers](https://github.com/SteelSeries/gamesense-sdk/blob/master/doc/api/json-handlers-color.md) use the supplied device and zone data. [GameSense bitmaps](https://github.com/SteelSeries/gamesense-sdk/blob/master/doc/api/json-handlers-full-keyboard-lighting.md), [Razer keyboard layouts](https://assets.razerzone.com/dev_portal/docs/namespace_chroma_s_d_k_1_1_keyboard.html) and LGS use distinct key coordinates.

- **Terraria** uses normal SDK inputs. The GameSense projection isolates health from mana, breath and counters. Check each integration separately and then together, including focus changes, closing the game and fallback when an input disappears.
- **League of Legends** can also supply match data separately from its RGB inputs. After the game has been in the foreground, pin **league of legends** with **Automatic** or **NGine** to opt into this additional reader. With shared RGB enabled and the game in the foreground, the reader checks the owner of the loopback connection and reads the [Live Client Data API](https://developer.riotgames.com/docs/lol#game-client-api_live-client-data-api) over TLS using Riot's public CA only inside this client. An initial snapshot establishes a baseline. Later ChampionKill events require unambiguous attribution to the local player and matching changes in kills, deaths or assists. Missing data, switching away or reconnecting establishes a fresh baseline. Colors alone never supply a player identity.
- These paths have offline coverage. Live matches and effects on different physical device brands still need validation. Review [Riot product registration and audit requirements](https://developer.riotgames.com/policies/general#product-registration) before distribution. NGineHub is independent of Riot Games. Riot Games and League of Legends are trademarks of Riot Games, Inc.

## Send to devices

For these GameSense demos, close SteelSeries GG first. Each command runs one six-second charge and discharge cycle.

| Output | Setup | Command |
|---|---|---|
| Shared RGB | Choose **GameSense → Level bar** in the shared effect above. | `python demo.py --send shared` |
| Local SteelNGine | In SteelNGine open **Games** and enable **Receive game events**. Disable shared RGB for the target devices or remove them from the 2D layout. | `python demo.py --send steel --primary FFA900 --secondary 29B9FF --background 080C15` |

**Shared RGB** receives a normalized level. Set the low and high colors, direction and background in NGineHub. Studio saves changes automatically. The demo's color options affect the frames and offline preview.

**Local SteelNGine** receives the keyboard bitmap and mouse colors. These apply to all eligible local keyboards and mice, with no individual device selector. A device in active shared RGB uses the shared effect first. The same event also contains the level, so another device on the map can show the shared meter at the same time.

## Publish a value from your game

Copy [game_rgb.py](game_rgb.py) next to your script. Choose a unique ID for your application because closing the session removes that ID from the receiver. The client accepts 1–48 uppercase letters, digits and underscores starting with a letter.

```python
from time import sleep
from game_rgb import GameRGB

with GameRGB("MY_RACER", "Boost charge", maximum=250) as lights:
    for charge in range(251):
        lights.send(charge)
        sleep(0.025)
    lights.heartbeat()
    sleep(2)
```

Send the latest value when it changes. Zero is a valid reading. Use `heartbeat()` every two seconds while the display should hold a fixed value. This client requests a five-second idle timeout. Send a fresh value to resume. The context manager sends `/remove_game` on exit, including Ctrl+C. If the receiver restarts, catch `GameRGBError` and open a fresh session.

## Draw a local frame

Enable either or both outputs when opening the session. Supply every enabled output with each update. This example paints a diagonal stripe and gives the mouse a two-color split.

```python
from time import sleep
from game_rgb import GameRGB, HEIGHT, WIDTH

teal, pink, dark = (20, 190, 160), (250, 55, 125), (5, 6, 12)
keys = [teal if x - y in (6, 7) else dark
        for y in range(HEIGHT) for x in range(WIDTH)]
with GameRGB("MY_STRIPE", keyboard=True, mouse=True) as lights:
    lights.send(50, keyboard=keys, mouse=[teal] * 5 + [pink] * 5)
    sleep(3)
```

Each RGB triple contains integers from 0 to 255. The keyboard uses 132 cells in row order, starting at the top left. SteelNGine samples the 22 × 6 bitmap at each key’s position. The mouse takes ten colors in GameSense order from `one` through `ten`. Models with fewer LEDs sample the supported positions.

## GameSense protocol and optional events

The client reads `%ProgramData%\SteelSeries\SteelSeries Engine 3\coreProps.json` and accepts only `steelngine: true` with a literal `127.0.0.1:port` address. It uses direct HTTP POST without proxies or redirects. The marker identifies the expected configuration but does not authenticate a process. Send only game values and lighting data.

See [test_game_rgb.py](test_game_rgb.py) for the sequence of JSON requests to `/game_metadata`, `/bind_game_event`, then `/game_event`. Ordinary GameSense values and frames update the display without creating an occurrence. A custom writer can opt in by including `data.frame.ngine` in a bound event. This extension uses the outer game ID and the same occurrence key as NGine v1.

```json
{"game":"MY_RACER","event":"LEVEL","data":{"value":75,"frame":{"ngine":{"match_id":"race-12","topic":"kill","id":42}}}}
```

## NGine v1

Copy [events.py](events.py) next to your script. Choose **NGine → Event flash** to see a 350 ms flash or switch the view to see the level or color. Use one writer per game.

```python
from time import sleep
from events import GameEvents, read_events

with GameEvents("MY_RACER") as game:
    game.update(level=0.75, rgb=(0, 170, 240))
    receipt = game.pulse("player.kill")
    print(receipt)
    sleep(0.5)
    game.heartbeat()
    print(read_events(after=receipt["event_id"] - 1))
```

Send JSON POST requests to `http://127.0.0.1:49381` with `Content-Type: application/json`. A game name must be nonempty after normalization, contain no control characters and fit in 128 UTF-8 bytes.

| Path | Example request | Successful response |
|---|---|---|
| `/v1/update` | `{"game":"MY_RACER","level":0.75,"rgb":[0,170,240]}` | `{}` |
| `/v1/event` | `{"game":"MY_RACER","topic":"player.kill"}` | `{"session":7,"event_id":1}` |
| `/v1/event` | `{"game":"MY_RACER","match_id":"race-12","topic":"player.kill","id":42}` | `{"session":7,"event_id":1}` |
| `/v1/heartbeat` or `/v1/stop` | `{"game":"MY_RACER"}` | `{}` |
| `/v1/events` | `{"after":0}` | `{"session":7,"gap":false,"events":[{"event_id":1,"topic":"player.kill","elapsed_ms":1250}]}` |

Send a level from 0 to 1, three RGB bytes or both. Omitted values remain unchanged. After 15 idle seconds send a fresh update. The context manager stops its stream on exit. Catch `GameEventsError` on receiver errors.

Only the selected game can publish occurrences. Send `game.pulse("player.kill")` for a topic alone. The server chooses one live source per topic for unkeyed reports. Other sources receive the last receipt without adding an event. They can take over on a new report once the owner disconnects or expires. Avoid retrying a pulse from its owner.

If a cooperating writer has stable replay keys it can use `game.event("race-12", "player.kill", 42)`. Keep `match_id` unique per match and `id` unique per topic in that match. Reuse both on retries and across inputs. The receiver identifies an occurrence by game, match ID, normalized topic and ID. Both tokens accept 1–64 ASCII letters, digits or `._-`. Topics are lowercased and `kill` and `player_kill` map to `player.kill`. While the key is retained, repeats return the original event ID without another flash. The in-memory ledger holds up to 8,192 keys per game across 16 games. Inactive histories can expire after ten minutes.

For multiple players or ID namespaces use `game.event("race-12", "player.kill", 42, player="local", namespace="match-api")`. Supply both optional tokens. Only reporters that share the same namespace can use each other's occurrence IDs. Keep player tokens opaque. Other SDKs without common keys should send a topic only and let the server choose the authoritative input.

The server assigns increasing `event_id` values within its 53-bit `session`. Poll `read_events(after=last_id, session=last_session)` for newer entries from the last 256 events. A changed session sets `gap` and returns the available history from zero. A queue overrun also sets `gap`. The user’s local game-rgb folder holds up to 8,192 hashed receipts for keyed actions, valid for ten minutes after acceptance. A retry in that window after a server crash can recover the ID without replaying the flash. The queue itself is volatile. Anonymous pulses have no replay key.

### One occurrence across all inputs

Cooperating senders can optionally attach the same `"ngine":{"match_id":"race-12","topic":"player.kill","id":42}` to a LIGHTSYNC bridge `lighting`, `key` or `bitmap` JSON body, or a Chroma REST surface PUT body on port 54235 from a desktop client. Place it next to `rgb` or `effect`, respectively. GameSense uses `data.frame.ngine`. These fields extend the protocols on the NGine server. Ordinary vendor effects and effect IDs produce no automatic flash. For example, four submissions with these matching identifiers still produce one entry in `read_events()`. Clients in one process can use different SDK titles. If both senders opt into keyed reports, different keys denote distinct actions. The optional extension also accepts `{"ngine":{"topic":"reload"}}` for an unkeyed pulse.

## LIGHTSYNC bridge v1

[lightsync.py](lightsync.py) lets a cooperating writer send LIGHTSYNC-style colors directly to NGineHub. It works without G HUB. This optional HTTP path is independent of the Windows LGS pipe described above.

```python
from time import sleep
from lightsync import Lightsync, BITMAP_SIZE

with Lightsync("MY_RACER") as lights:
    lights.set_lighting(0, 0, 50)
    lights.save()
    lights.set_key(20, 5, 100, 0, 0)
    bgra = bytearray(BITMAP_SIZE)
    bgra[84:88] = bytes((0, 255, 0, 255))
    lights.set_bitmap(bgra)
    sleep(1)
    lights.restore()
    lights.heartbeat()
    sleep(1)
```

POST JSON to `http://127.0.0.1:49381/v1/lightsync/init` with `{"game":"MY_RACER"}`. Include the returned writer `session` in every subsequent request under `/v1/lightsync/`. This session is independent of the event history. Successful commands return `{}`.

| Command | Additional fields and behavior |
|---|---|
| `lighting`, `key` | `rgb` contains three integer percentages from 0 to 100. Fill the canvas or supply `x` (0–20) and `y` (0–5) for one cell, starting at the top left. |
| `bitmap` | `bgra` contains 504 bytes as a JSON array, 21 × 6 cells in row order. Alpha zero preserves a cell. Any other alpha replaces it. |
| `save`, `restore` | Save one snapshot of this writer's canvas or display that saved frame. The canvas starts black. |
| `heartbeat`, `stop` | Keep the scene alive or close the writer. The context manager closes it automatically. |

Send a frame or heartbeat every second. After five idle seconds open a new session. Catch `LightsyncError` if a request fails.

## Local Chroma without Synapse

Enable **Game → Razer Chroma → Game lighting** or **Automatic** before the client starts. The local NGine server opens each available port independently, only on the Windows loopback interface. All sessions feed the same router. Color updates never create game actions.

| Input | Address or file | Client requirements |
|---|---|---|
| REST | `http://localhost:54235/razer/chromasdk` | A client using this endpoint can connect unchanged. |
| HTTPS | `https://chromasdk.io:54236/razer/chromasdk` or `https://localhost:54236/razer/chromasdk` | Trust in the matching NGine certificate, see below. Follow the returned HTTPS session URI. |
| WSS | `wss://chromasdk.io:13339/razer/chromasdk` or `wss://localhost:13339/razer/chromasdk` | The same certificates. Use text JSON. |
| C ABI | `ngine_chroma.dll` in the Windows Game RGB SDK archive | The client must support selecting an RGB provider. The supplied build is x64. See the [native ABI and effects](native/README.md). |

**Clients fixed to `chromasdk.io`.** Public DNS resolves this name to 127.0.0.1, so such a client already connects to your computer. It also has to trust the certificate it receives. Turn on **Chroma games without Synapse** below **Game source** in RGB Studio and answer the Windows question. Restart the game afterwards.

- At first activation NGine creates a separate self-signed certificate for `chromasdk.io` alone, valid for five years. It is a server certificate marked `CA:FALSE`, so it cannot vouch for another name, even if someone obtained its key.
- The switch adds only that certificate to the trusted roots of your Windows account. It needs no administrator and leaves other accounts, DNS and game files unchanged. Windows shows its own confirmation each time the certificate is added or removed.
- The key is created on your computer and never leaves it. DPAPI protects it in `%LOCALAPPDATA%\NGineHub\game-rgb\chromasdk.dpapi`. The public part is `chromasdk.cer` in the same folder.
- An expired or damaged certificate is replaced at the next start. Windows does not trust the new one until you use the switch again.
- Turn the switch off to remove the trust. The uninstaller deletes the key and asks to remove the certificate. A silent uninstall deletes the key and leaves the certificate, which is then unusable.

**Certificate for `localhost`.** Clients with their own certificate setting can keep using the second certificate, which NGine never adds to Windows. At first activation NGine generates a per-user, self-signed server certificate for `localhost` and `127.0.0.1`. HTTPS and WSS share it. The public file is `%LOCALAPPDATA%\NGineHub\game-rgb\chroma.pem`. Select it in the client's own trusted-certificate setting. NGine stores the corresponding key inside `identity.dpapi` protected by Windows DPAPI for the current user. Keep that file private. The server itself does not change Windows trust, alter DNS or write to a game's directory. After two years, stop the receiver, archive both identity files privately and start the receiver to create a fresh pair. Update the client's trust setting for the new leaf.

To verify the connection from the same Windows account with certificate and host checks enabled, run this Python example.

```python
from http.client import HTTPSConnection
from pathlib import Path
import os, ssl
leaf = Path(os.environ["LOCALAPPDATA"]) / "NGineHub" / "game-rgb" / "chroma.pem"
context = ssl.create_default_context(cafile=str(leaf))
connection = HTTPSConnection("127.0.0.1", 54236, context=context, timeout=5)
connection.request("GET", "/razer/chromasdk")
print(connection.getresponse().read().decode())
connection.close()
```

**Compatibility.** Razer documents [HTTPS](https://assets.razerzone.com/dev_portal/REST/html/index.html) and [WSS](https://assets.razerzone.com/dev_portal/websocket/html/index.html) with the hostname `chromasdk.io`. Native clients that use Windows certificate validation accept NGine there once the switch is on. A client with its own certificate list or pinning still refuses. Web games are refused because browser access is limited to one local origin, as described below. A client requiring a [Razer-signed library](https://doc.wyvrn.com/docs/chroma-sdk/chroma-cpp-sdk/) cannot use this independent provider. No vendor library or service is bundled.

**WSS.** Send the [application object](https://assets.razerzone.com/dev_portal/websocket/html/md__websocket_external_01_init.html) first, for example `{"title":"Local test","category":"game","device_supported":["keyboard"]}`. Then send `{"endpoint":"keyboard","effect":"CHROMA_STATIC","param":{"color":255}}`. NGine replies with `{"result":0}` on success and `{"result":87}` for invalid messages. Idle connections use WebSocket ping and pong. Closing the socket releases its picture. Each TLS port allows 12 concurrent connections and up to 1 MiB per JSON message.

**Optional web sample.** The [community sample site](https://github.com/chroma-sdk/chroma-rest-sample-website/blob/master/ChromaSDKImpl.js) uses HTTP. Browser access is disabled by default. To allow one trusted development server, set `NGINE_CHROMA_WEB_ORIGIN` in the receiver's environment before launching it. Use the exact local origin such as `http://localhost:3000` with an explicit port and no trailing slash. Only the Chroma listeners honor it. Wildcards, file pages and network origins are rejected. The allowed origin can control lighting and cannot publish NGine actions.

## Razer Chroma REST 4.0 subset

The same sequence works over HTTPS using the endpoint above and the exported certificate. Use HTTP/1.1 with a Content-Length for JSON bodies.

1. GET `http://127.0.0.1:54235/razer/chromasdk` and check for `{"version":"4.0.0","implementation":"NGineHub"}`.
2. POST `{"title":"MY_RACER","category":"game","device_supported":["chromalink"]}` to the same URL. Use the returned `uri` as the session base.
3. PUT `{"effect":"CHROMA_CUSTOM","param":[255,65280,16711680,16777215,0]}` to `<uri>/chromalink` for red, green, blue, white and black. Packed colors use `0x00BBGGRR`.
4. PUT `{}` to `<uri>/heartbeat` before 15 seconds of inactivity. DELETE `<uri>` to close.

PUT displays a surface immediately. POST to the surface saves an effect for later playback with PUT `<uri>/effect` and `{"id":"…"}`. DELETE the same effect by ID. Limits are eight sessions, 1,024 stored effects per session and 128 entries per batch.

The shared canvas keeps the highest-priority surface displayed during that session. Priority runs from keyboard to desktop, Chroma Link, individual devices, mouse, keypad, mousepad and headset. All accept `CHROMA_STATIC` and `CHROMA_NONE` (black). Custom layouts include keyboard 22 × 6, keyboard `CHROMA_CUSTOM2` 24 × 8, mouse `CHROMA_CUSTOM2` 7 × 9, keypad 5 × 4, mousepad 15 or 20, desktop 37 × 19 sampled to 24 × 9, and five cells for headset or Chroma Link. Frames without the optional NGine occurrence field do not generate events.

## Local protocol and tests

Requests with a browser `Origin` header are rejected unless explicitly authorized for Chroma as described above. Local programs can submit arbitrary RGB data. Local API messages cannot grant recording consent or select a window. An active recorder may consume new keyed player actions from its approved process. The Hub checks the transport identity, selected actions and the router session before issuing a marker. Ordinary colors, browser messages and unkeyed test pulses cannot mark a clip.

Run `python -B -m unittest discover -v` in this folder. The tests replace HTTP connections and need no hub, devices or network. The SDK and examples use the [MIT license](LICENSE).
