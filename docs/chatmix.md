# ChatMix v1 for shortcuts and dials

For selectable [input devices and physical dials](chatmix-inputs.md) see the AudioNGine guide. Application developers can use the [session SDK](../sdk/hub-api/README.md) for temporary control. This page documents the existing shortcut interface.

The MIT license covers the Python and CLI clients, protocol, transport and this guide. Find the full license at the top of `chatmix.py`. The mixer implementation in the AudioNGine engine remains under MPL-2.0.

The CLI and public v1 pipe accept only `get`, `set`, `step` and `center`. This legacy interface
is available to local processes in the same Windows session without a key. Revoking a
[session SDK](../sdk/hub-api/README.md) grant closes that program's SDK connections.
It does not disable the legacy commands. Changes made through the legacy interface
are user settings. For temporary control that expires automatically, use the session SDK.

In NGineHub, open **Tools → Audio** and turn on **Audio module**, then choose **Mixer → Slider**. Apps join Game by default and known voice apps join Chat. Run `ngine-chatmix.exe` from the hub folder on the same PC. The client connects to a running AudioNGine engine. It does not start the engine, enable audio or change the dial mode.

```powershell
.\ngine-chatmix.exe get
.\ngine-chatmix.exe set -25
.\ngine-chatmix.exe step 5
.\ngine-chatmix.exe center
```

`-100` favors the game, `0` leaves both channels without additional attenuation and `100` favors chat. `step` adds an integer from −200 to 200 to the current balance, stopping at either end of the range. Two controllers can send steps independently without reading first. The engine executes them in order.

Each response is one line of JSON. For a single command, exit code `0` means success, `1` indicates a runtime error and `2` signals incorrect command-line syntax.

```json
{"version":1,"ok":true,"state":{"audio_enabled":true,"source":"slider","balance":25,"game":75,"chat":100},"error":null}
```

`game` and `chat` are percentage multipliers applied before other volume settings. When `source` is `"dial"`, the response shows the physical dial position. When audio is disabled, both multipliers are 100 and `balance` in slider mode shows the saved value. `get` reads the state without changing the profile.

## Rotary encoders and JSON Lines

Use `ngine-chatmix.exe stream` to handle multiple changes in one process. Send one UTF-8 line at a time with LF or CRLF. Each line can contain up to 512 bytes excluding LF. You get one reply per line, in order, even after an error. Closing stdin ends the process. The client sends no unsolicited updates. To refresh a display, call `get` after connecting and read the reply to each change.

```jsonl
{"op":"get"}
{"op":"step","delta":3}
{"op":"set","balance":-50}
{"op":"center"}
```

## Python 3

Place [chatmix.py](../examples/chatmix.py) next to your script. It uses only the standard library. The module looks for `ngine-chatmix.exe` next to itself and then in `%LOCALAPPDATA%\NGineHub`. You can also pass `ChatMix(executable=r"D:\NGineHub\ngine-chatmix.exe")`.

Run `python chatmix.py` to read the current state without moving the slider. Keep a single session open while handling an encoder. This example simulates turning and pressing the dial using the keyboard.

```python
from chatmix import ChatMix, ChatMixError

try:
    with ChatMix() as mixer:
        print(mixer.get())
        while True:
            key = input("Game [-], Chat [+], Center [0], Exit [Enter] ").strip()
            if not key:
                break
            if key == "0":
                state = mixer.center()
            elif key in ("-", "+"):
                state = mixer.step(5 if key == "+" else -5)
            else:
                continue
            print("Balance", state["balance"])
except ChatMixError as error:
    print("ChatMix error", error.code, error.state)
```

`mixer.set(-25)` sets an absolute balance. Each of the four methods returns the `state` dictionary. Calls are synchronous. In a GUI app, run them off the UI thread. The `with` block calls `mixer.close()` automatically.

An invalid numeric type raises `TypeError`, an out-of-range value raises `ValueError` and a process startup failure raises `OSError`. For engine failures, `ChatMixError.code` contains an error code from the table and `ChatMixError.state` contains the state or `None`. The module also reports `closed` after closing a session, `disconnected` after losing the process and `invalid_reply` after receiving an invalid response. In those three cases, start a new session and check `get()` before making another change.

| Error code | Action |
|---|---|
| `audio_disabled` | Enable the audio module in the hub. |
| `hardware_dial` | Select **Slider** to allow app control. |
| `out_of_range` | Use a balance from −100 to 100 or a step from −200 to 200. |
| `invalid_request` | Check the operation and its fields. Values must be integers. |
| `line_too_long` | Shorten the line to 512 bytes. |
| `unavailable` | Check that the engine is running in the same Windows session. |
| `timeout` | Read `get` before making another change. Retrying `step` after a lost reply could apply the step twice. |

An error reply may contain `null` in `state`. The client receives only current ChatMix parameters. Microphone settings, application lists and other profile data stay in the engine.

## Rust and Windows integrations

In Rust, call `ngine_core::chatmix::call(ngine_core::chatmix::Request::Step { delta: 2 })` outside the GUI and audio threads. Client and provider share the [types and transport](../core/runtime/src/chatmix.rs). The [AudioNGine adapter](../integrations/steel/engine/src/chatmix.rs) changes only the balance on the engine’s main queue.

The local pipe name `\\.\pipe\nginehub-chatmix-v1` determines the protocol version. Within a Windows session, the server handles one command per connection. Within 300 ms of connecting, send one JSON line terminated by LF. Read one reply line, acknowledge it with an empty LF line and close the pipe. Open a new connection for the next command. `stream` handles this cycle automatically.
