# Explaining with an AI

An AI assistant can draw on your screen while it explains something or walks you
through a tutorial: an arrow to the button to click, a box around a field, numbered
steps, a note, or the spotlight on one area. You go on using your apps: what it draws
lets the mouse through.

It works with any assistant that supports [MCP](https://modelcontextprotocol.io), such
as Claude Desktop, Claude Code, Cursor or VS Code. The assistant starts
`gis.exe --mcp`, which talks to it and passes what it asks for to the app. If
gis is not open, it opens it.

**Control from other apps** has to be on in the settings, as it is at first: see
[remote-control.md](remote-control.md).

## Setting it up

Use the full path to `gis.exe`. If you build it yourself, it is in
`target\release`.

**Claude Code**

```powershell
claude mcp add gis -- C:\path\to\gis.exe --mcp
```

**Claude Desktop**: in **Settings > Developer > Edit Config**, add it to
`claude_desktop_config.json` and restart Claude:

```json
{
  "mcpServers": {
    "gis": {
      "command": "C:\\path\\to\\gis.exe",
      "args": ["--mcp"]
    }
  }
}
```

**Other assistants**: a local (stdio) MCP server with that command and the argument
`--mcp`.

## Letting it see the screen

To know where to point, the AI needs to see your screen. Some assistants can already
take screenshots. If yours cannot, turn on **Let AIs see the screen** in the General tab
of the settings: then gis gives it one each time it asks.

What it sees is sent to the company behind the AI, as anything else in the
conversation, so it is off at first. Close what you do not want it to see.

## What the AI can do

| Tool          | What it does                                                   |
| ------------- | -------------------------------------------------------------- |
| `screen_info` | Says which displays there are, where, and their scale          |
| `screenshot`  | Sees a display, if you allow it                                 |
| `point_at`    | An arrow to a point, with a note if it wants                   |
| `highlight`   | A box or an ellipse around an area, with a note if it wants    |
| `step`        | A number in a circle, for the steps of a tutorial              |
| `write`       | A note                                                         |
| `spotlight`   | Darkens everything but an area                                 |
| `clear`       | Erases what it drew                                            |

It draws with the color and width of the toolbar, unless it chooses another color. What
it draws stays until it erases it or goes on to the next step, or until you press
**Clear**. Your undo, eraser and selection leave it alone.

## Ideas to ask for

- "Show me where to change the resolution in this window."
- "Walk me through creating a pivot table, one step at a time, and point at each
  button."
- "Mark the three settings that slow down this game."

## If it does not work

- "Control from other apps is off": turn it on in the settings.
- "gis is not running and could not be started": check the path in the
  configuration of the assistant.
- The marks are a few pixels off: ask it to take a new screenshot. Displays at
  different scales are the hardest case.
