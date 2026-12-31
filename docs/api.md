# NGineHub local API v1

Stream Deck, Home Assistant and custom scripts can read device and battery information, change shared RGB, activate saved looks and send events to notification rules.

For [NgineApp on Android](v0.5.0.md#manage-the-hub-from-android), use **Settings → NgineApp** on Windows. The mobile service uses HTTPS on port 47326 under `/mobile/v1/` and has its own pairing and permissions. You can keep HTTP access from the network off.

The API is off by default. Enable it under **Settings → Programs**. Keep the hub running, either in a window or in the Windows system tray. Once the API is enabled, `nginehub.exe --sdk` runs it without a window.

- Connect to `http://127.0.0.1:47325`. The hub rejects web page requests, including requests through a custom domain.
- Access from other devices on your home network requires separate permission. Traffic is unencrypted. Enable this option only on a trusted network. The hub rejects remote addresses outside private networks.
- Each program gets its own **read-only** or **read and control** key. The hub stores only a hash of the key. You can revoke access at any time.

For temporary screen, ChatMix and lighting control or separate battery and game profile read permissions, use the [local session SDK](https://github.com/matiserv/NGineHub/blob/main/sdk/hub-api/README.md). These grants require a separate key, which gets HTTP 403 on the endpoints below. Session operations are restricted to loopback even when HTTP network access is enabled.

## Pairing

The program requests permission and displays a code. Check that the same code appears in the hub.

```http
POST /v1/pair
{"name": "My script", "access": "control"}

{"id": "5f…", "code": "123 456"}
```

Poll `GET /v1/pair/5f…` once a second. The response is `{"state": "waiting"}`, `{"state": "denied"}` or `{"state": "allowed", "key": "ngine_…"}`. You can collect the key only once. A request expires after three minutes and up to three requests can be pending at once.

For programs that cannot initiate pairing, create a key in Settings and paste it into the program. Send `Authorization: Bearer ngine_…` with every authenticated request.

## Endpoints

| Request | Access | Result |
|---|---|---|
| `GET /v1` | None | Hub and API versions |
| `GET /v1/devices` | Read | Devices, brands, types and batteries |
| `GET /v1/effects` | Read | Effect names such as `wave` |
| `GET /v1/rgb` | Read | Current shared RGB settings |
| `POST /v1/rgb` | Control | Updates only the fields you send |
| `GET /v1/scenes` | Read | Saved looks |
| `POST /v1/scenes/{id}` | Control | Activates a saved look |
| `POST /v1/events` | Control | Sends an event to notification rules |
| `GET /v1/stream` | Read | Live events |

Shared RGB accepts `enabled`, `effect`, `colour`, `accent`, `background`, `brightness`, `speed` and `intensity`. Send colours as `[r, g, b]` with integer values from 0 to 255. Brightness, speed and intensity range from 0.0 to 1.0. An unknown field returns HTTP 400.

Set `seconds` on `/v1/rgb` or `/v1/scenes/{id}` for a temporary change. The previous look returns when the time expires or the hub restarts, unless someone has changed it in the meantime.

```powershell
$headers = @{ Authorization = 'Bearer ngine_…' }
$hub = 'http://127.0.0.1:47325/v1'
(Invoke-RestMethod "$hub/devices" -Headers $headers).devices | Format-Table name, kind, battery
$change = '{"enabled": true, "effect": "solid", "colour": [0, 200, 120], "seconds": 5}'
Invoke-RestMethod "$hub/rgb" -Method Post -Headers $headers -ContentType application/json -Body $change
```

```sh
curl -H "Authorization: Bearer ngine_…" http://127.0.0.1:47325/v1/devices
```

## Events and rules

The program sends an event and the user chooses the action. Under **Settings → Batteries → Alerts**, select **Add your own**, set **When** to **Event from another program** and enter the event name. A rule can show a notification, turn off shared RGB or activate a saved look. Lighting changes can be temporary.

```json
{"event": "render_done", "title": "Blender", "text": "Scene ready"}
```

The response `{"rules": 1}` gives the number of matching rules. The event name can contain up to 60 characters, the title 80 and the message 300.

## Live stream

`GET /v1/stream` returns `text/event-stream`. A `devices` event carries the same data as `/v1/devices`, and an `rgb` event carries the same data as `/v1/rgb`. The hub sends an event after each change and an empty comment after 20 seconds of silence. Longer gaps indicate a lost connection. After connecting, request the initial state through the regular endpoints.

## Python

`NGineHub-API-SDK.zip` contains [hub.py](https://github.com/matiserv/NGineHub/blob/main/sdk/hub-api/hub.py), an MIT-licensed client that uses the Python standard library.

`saved()` uses a separate private file for each program name and permission. The first
use of this version asks for consent again if you have only an older, unscoped key.
Revoke unused grants in Settings. After a 401 the client discards that key. The next
call to `saved()` starts pairing again. Changing scopes always needs the corresponding grant.

```python
from hub import saved

hub = saved("My script", control=True)  # Requests permission on first use
hub.event("render_done", text="Scene ready")
hub.rgb(effect="wave", seconds=5)
```

## Home Assistant

Enable access from your home network, create a control key and replace the example address with the address of the computer running NGineHub.

```yaml
rest_command:
  nginehub_event:
    url: "http://192.168.1.20:47325/v1/events"
    method: post
    headers:
      Authorization: !secret nginehub_key
    content_type: application/json
    payload: '{{ {"event": event, "text": text} | to_json }}'
```

Add `nginehub_key: "Bearer ngine_…"` to `secrets.yaml`.

## Errors and limits

Errors have the form `{"error": "…"}`. Status codes include 400 (invalid body), 401 (key required or invalid), 403 (insufficient permission or web page request), 404, 413 (body over 16 KiB), 429 and 503 (hub busy, retry later). The limits are 30 requests per second per program and 32 simultaneous connections. Include `Content-Length` for requests with a body.

Send the full HTTP request within five seconds. Requests with any `Origin` header
are refused. Event streams allow three listeners per program and 16 in total.
SDK sessions allow three connections per program and 12 in total. Both share the
overall limit of 32 connections. A timed-out pending command will be cancelled.
