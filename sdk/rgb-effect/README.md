# NGineHub RGB Effect SDK

Write an effect in a plain text editor such as Notepad. Each script answers one question. **What color should this spot on the desk be right now?** NGineHub runs the script across the 2D map and sends the result to keyboards, mice, mouse pads, LED strips and PC components across brands. No compiler or extra software is required.

## Your first effect

Save this text as `wave.txt`.

```text
name "My wave"

light = wave(x - time * 0.3)
color = color1 * light
```

1. Open **RGB Studio → Effects → Custom effect**.
2. Select **Add from file** and choose `wave.txt`. You should see a preview immediately.
3. Choose **Enable shared RGB** to send the effect to your devices. If it is already on, the effect appears on them right away.

Keep the window open. Change `0.3` to `1` and save the file. The preview and your devices refresh automatically.

**Add examples** installs six commented effects from [examples](examples). Feel free to adapt them.

| Example | Techniques |
|---|---|
| [aurora.txt](examples/aurora.txt) | Noise, `repeat` and transitions between two colors |
| [embers.txt](examples/embers.txt) | Custom `#rrggbb` colors, a toggle and random sparks |
| [equalizer.txt](examples/equalizer.txt) | Audio level, bars and `if` |
| [fireworks.txt](examples/fireworks.txt) | Key presses, mouse clicks and a palette |
| [lighthouse.txt](examples/lighthouse.txt) | Angles and user-defined direction and size |
| [rain.txt](examples/rain.txt) | Columns, randomness and downward motion |

## Syntax

- Write one statement per line. Continue a long expression inside parentheses or after an operator.
- `//` starts a comment.
- `name = expression` stores a result. Identifiers can include Polish letters. Assigning to the same name replaces its value.
- Assign the result to `color`. Its value must be a color.
- Optionally set `alpha`. A value of 1 shows the full effect and 0 reveals the layer selected in **Background**.
- Write decimals with a point, as in `0.5`.

Use arithmetic operators `+ - * / %`, comparisons `< > <= >= == !=` and logical operators `and`, `or`, `not`. Comparisons return 1 for true or 0 for false, so you can multiply by their results. You can also add colors and multiply a color by a number or another color.

## Inputs

| Name | Meaning |
|---|---|
| `x`, `y` | Desk coordinates from 0 to 1, left to right and top to bottom |
| `aspect` | Map width divided by height, about 1.78 |
| `time` | Seconds scaled by the **Speed** slider. Resets every hour |
| `color1`, `color2` | Two user-selected colors |
| `size` | Pattern size slider from 0 to 1 |
| `along` | Position from 0 to 1 along the selected direction, taking reversal into account |
| `direction` | 1 normally or −1 when reversed |
| `audio` | Level from 0 to 1 for the selected audio source |
| `black`, `white`, `pi`, `tau` | Constants, with `tau` equal to 2 × `pi` |

NGineHub displays only the controls used by your script. Calling `palette` enables the palette editor.

## Functions

