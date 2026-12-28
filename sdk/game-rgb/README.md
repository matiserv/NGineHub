# NGineHub Game RGB SDK

Turn a game value into a light meter across brands, or draw your own frames on supported SteelSeries keyboards and mice. The Python client uses the local GameSense receiver built into SteelNGine. Python 3.11 or newer is sufficient. There are no packages to install.

Open a terminal in the folder containing `demo.py`. Try the offline preview first.

```powershell
python demo.py --primary 00D1B2 --secondary F96D9C --background 12162C
```

The preview draws one frame in a true-color terminal and prints hex colors when redirected. It opens no connection. To change the shape, edit `draw()` in [demo.py](demo.py). It draws a curved charge meter from the left edge of the keyboard through the ten logical mouse zones.

## Send to devices

On Windows, close SteelSeries GG first. Choose the output you want before starting the demo. Both live commands run one six-second charge and discharge cycle.

| Output | Setup | Command |
|---|---|---|
| Shared RGB | Show your devices in **RGB Studio → 2D layout**. Open **Effects**. If the **Editing** selector appears, choose **Profile effect**. Select **Image and game → GameSense** and choose **Enable shared RGB** if sync is off. | `python demo.py --send shared` |
| Local SteelNGine | In SteelNGine open **Games** and enable **Receive game events**. Disable shared RGB for the target devices or remove them from the 2D layout. | `python demo.py --send steel --primary FFA900 --secondary 29B9FF --background 080C15` |

**Shared RGB** receives a normalized level. The GameSense option requires the SteelNGine integration. Set the low and high colors, direction and background in NGineHub. Studio saves changes automatically. If a device group has its own effect, choose **Use profile effect** for that group to show the game meter. The Python color options affect only local frames and the offline preview.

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

For a real game, send the latest value when it changes. Zero is a valid reading. Use `heartbeat()` every two seconds while the display should hold a fixed value. The receiver expires an inactive session after five seconds. Send a fresh value to resume. The context manager sends `/remove_game` on exit, including Ctrl+C. Keep the synchronous client on one worker thread outside your render loop. If the receiver restarts, catch `GameRGBError` and open a fresh session.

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

## Local protocol and tests

The client reads `%ProgramData%\SteelSeries\SteelSeries Engine 3\coreProps.json` and accepts only `steelngine: true` with a literal `127.0.0.1:port` address. It uses direct HTTP POST without proxies or redirects. The marker identifies the expected configuration but does not authenticate a process. Send only game values and lighting data.

For a port to another language, see the JSON examples in [test_game_rgb.py](test_game_rgb.py). The sequence is `/game_metadata`, `/bind_game_event`, then `/game_event` for each update. One `LEVEL` event carries `data.value` and optional `data.frame`. The receiver uses the most recently active game, so another game or demo can take over.

Run `python -B -m unittest -v test_game_rgb` in this folder. Tests replace the HTTP connection and use a temporary configuration. They need no hub, devices or network. The SDK and example use the [MIT license](LICENSE).
