# Control from other apps

While gis is open, other apps on the same computer can change the tool, the
color and so on by asking for an address, such as:

```
http://127.0.0.1:47800/color/blue
```

You can try them by writing them in the address bar of your browser.

## Commands

| Address                                              | What it does                                  |
| ---------------------------------------------------- | --------------------------------------------- |
| `/tool/pen`                                          | Also `pointer`, `select`, `highlighter`, `line`, `arrow`, `double-arrow`, `rectangle`, `filled-rectangle`, `ellipse`, `filled-ellipse`, `number`, `text`, `spotlight` and `eraser`, even if it is not on the toolbar. If the app was hidden, it shows it |
| `/pen/red-dashes`                                    | The pen of yours called “Red dashes”: in lowercase, and with hyphens instead of spaces |
| `/color/blue`                                        | Also `red`, `yellow`, `green`, `black` and `white`, even if it is not on the toolbar |
| `/color/1`                                           | Color 1 of the settings, whatever it is like, and so on |
| `/color/custom`                                      | The last one on the toolbar, the square one   |
| `/color/ff7a00`                                      | Changes the custom color and selects it       |
| `/color/next`, `/color/previous`                     | The one to the right or to the left on the toolbar |
| `/width/thin`, `/width/medium`, `/width/thick`       | As the buttons                                |
| `/width/+1`, `/width/-1`                             | As the wheel                                  |
| `/eraser/+1`, `/eraser/-1`                           | The size of the eraser                        |
| `/opacity/50`                                        | A percentage, from 10 to 100                  |
| `/opacity/+10`, `/opacity/-10`                       | That much more or less                        |
| `/undo`, `/redo`, `/clear`                           | As the buttons                                |
| `/toggle`                                            | As the global shortcut                        |
| `/show`, `/hide`                                     | As the icon in the system tray                |
| `/state`                                             | Changes nothing                               |

They all answer with the resulting state:

```json
{
  "tool": "highlighter",
  "pen": null,
  "color": "custom",
  "color_number": null,
  "hex": "#ff7a00",
  "width": 28,
  "eraser": 16,
  "opacity": 70,
  "hidden": false,
  "can_undo": false,
  "can_redo": false
}
```

`color` is the name of the color, or `custom` if it has none. `color_number` is its
number in the settings, such as `1`, if it is there.

`pen` is the name of your pen, such as `"red-dashes"`, if you are drawing with one. Then
`tool` is what it draws. With `number`, `width` is the one of the circle, and with
`text`, the size of the letters.

The names are the same in every language of the app.

If something is wrong, the answer has a status other than 200 and says why:
`{"error": "the opacity has to be from 10 to 100, or like +10 or -10"}`.

A change of color, width or opacity in the middle of a stroke applies to the next
one, but a text changes while it is being typed, and so does what is selected. `color`,
`width` and `opacity` are then the ones of the selected stroke. A change of tool, `/undo`,
`/redo` and `/clear` finish the text first. `/clear` removes everything, even if there is
something selected.

## Drawing

Other apps can also draw shapes where they say, as an AI does to point at what it
explains (see [ai.md](ai.md)). What they draw is kept apart from your strokes: your undo,
eraser and selection leave it alone, but **Clear** removes it too.

| Request                      | What it does                                                    |
| ---------------------------- | --------------------------------------------------------------- |
| `GET /screens`               | The displays, to know where to draw                             |
| `POST /draw`                 | Draws the shapes in the body, and answers their numbers         |
| `POST /erase`                | Erases the ones whose numbers are in the body: `{"ids": [3, 4]}` |
| `GET /clear/ai`              | Erases everything other apps drew                               |
| `GET /screenshot/1`          | A picture of display 1, only if you allow it in the settings    |

Points are physical pixels of the whole desktop, as a screenshot at full size shows
them: the main display starts at `0, 0`, and the others may be at negative ones.
`/screens` says where each one is, and its scale:

```json
{"screens": [{"number": 1, "x": 0, "y": 0, "width": 2560, "height": 1440, "scale": 1.25, "primary": true}]}
```

The body of `/draw` is JSON, with `Content-Type: application/json`:

```json
{
  "shapes": [
    {"kind": "arrow", "from": [1200, 300], "to": [1450, 420], "color": "red"},
    {"kind": "rectangle", "x": 1440, "y": 400, "width": 180, "height": 40},
    {"kind": "number", "at": [1420, 390]},
    {"kind": "text", "at": [1460, 450], "text": "Click here"}
  ],
  "replace": false
}
```

| `kind`                                | Fields                                         |
| ------------------------------------- | ---------------------------------------------- |
| `arrow`, `line`, `double-arrow`       | `from`, `to`                                   |
| `rectangle`, `ellipse`                | `x`, `y`, `width`, `height`, and `filled`      |
| `number`                              | `at`, its center, and `value`: the next one if there is none |
| `text`                                | `at`, its top left corner, and `text`          |
| `spotlight`                           | `x`, `y`, `width`, `height`, and `round`       |

Any of them can have `color`, a name or a code like `#ff7a00`, and `opacity`, from 10
to 100. Otherwise they are the ones of the toolbar. `"replace": true` first erases what
was drawn before, as when going on to the next step.

The answer has the numbers of the new strokes: `{"ids": [7, 8, 9, 10]}`. Drawing shows
the app if it was hidden, but in pointer mode, so the mouse goes on working in the
other apps.

A screenshot is the whole display, at most 1568 pixels on its longest side, as a PNG in
base64. `image_width` and `image_height` say its size and `screen` which display it is,
to turn its pixels into points of the desktop. It includes what gis shows.

## Stream Deck

See [stream-deck.md](stream-deck.md), also for keys that show the active tool or color.

## Streamer.bot

Add the sub-action **Core > Network > [Fetch URL][fetch]** with the address. It can
have variables: in a chat command, `http://127.0.0.1:47800/color/%input0%` lets
viewers choose the color with `!color blue`. Only what is in the table is accepted.

To use the answer, turn on **Parse result as JSON**. If the variable is called `ink`,
the tool is in `%ink.tool%`.

## Security

- Only apps on this computer can connect.
- Requests made by web pages are rejected, because any page you visit could try.
  This includes browser sources in OBS.
- No command opens files, runs programs or quits the app. The most harmful one is
  `/clear`, which can be undone.
- Screenshots are off until you turn on **Let AIs see the screen** in the settings,
  because what they show leaves the computer if an AI asks for them.

## Turning it off, or changing the port

To turn it off, go to **Settings > General > Control from other apps**.

To use another port, close the app and change `api_port` in
`%APPDATA%\gis\settings.json`, or add it if it is not there:

```json
"api_port": 5000
```

If another program is already using the port, gis opens as usual, but other
apps cannot control it. The settings say so.

[fetch]: https://docs.streamer.bot/api/sub-actions/core/network/fetch-url
