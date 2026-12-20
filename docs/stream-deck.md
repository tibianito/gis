# Stream Deck

How to control gis with a Stream Deck, with plugins that already exist. All of
them use the addresses in [remote-control.md](remote-control.md).

| You want                                               | Use                                             |
| ------------------------------------------------------ | ----------------------------------------------- |
| Keys that do something                                 | [Website](#keys-that-do-something), included in Stream Deck |
| Keys that also show the active tool, color or opacity  | [API Monkey](#keys-that-show-what-is-active), a free plugin |
| The same, and you already use Streamer.bot             | [Streamer.bot](#with-streamerbot)               |

These instructions come from the documentation of each plugin and, for API Monkey, its
source code. They have not been tried with a real Stream Deck yet.

## Keys that do something

Add the action **System > Website** to a key, write the address, such as
`http://127.0.0.1:47800/tool/pen`, and turn on **GET request in background** so that
it does not open the browser.

Some users report that these requests are [sometimes not sent][misfires]. If that
happens, use API Monkey.

## Keys that show what is active

gis does not notify Stream Deck when something changes, so the key has to ask
for `/state` every second. [API Monkey][monkey] does that, and changes the text or the
image of the key depending on the answer. It needs Stream Deck 7.1 or later.

### A key for the pen

Leave the title of the key empty, because it would hide the one the plugin writes, and
fill in:

| Setting                  | Value                          |
| ------------------------ | ------------------------------ |
| Parameters               | `press` = `/tool/pen`          |
| Button Action            | `Execute Lua`                  |
| Request Type             | `GET`                          |
| API URL                  | `http://127.0.0.1:47800/state` |
| Polling                  | `1`                            |
| JSON Selector            | `tool`                         |
| Response Mapping         | `pen` = `● Pen`                |
| Another Response Mapping | `*` = `Pen`                    |

In **Action Lua Script**, paste this. It is the same for every key:

```lua
local json = require("json")
local answer = http.request({
  method = "GET",
  url = "http://127.0.0.1:47800" .. ButtonConfig.parameters.press,
  timeout_seconds = 2
})
local state, err = json.decode(answer.body)
if err ~= nil then error(err) end
if state.error ~= nil then error(state.error) end
return state[ButtonConfig.responseJSONSelector]
```

Select **Save All**. The key says `● Pen` while the pen is active, and `Pen` while it is
not. When you press it, it changes at once; when you change the tool in gis, it
takes up to a second.

### Other keys

Copy the key, and change only these:

| Key            | `press`        | JSON Selector | Response Mapping                                |
| -------------- | -------------- | ------------- | ----------------------------------------------- |
| Another tool   | `/tool/arrow`  | `tool`        | `arrow` = `● Arrow`, `*` = `Arrow`              |
| A color        | `/color/blue`  | `color`       | `blue` = `● Blue`, `*` = `Blue`                 |
| Color 1        | `/color/1`     | `color_number` | `1` = `● 1`, `*` = `1`                         |
| Draw or not    | `/toggle`      | `tool`        | `pointer` = `Draw`, `*` = `● Draw`              |
| The next color | `/color/next`  | `color`       | None: it shows its name, or `custom`            |
| More opacity   | `/opacity/+10` | `opacity`     | None: it shows the number. The **Title Prefix** can be `Opacity` |

### Images instead of text

In **Response Mapping**, write the full path of a `.png` or `.svg` file instead of the
text:

| Response | Value                     |
| -------- | ------------------------- |
| `pen`    | `C:\icons\pen-active.png` |
| `*`      | `C:\icons\pen.png`        |

### If it does not work

- **All the keys show an error:** gis is closed, or its port is
  [not the usual one](remote-control.md#changing-the-port-or-turning-it-off). They go
  back to normal up to a second after it opens.
- **Only one does:** there is a mistake in `press` or in **JSON Selector**, or the
  mapping `*` is missing. The reason is in `logs\log.log`, in the folder of the plugin.

Do not use the plugin **API Request**: it works like a web page, and gis
[rejects those](remote-control.md#security).

## With Streamer.bot

Its [plugin for Stream Deck][sb-plugin] lets Streamer.bot change the title and the
background of a key.

1. In Streamer.bot, turn on the server in **Integrations > Elgato > Stream Deck**.
2. In Stream Deck, add an **Action** key from the Streamer.bot plugin. Do not give it a
   title or an icon.
3. Make the key run an action with these sub-actions:
   - **Fetch URL**, with the address `http://127.0.0.1:47800/color/next`, the variable
     name `ink`, and **Parse result as JSON** turned on.
   - **Set Title**, with the button ID `%sdButtonId%` and the title `%ink.color%`.
   - **Set Background**, with the same button ID and the color `%ink.hex%`. The
     documentation does not say whether the color can be a variable.

This only updates the key when you press it. To notice changes made in gis, use
another action that runs with a [timer][sb-timers], asks for `/state`, and has the ID
copied from the settings of the key instead of `%sdButtonId%`, which only exists when a
key is pressed.

[misfires]: https://upduck.github.io/updeck/guides/stream-deck.html
[monkey]: https://marketplace.elgato.com/product/api-monkey-754d958d-1c8e-4734-bbc3-b01ab914e3bb
[sb-plugin]: https://streamdeck.streamer.bot/guide/sub-actions
[sb-timers]: https://docs.streamer.bot/guide/core/timers