| Function | Result |
|---|---|
| `rgb(r, g, b)` | Color from components in the range 0–1 |
| `hsv(hue, saturation, value)` | Color with hue from 0 to 1 spanning the rainbow |
| `#ff8800` | Hexadecimal color |
| `palette(t)` | Color from the user's palette. From 0 to 1 it cycles through the palette and returns to the start |
| `mix(a, b, t)` | Blend from `a` to `b` with `t` clamped to 0–1. Works with colors too |
| `if(condition, a, b)` | `a` if the condition is true, otherwise `b`, like IF in Excel |
| `clamp(v)`, `clamp(v, a, b)` | Limit to 0–1 or to the specified range |
| `min(a, b)`, `max(a, b)`, `abs(v)` | Minimum, maximum, absolute value |
| `wave(t)` | Smooth 0 → 1 → 0 wave with a period of 1 |
| `triangle(t)` | Like `wave`, with straight slopes |
| `sin(v)`, `cos(v)` | Sine and cosine of an angle in radians |
| `floor(v)`, `fract(v)` | Floor and fractional part |
| `sqrt(v)`, `pow(a, b)`, `exp(v)` | Square root, power, exponential |
| `step(threshold, v)` | 0 below the threshold, 1 at or above it |
| `smoothstep(a, b, v)` | Smooth transition from 0 to 1 as `v` goes from `a` to `b` |
| `distance(x1, y1, x2, y2)` | Distance in map heights. This keeps circles round |
| `length(a, b)` | Length of the vector with components `a` and `b` |
| `angle(dx, dy)` | Direction from 0 to 1, with 0 pointing right and 0.25 down |
| `random(a)`, `random(a, b)` | Reproducible random value from 0 to 1 for each integer input |
| `noise(a)`, `noise(a, b)`, `noise(a, b, c)` | Smooth noise from 0 to 1. Try time as the third input |

For the same inputs, `random` and `noise` always give the same result. This keeps the image consistent across devices.

## Loops

`repeat` runs a block a fixed number of times, from 1 to 32. The counter starts at 0.

```text
name "Dots"

color = black
repeat i 5 {
  center = 0.1 + i * 0.2
  dot = clamp(1 - distance(x, y, center, wave(time * 0.2 + i * 0.1)) * 6)
  color = color + palette(i / 5) * dot
}
```

## Keyboard and mouse

`each press` runs a block for each of the 12 most recent key presses and clicks. Presses expire after 2.8 seconds.

```text
name "Rings"

color = color2 * 0.1
each press {
  radius = press.age * 0.8
  edge = clamp(1 - abs(distance(x, y, press.x, press.y) - radius) * 10)
  color = max(color, color1 * edge * clamp(1 - press.age / 2))
}
```

`press.x` and `press.y` give the map position. `press.age` is the age in seconds. Scripts receive no key names and cannot send data elsewhere.

Names introduced inside `{ }` are local to the block. To accumulate a result across iterations, initialize it before the block, as with `color` above.

## Custom sliders and toggles

```text
slider bars "Bars" = 16 from 4 to 32
toggle mirror "Mirror" = off

color = palette(floor(x * floor(bars)) / bars) * if(mirror, 1 - y, y)
```

Use up to four sliders and toggles in total. Sliders return a number in the specified range. Toggles return 1 or 0. Use `color1` and `color2` for color pickers.

You can supply effect names and labels in Polish, English, German and French, in that order. For example, `"Słupki|Bars|Balken|Barres"` falls back to the first label if a translation is missing.

## Check a script without hardware

The preview works without devices. On Windows, you can also check an effect from PowerShell without opening the window.

```powershell
Start-Process -Wait -NoNewWindow .\nginehub.exe '--check-effect', 'wave.txt'
```

The checker prints an error with the line number or the effect name, cost and a color frame. In an automated test, check for exit code 0.

```powershell
(Start-Process -Wait -PassThru -NoNewWindow .\nginehub.exe '--check-effect', 'wave.txt').ExitCode
```

## Limits

- Use a UTF-8 text file of up to 16 KB.
- The image contains 64 × 36 points and updates up to 30 times per second. Colors interpolate between points.
- NGineHub estimates the cost before running the script and rejects effects that exceed the budget. The most expensive operations include `palette`, three-argument `noise`, `hsv`, `noise` and `pow`. Work inside `each press` counts twelve times.
- Scripts cannot access files, the network, the system clock, key names or previous frames. Identical inputs always produce the same image.
- Division by zero does not interrupt the effect. `1 / 0` returns a very large number and `0 / 0` returns zero.
- If the active script cannot be loaded, devices use the first configured color.

Installed effects live in `%LOCALAPPDATA%\NGineHub\effects`. You can copy `.txt` files there manually.

## License

The SDK and examples use the [MIT license](LICENSE). You own your scripts.
