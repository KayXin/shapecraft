# ShapeCraft and AI agents (MCP)

ShapeCraft speaks the [Model Context Protocol](https://modelcontextprotocol.io) over stdio. Everything an agent
does goes through the same commands as the toolbar and shortcuts.

## Start it

```sh
# Headless: an in-process project, no window. `render` returns PNGs.
shapecraft-cli mcp

# Bridged to the running app, so you can watch the agent model:
shapecraft --control 7979 &
shapecraft-cli mcp --connect 127.0.0.1:7979
```

Client configuration (any MCP client):

```json
{ "mcpServers": { "shapecraft": { "command": "shapecraft-cli", "args": ["mcp"] } } }
```

Agent tools that add MCP servers from the command line take the same thing in one line (bridged to the open app;
drop `--connect …` for headless; the first words are your tool's own command). The CLI ships inside the
download: `/Applications/ShapeCraft.app/Contents/MacOS/shapecraft-cli` on a Mac, next to `shapecraft.exe` on
Windows, `~/.local/bin/shapecraft-cli` after the Linux install script.

```sh
<your-agent> mcp add shapecraft -- shapecraft-cli mcp --connect 127.0.0.1:47811
```

## Tools

| Tool | What it does |
|---|---|
| `execute {command, params}` | Any command (`list_commands` shows them). Never opens a dialog. |
| `list_commands {filter?}` | Ids, labels, shortcuts and parameter docs. |
| `inspect {body?, sketch?, faces?}` | Bodies (volume, area, bounds, planar faces with normals), sketches (entities, regions), selection, history. `body` or `sketch` narrows it to one; `faces: false` drops the face lists (a model with engraved text can have thousands). |
| `render {view?, width?, height?}` | A PNG from a standard view, framed to fit. Bridged: the app window. |
| `screenshot` | Bridged only: the whole window as the user sees it. |
| `plugins` | Bridged only: the plugins added (id, name, on/off, what they may do). |
| `plugin_panel {plugin, panel?, values?}` | Bridged only: a plugin's controls and values; `values` sets some first (Generative Render: `prompt`, `model`, `mode`, `exact`, `count`). Menu choices carry their service as `group` and the listed price or "free" as `detail`. |
| `plugin_run {plugin, action, panel?}` | Bridged only: presses a plugin's button and returns its answer and pictures. **A button that costs money waits for the person's Allow in the app** (see below). |

### Spending money needs the person

Some plugin buttons use a paid service on the person's own account (Generative Render with OpenRouter, OpenAI or
Gemini). Those buttons say so (`spends` in the panel: whose account, what it makes, the listed price when known).
When an agent presses one, nothing runs: ShapeCraft shows the person a card, "Allow OpenAI to charge your
account?", with what would be made and the description being sent. **Allow** runs it in the open sheet (with its
progress and Cancel); **Don't Allow**, Esc, or no answer within 10 minutes means nothing was sent or spent.
`plugin_run` waits up to 5 minutes for the answer. There is no way to allow it from the agent's side. Free buttons
(ComfyUI on the same computer) run at once.

Agents should still ask first: with several services and models connected, say which one, how many pictures, and
the listed price, and let the person choose.
| `new_project`, `open_project {path}`, `save_project {path?}`, `export {path}` | Files: projects are folders (`project.json` + a STEP file); export by extension (.step, .stl). |

Resources: `shapecraft://project` (inspect) and `shapecraft://commands`.

## Conventions

Millimeters, Z up. Sketch coordinates are 2D in the sketch's plane: `xy` → (X, Y), `xz` → (X, Z), `yz` → (Y, Z);
a sketch on a face is centred on that face. Each rectangle or circle is a region numbered by its entity index;
a closed chain of lines is one more region. Negative extrude distances cut.

**Sketch axes.** `sketch` returns the plane it made: `origin`, `x` (where u points), `y` (where v points) and
`normal`, all in world coordinates. A sketch on a face lines up with the standard view that looks at it (a top
face reads like the Top view, u along +X). A sketch from `{origin, normal}` uses this fixed frame unless you pass
`x_dir` (any vector not along the normal; u points that way):

| Normal | u | v |
|---|---|---|
| −Y (front) | +X | +Z |
| +Y (back) | −X | +Z |
| +X (right) | +Y | +Z |
| −X (left) | −Y | +Z |
| +Z (top) | −Y | +X |
| −Z (bottom) | +Y | +X |

**Regions.** Each region in `inspect` has `holes` (how many) and `inside` (the region whose hole it fills, else
null). Letters with counters ("o", "d", "e") come out as the letter with a hole plus the counter, which is
`inside` the letter: extrude the regions whose `inside` is null to get solid lettering. Two nested rectangles make
the ring (`holes: 1`) and the middle (`inside`: the ring).

