# gis

On-screen annotation and drawing for tutorials. Built in Rust with
[GPUI Kit](https://gpui-kit.com) (GPUI + components). On Windows, strokes are
painted with Direct2D, so that they keep closer to the mouse.

**Status: in development.** The app opens a transparent overlay with a toolbar.
You can draw with a pen, highlighter, lines, arrows, rectangles and ellipses, write
texts, number the steps of an explanation, darken everything but one area, make your
own pens with dots, dashes or fills, and remove whole strokes with the eraser.
Everything you draw can be selected later to move it, resize it or change it. On
Windows, the pointer lets clicks through to the apps below, and can have a mark around
it for others to follow. It is in English and Spanish.

## Download

On Windows, download `gis-<version>-windows-x64.zip` from the
[releases](https://github.com/tibianito/gis/releases), unzip it and open `gis.exe`. It
is not signed, so the first time Windows may say that it protected your PC: click
**More info** and then **Run anyway**.

To build it yourself, see below.

## Requirements

- A **recent** stable Rust: `rustup update stable`. GPUI 0.3.0 uses standard
  library functions that were not yet stable in Rust 1.97, so it does not
  compile with 1.97 or earlier.
- Linux: development packages for X11/Wayland, xkbcommon, fontconfig and Vulkan.

## Usage

```sh
cargo run
```

For everyday use, `cargo build --release` creates `target/release/gis.exe`,
which opens with a double click and without a console.

To quit: `Esc` or the **Quit** button. Note that the overlay covers every
display and captures the mouse unless the **Pointer** tool is active. While you
are using another app, `Esc` goes to that app: use the button to quit.

On Windows, `Ctrl+Alt+D` switches between the pointer and the last drawing tool
from any app. You can choose other keys in the settings. Switching to the pointer, also
from the toolbar, gives focus back to the app you were using, so you can keep typing
without clicking on it.

With several displays, you can draw on all of them at once, also across two. The
toolbar goes to the one the mouse is on whenever you switch back to drawing.

Drag the toolbar from anywhere but its buttons to move it. It opens where you left
it, and when it goes to another display it stays in the same part of the screen.

Its buttons only have icons. To see the name of one, leave the mouse on it or go to
it with `Tab`. The text at the bottom right is what you are about to draw with, such
as `Highlighter` and, below it, `20px 70%`: 20 pixels wide and at 70% opacity. When
a name does not fit, it ends in `…`, but its tooltip has it in full, and screen readers
say the full names.

At first, the toolbar has the pointer, the one to select, the pen, the highlighter, the
arrow, the rectangle, the text and the eraser. Add the rest in the
[settings](#settings).

Each click with the number leaves the next one in a circle: 1, 2, 3... Keep the button
pressed to move it to its place. It follows the highest one on the screen, so clearing
the drawing starts again from 1.

To write a text, choose its tool, click where it goes and type. `Enter` starts another
line, the arrow keys move within it, and `Ctrl+V` pastes. Until you finish it, the
toolbar changes its color, size and opacity, and dragging moves it. `Esc`, a click
somewhere else or another tool finish it. To change a finished one, click on it with
the same tool, or double-click on it with the one to select. If you delete everything it
says, it is gone.

The spotlight darkens every display except the area you mark. There is only one: marking
another area replaces it, and a click without dragging turns it off. What you draw is
always above it.

With one of your pens, the text at the bottom right has the name of the pen.

The colors are black, white and red at first. Their names are Color 1, Color 2 and so on,
because all of them can be changed, and others added, in the [settings](#settings).

The last color, the square one, is for any other: click it to draw with it and
open a panel with sliders, a box for codes like `#ff7a00`, and your saved colors.
**Save** adds the current one to them, and **Remove** takes it out. The panel closes
with another click, with `Esc`, or when you go on drawing.

Next to it, the button with two overlapping circles opens a slider for the opacity of
what you draw next. The arrow keys move it too. It closes as the other panel.

Click the pencil in the system tray to hide the app without losing the strokes,
and click it again or press `Ctrl+Alt+D` to show it, ready to draw. Its menu also
opens the settings and lets you quit. If you do not see the icon, look under the arrow
that shows the hidden ones.

| Shortcut                   | Action                                            |
| -------------------------- | ------------------------------------------------- |
| `Ctrl+Z`                   | Undo                                              |
| `Ctrl+Y` or `Ctrl+Shift+Z` | Redo                                              |
| `Delete`                   | Clear or, with the tool to select, delete what is selected. Both can be undone |
| `Ctrl+A`                   | Select everything                                 |
| `Ctrl+D`                   | Duplicate what is selected                        |
| `Esc`                      | Close the open panel, finish the text, close the settings, select nothing or, if there is none of that, quit |

The mouse wheel also changes what you draw with. A dot shows the result for a
moment:

| Wheel           | What it changes                                        |
| --------------- | ------------------------------------------------------ |
| Alone           | The width of the strokes or, with the eraser, its size |
| `Ctrl` + wheel  | The color, including the one you chose                 |
| `Shift` + wheel | The opacity                                            |

With the eraser only its size changes. The wheel does nothing with the pointer or the
spotlight, in the middle of a stroke, or with nothing selected if the tool is the one
to select.

These keys change what the mouse does while they are down:

| Key     | Tool               | What it does                                     |
| ------- | ------------------ | ------------------------------------------------ |
| `Shift` | Pen, highlighter   | Horizontal or vertical line, whichever is closer |
| `Shift` | Line, arrows       | At a multiple of 45°                             |
| `Shift` | Rectangles         | Square                                           |
| `Shift` | Ellipses           | Circle                                           |
| `Alt`   | Rectangles, ellipses | From the center                                |
| `Space` | Lines and shapes   | Moves it                                         |
| `Ctrl`  | Any that draws     | Erases, until you release the button             |

For the ones of the tool to select, see
[Changing what is already drawn](#changing-what-is-already-drawn).

`Shift`, `Alt` and `Space` can be combined, and pressed or released halfway
through a stroke. `Ctrl` only counts when pressing the mouse button.

On Windows, `Alt+Shift` does not switch the language of the keyboard while you are
drawing.

On macOS, use `Cmd` instead of `Ctrl`. The shortcuts in the table only work while
gis has focus.

### Changing what is already drawn

With the **Select** tool, click on a stroke, a shape or a text to select it. To select
several, mark an area around them, or hold `Shift` while clicking; with `Shift`,
clicking on a selected one leaves it out. `Ctrl+A` selects everything, from any tool.

| To                                  | Do this                                            |
| ----------------------------------- | -------------------------------------------------- |
| Move                                | Drag, or the arrow keys (10 pixels with `Shift`)   |
| Resize                              | Drag one of the squares around it                  |
| Change where a line or arrow ends   | Drag one of its two ends                           |
| Change the color, width or opacity  | The toolbar or the mouse wheel, as when drawing    |
| Change what a text says             | Double-click on it, or `Enter`                     |
| Duplicate                           | `Ctrl+D`                                           |
| Delete                              | `Delete`, `Backspace` or the button on the toolbar |
| Select nothing                      | `Esc`, or click where there is nothing             |

While moving, `Shift` keeps it on a horizontal or vertical line. While resizing, `Shift`
keeps the proportions, and `Alt` the center in its place. Texts and numbers always keep
their proportions. All of this can be undone, and it does not change what you draw next:
when nothing is selected, the toolbar goes back to the color, the width and the opacity
you had.

### Settings

The gear on the toolbar opens them. Changes apply right away, and you can go on drawing
with the window open.

- **General**: the keys of the global shortcut, the language, light or dark, whether the app starts
  with the pointer, and whether other apps can control it. **Restore the defaults**
  leaves everything as the first time, except the drawing.
- **Toolbar**: which tools are on it, in which order, and its opacity while the mouse is
  somewhere else. It is always opaque while you use it.
- **Colors**: up to 12, and which ones are on the toolbar. Click on one to change it. If
  it is the one you are drawing with, it changes for the next strokes, not for the ones
  there are. After deleting one, the next ones take its number.
- **Pens**: up to 12 of your own, next to the other tools. Each one has a name, what it
  draws (as any of the tools), a solid, dashed or dotted line, a color, a width and an
  opacity. Rectangles and ellipses can also be tinted, to highlight what is below, or
  filled, to cover it.
- **Presenting**: a mark around the mouse while the pointer is active, so that others can
  follow it: a halo, a ring or a laser that leaves a trail. You choose its color, its size
  and whether it changes while a button is down. It does not get in the way of the
  clicks, and for now it is only on Windows. Also the shape of the spotlight and how
  dark the rest gets.

To change the shortcut, click on it and press the new keys. They have to include
`Ctrl`, `Alt` or `Win`, unless it is a function key such as `F9`, and they stop working in
the other apps. If another app already has them, the window says so.

The wheel and the toolbar also change what a pen of yours draws with, but only until you
choose another tool, or the same pen again. The other tools go on with what they had.

The settings and the place of the toolbar are kept in
`%APPDATA%\gis\settings.json` (`~/.config/gis` on Linux,
`~/Library/Application Support/gis` on macOS). The app used to be called screen-ink: the
settings of that name are moved there the first time it opens.

### Control from other apps

Stream Deck, Streamer.bot and others on the same computer can change the tool, the
color and so on with HTTP requests such as `http://127.0.0.1:47800/color/blue`. See
[docs/remote-control.md](docs/remote-control.md) for all of them, and for how to
turn it off, and [docs/stream-deck.md](docs/stream-deck.md) for how to set up a Stream
Deck.

### Explaining with an AI

An AI assistant such as Claude can draw on your screen while it explains something:
arrows, boxes, numbered steps and the spotlight. It connects through MCP, starting
`gis.exe --mcp`. See [docs/ai.md](docs/ai.md) for how to set it up.

## Structure

```
src/
├── main.rs          Startup: initializes GPUI Kit and opens the windows
├── state.rs         Shared state (tool, pen, strokes)
├── settings/        What is kept from one time to the next
│   ├── mod.rs           What can be changed, and the defaults
│   └── file.rs          Where it is saved
├── place.rs         Where a window is within a display
├── actions.rs       Actions and in-window shortcuts
├── assets.rs        Icons
├── i18n.rs          Every text of the app, in each language
├── drawing/         What is drawn, and with what
│   ├── tools.rs         Tool catalog
│   ├── pen.rs           Available colors, widths, line styles, fills and so on
│   ├── custom_pen.rs    The pens the user makes
│   ├── stroke.rs        A stroke or shape and its geometry
│   ├── selection.rs     What is selected, and dragging it
│   ├── typing.rs        The text being typed, new or not
│   ├── pointer.rs       The mark around the mouse
│   ├── digits.rs        The digits of the numbers
│   ├── outline.rs       Whether the eraser touches a stroke
│   └── history.rs       Finished strokes and their changes, with undo and redo
├── ui/              The GPUI windows
│   ├── mod.rs           Opens them: transparent overlay, toolbar, panels and settings
│   ├── window.rs        How a window is created, and where it goes
│   ├── toolbar.rs       Floating toolbar
│   ├── tooltip.rs       Names of the toolbar buttons
│   ├── color_panel.rs   Panel to choose the custom color
│   ├── color_editor.rs  What it has inside, also used in the settings
│   ├── opacity_panel.rs Panel to choose the opacity
│   ├── settings/        Settings window
│   │   ├── mod.rs           The window and its pages
│   │   ├── general.rs       Shortcut, language, appearance and defaults
│   │   ├── toolbar.rs       What is on the toolbar
│   │   ├── colors.rs        List of colors, and the one being changed
│   │   ├── pens.rs          List of pens
│   │   ├── pen_editor.rs    Everything that can be changed of a pen
│   │   └── presenting.rs    Mark around the mouse and spotlight
│   ├── appearance.rs    Light or dark, and the language of the components
│   ├── typist.rs        The keyboard while typing or with something selected
│   ├── stroke.rs        Strokes painted with GPUI, and samples of the pens
│   ├── canvas.rs        Drawing surface: mouse → strokes (macOS, Linux and tests)
│   └── wheel.rs         Mouse wheel
├── direct2d/        The overlay on Windows, with its own drawing surface
│   ├── mod.rs           Connects it with the shared state
│   ├── window.rs        Window, mouse input and pace of the frames
│   ├── board.rs         What there is to paint
│   ├── keys.rs          The keys that change what is being drawn
│   └── renderer.rs      How it is painted
├── system/          What GPUI does not offer
│   ├── platform.rs      Focus, placing windows
│   ├── screen.rs        The displays, and screenshots for the API
│   ├── shortcut.rs      A combination of keys
│   ├── hotkey.rs        The global shortcut
│   └── tray.rs          System tray icon: hide, show, settings and quit
├── api/             Control from other apps
│   ├── mod.rs           HTTP requests
│   ├── command.rs       What they can ask for
│   └── draw.rs          Shapes that they draw where they say
├── mcp/             For AI assistants, with `--mcp`: turns their tools into requests
│   ├── mod.rs           The messages on the standard input and output
│   ├── client.rs        Requests to the app that is open
│   └── tools.rs         What the AI can do, and how
└── tests/           Whole-app tests with simulated windows
    ├── mod.rs           Opens the app and uses the mouse
    ├── drawing.rs       What the mouse does with each tool and key
    ├── selecting.rs     Changing what is already drawn
    ├── toolbar.rs       Buttons, tooltips and shortcuts
    ├── panels.rs        Custom color and opacity
    └── settings.rs      Settings window
```

The tests of a single file are at the end of it.

`main.rs` creates an `Entity<InkState>` and hands it to the actions, the canvas
and the toolbar, which modify it; whoever needs to repaint observes it.

The toolbar has its own window because, in pointer mode, the entire overlay
ignores the mouse; if the toolbar were inside it, there would be no way to go
back to drawing.

### Languages

The code has no texts of its own: they are the fields of `Texts`, in `i18n.rs`, with one
value for each language. To add a language, add it to `Language` and copy `ENGLISH`; the
compiler says if any text is missing. The names that other apps and the settings file
use, such as `double-arrow`, are never translated.

### Two drawing surfaces

GPUI works on Windows, macOS and Linux, but on Windows strokes lag further behind
the mouse than when using the system directly. That is why there the overlay is
not a GPUI window: `direct2d` opens it on its own thread and paints it. Everything
else is shared, including the geometry: `Stroke::trace` describes the lines of
each shape, and each surface paints them with its own library. A new shape only
has to be added there. The same goes for the line styles, in `LineStyle::dashes`.

On Windows, `InkState` still has the last word. The overlay sends it the mouse
events and, whenever something changes, gets back the finished strokes and the
active tool. The stroke in progress does not wait for that: the overlay paints it
on its own until the finished one arrives.

The overlay never has focus on Windows. Clicking on it gives focus to the toolbar,
where the keyboard shortcuts work. It is also the one that receives the letters of a
text, in `ui/typist.rs`, while the overlay paints them like any other stroke.

`cargo test` uses the GPUI surface on every system, because tests cannot open
windows on the screen. `direct2d` has its own tests.

### Keeping the stroke close to the mouse

- Geometry is computed when painting, once per frame, and not on every mouse
  move, of which there can be a thousand per second.
- Finished strokes are only painted once, and then kept; only the current one is
  repainted. While dragging what is selected, the ones below and the ones above are kept
  apart.
- On Windows, the mouse is read after the system is ready to take another frame,
  and there is never more than one waiting to be shown. The cursor is hidden while
  drawing freehand, because it is always one or two frames ahead of what an app
  can paint.
- `Cargo.toml` also optimizes the dependencies involved in drawing for
  development builds.

To measure how long a frame takes on Windows:

```sh
cargo test --release -- --ignored --nocapture frame_time
```

## To do

None of this is implemented:

- Pointer mode on macOS (it will need platform code), and testing it on Wayland,
  where it uses GPUI's `Window::set_input_region`.
- The global shortcut, returning focus, several displays, hiding the app and the
  tray icon on macOS and Linux, where the app has not been tried yet.
- The mark around the mouse on macOS and Linux.
- Rotating what is selected, bringing it to the front or sending it to the back, and
  copying it to the clipboard.
- Screen capture.

## Publishing a version

1. Raise `version` in `Cargo.toml`, for example to `0.2.0`, and commit it.
2. Tag that commit and push the tag:

   ```sh
   git tag v0.2.0
   git push origin main v0.2.0
   ```

GitHub Actions (`.github/workflows/release.yml`) then checks that the tag matches the
version, runs the tests, builds `gis.exe` and publishes the release with it, in a zip
with the license and this file, and with notes made from the commits. It takes some
minutes; it can be followed in the **Actions** tab. If something fails, nothing is
published: fix it, delete the tag (`git push origin :v0.2.0` and `git tag -d v0.2.0`)
and tag again.

## Developing with AI agents

GPUI Kit publishes a skill with its component catalog and conventions:

```sh
npx skills add longbridge/gpui-kit
```

See also `AGENTS.md`.

## License

MIT: see [LICENSE](LICENSE).