**Which body a cut hits.** A profile on a body's face joins or cuts that body. From a free plane, `result:
"subtract"` cuts every body the solid runs into, and `union` / `intersect` work on the body it overlaps most. The
result lists the changed bodies in `bodies`.

**Other conventions found the hard way:**
- `text` is placed from the left end of its baseline.
- `ui.camera` yaw 0 looks at the front; negative yaw swings toward +X; ±π is the back.
- `sketch_fillet` with no `entities` and nothing picked rounds every corner in the sketch. Pass the entity ids a
  `rectangle` returned to round just that one. Its arcs are held tangent and equal: `fillet_radius {entity, radius}`
  gives them all a new radius in the same corners.
- Environments and materials show only in Visualize: `ui.toggle {"panel": "visualization"}` before capturing.
- 3D printing: `print_check {items?, printer?}` reports support area and volume, long bridges, mid-air starts, thin
  walls, narrow gaps, clearances between bodies and the filament estimate, each body in its print pose.
  `print_orient {body}` ranks ways to lay it down; `print_pose {items, down: [x,y,z]}` (or `reset: true`) sets the
  pose exports use with `print_pose: true` (not a history step: the model doesn't turn). Fixes are steps:
  `print_teardrop {body, all: true}`, `print_base_chamfer {body, distance}`, `print_fit_test {diameter,
  clearances}`. `print_snap_colors` moves colours within a few ΔE of a real spool onto it; `print_printers` and
  `print_spools {color?}` list what they know. `ui.toggle {"panel": "print"}` opens the Print workspace.
- Body names count up and aren't reused, so tool bodies consumed by a boolean leave gaps ("Body 31" with 27
  bodies). Address bodies by `id`, not by name.

## A session

1. `execute sketch {"plane": "xy"}`
2. `execute rectangle {"center": [0, 0], "size": [40, 20]}`
3. `execute extrude {"sketch": 1, "region": 0, "distance": 5}`
4. `inspect` → find the top face (normal `[0, 0, 1]`)
5. `execute sketch {"body": 2, "face": <top>}` then `circle {"center": [0, 0], "radius": 3}`
6. `execute extrude {"sketch": 3, "region": 0, "distance": -5}` (a through-hole)
7. `render`

`crates/mcp/src/tests.rs` runs this session and checks the volume only through MCP.

## Parametric history

Every step keeps the commands it ran (parameters, selection, active sketch). `edit_step {step, params}` changes a
step's parameters and rebuilds the model by replaying the history from an empty document; if any step fails,
nothing changes. `edit_sketch_step {step}` opens a sketch at its step: the History ends there (later steps wait in
`future`, and new curves go into the sketch's step) while the bodies stay as the whole history makes them, following
each edit; leaving the sketch replays the later steps. `inspect` lists the step labels ("Sketch 01", "Extrusion 01").

## Variables

`set_variable {name, value, rename?}` and `delete_variable {name}` keep named values; any numeric parameter can be
an expression string ("depth / 2 + 3 mm") using them, and steps that do rebuild when a variable changes.

## Control channel

`shapecraft --control PORT` accepts JSON lines on 127.0.0.1: `engine.execute {command, params, look?}` (a
`sketch` turns the camera to its plane unless `look` is false, here or in its params; `ui.camera` also stops a
move under way), `engine.commands`,
`ui.screenshot {path}`, `ui.state`, `ui.frames` (frame pacing since the last call: frames, fps, p50/p95/p99/worst ms, over_33ms), `ui.setting {key, value}` (any Preferences value by its settings key), `ui.view {view}`, `ui.camera {target?, yaw?, pitch?, distance?, ortho?, fit?}` (puts the camera there at once; radians), `ui.tour {play: turntable|views|stop}` (goes round the model, or glides through the saved views; moving the view stops it), `ui.tool {tool}`, `ui.press {label}` (presses the left-column button with that label on the next frame, as a click would), `ui.window {w?, h?, x?, y?}` (sizes and places the window, in points), `ui.toggle {panel: items|history|grid|drawings|visualization|help|preferences|nav_presets|variables, tab?}` (tab: the Preferences tab, 0 General, 1 ShapeCraft, 2 Plugins, 3 Sync), `ui.edit {action: copy|paste}` (Edit ▸ Copy / Paste of the selected bodies and planes; paste is in place, unlinked), `ui.drawing {id}`, `ui.history_step {step}`, `ui.capture {path}`, `ui.draw_tool {index: 0 line length, 1 point-to-point, 2 radius, 3 diameter, 4 centerline, 5 center mark, 6 note, 7 point-to-line, 8 line-to-line, 9 line angle, 10 3-point angle, 11 arc angle, 12 2-line centerline, 13 2-point circular centerline, 14 3-point circular centerline, 15 intersection mark}`, `project.new`,
`project.open {path}`, `project.save`, `project.home`, `project.list {folder?}`, `project.new_folder {path?}`,
`project.rename {path, name}`, `project.duplicate {path}`, `project.delete {path}` (moves it to `.Recently Deleted`). Replies are `{"id", "result"}` or `{"id", "error"}`.

## Recording a build

The running app records itself: call `ui.capture {path}` (the 3D view) or `ui.screenshot {path}` (the whole
window) after each step, numbering the files, then join them with ffmpeg
(`ffmpeg -framerate 4 -i step-%03d.png -pix_fmt yuv420p build.mp4`). Set the camera with `ui.camera` and use
`"look": false` on sketches so every frame is framed the same.

## Plugins

The control channel reaches plugins too (`shapecraft --control PORT`, or MCP with `--connect`):

| Method | Params | |
|---|---|---|
| `plugins.list` | | installed plugins, on/off, permissions |
| `plugins.install` | `path` (a `.scplugin`), `sideloaded` | adds it without the confirmation card |
| `plugins.remove` | `id` | |
| `plugins.panel` | `id`, `panel` (default `main`), `values` | sets values, returns the panel JSON |
| `plugins.secret` | `id`, `name`, `value` (null forgets) | |
| `plugins.run` | `id`, `panel`, `action`, `capture` (bool, default: what the button says), `wait` (default true) | runs an action with the panel's values; returns its answer and the pictures it made. A paid button answers `{"needs_approval": {"request", "with", "what", "estimate"}}` and asks the person on screen |
| `plugins.approval` | `request`, `withdraw` | how a paid request is going: `waiting`, `denied` (`reason`), `running` (`progress`, `message`), `done` (`answer`, `results`), `failed` (`error`); `withdraw: true` takes back one still waiting |
| `plugins.open` | | presses Visualization's Generative Render button |
| `plugins.browse`, `plugins.select`, `plugins.offer`, `plugins.close` | | Preferences ▸ Plugins states and the cards, for looking at them offscreen |
