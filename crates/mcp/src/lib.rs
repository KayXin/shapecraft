//! MCP (JSON-RPC 2.0 over stdio) for ShapeCraft.
//!
//! Headless: an in-process project; `render` returns a PNG of it. Bridged (`connect`): every call goes to
//! the running app's control channel, so you can watch the agent model and `screenshot` shows the whole UI.

#![forbid(unsafe_code)]

mod b64;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use shapecraft_doc::project;
use shapecraft_engine::Session;
use shapecraft_kernel::Kernel;
use shapecraft_render::{Camera, Renderer, SceneColors, SceneInput, StandardView};

const PROTOCOL: &str = "2025-06-18";
const SUPPORTED: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const GUIDE: &str = "ShapeCraft is a direct-modeling CAD app. Units are millimeters, Z is up. \
Typical flow: execute sketch {plane:\"xy\"} (or {body, face} to draw on a flat face; inspect lists faces with \
normals) → rectangle {corner:[u,v], opposite:[u,v]} or {center, size}, circle {center, radius}, line {a, b} in \
the sketch's own 2D coordinates (xy: u=X v=Y; xz: u=X v=Z; yz: u=Y v=Z; on a face: centered on the face) → \
extrude {sketch, region, distance} (each rectangle/circle is a region numbered by its index; a closed chain of \
lines is region 4294967295; negative distance cuts; a sketch on a body's face merges into or cuts that body) → \
extrude {body, face, distance} pushes or pulls a flat face → union/subtract/intersect {target, tools} → \
fillet {body, edges?, radius}. Call inspect to check volumes and bounds, and render to look at it.";

enum Backend {
    Local { session: Box<Session>, renderer: Option<Box<Renderer>> },
    Bridge { addr: String, conn: Option<(BufReader<TcpStream>, TcpStream)>, next_id: u64 },
}

pub struct Server {
    backend: Backend,
    kernel: Arc<dyn Kernel>,
}

fn tool(name: &str, description: &str, schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": schema })
}

fn tools(bridged: bool) -> Vec<Value> {
    let mut v = vec![
        tool(
            "execute",
            &format!("Run any ShapeCraft command with JSON params (list_commands shows them). Never opens dialogs. {GUIDE}"),
            json!({ "type": "object", "properties": {
                "command": { "type": "string", "description": "command id, e.g. \"rectangle\"" },
                "params": { "type": "object", "description": "the command's parameters" } },
                "required": ["command"] }),
        ),
        tool(
            "list_commands",
            "The command catalog: ids, labels, shortcuts and parameter docs. `filter` matches part of an id or label.",
            json!({ "type": "object", "properties": { "filter": { "type": "string" } } }),
        ),
        tool(
            "inspect",
            "Describe the project: bodies (volume, area, bounds, planar faces with normals), sketches (entities, regions with holes and nesting), selection, history. `body` or `sketch` narrows it to that one; `faces: false` leaves out the face lists.",
            json!({ "type": "object", "properties": {
                "body": { "type": "integer" }, "sketch": { "type": "integer" }, "faces": { "type": "boolean" } } }),
        ),
        tool(
            "render",
            "A PNG of the model from a standard view (default, front, back, top, bottom, left, right), framed to fit.",
            json!({ "type": "object", "properties": {
                "view": { "type": "string" }, "width": { "type": "integer" }, "height": { "type": "integer" } } }),
        ),
        tool(
            "new_project",
            "Start a new, empty project (the current one is kept on disk if it was saved).",
            json!({ "type": "object", "properties": { "name": { "type": "string" } } }),
        ),
        tool(
            "open_project",
            "Open a project folder (one with project.json).",
            json!({ "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }),
        ),
        tool(
            "save_project",
            "Save the project folder (project.json + a STEP file).",
            json!({ "type": "object", "properties": { "path": { "type": "string" } } }),
        ),
        tool(
            "export",
            "Export bodies to a .step or .stl file (by extension).",
            json!({ "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }),
        ),
    ];
    if bridged {
        v.push(tool("screenshot", "A PNG of the whole app window as the user sees it.", json!({ "type": "object", "properties": {} })));
        v.push(tool(
            "plugins",
            "The plugins added to ShapeCraft (id, name, on/off, what they may do), e.g. generative-render.",
            json!({ "type": "object", "properties": {} }),
        ));
        v.push(tool(
            "plugin_panel",
            "A plugin's panel: its controls (menus with their choices, toggles, text) and the values set now. Pass \
             `values` to change them first (e.g. {\"prompt\": \"…\", \"model\": \"openai:gpt-image-2\", \"count\": \"1\"}). \
             In Generative Render, menu choices are grouped by service; `detail` is the listed price or \"free\" (a \
             model on the person's own computer). A button with `spends` costs the person money. When several \
             services or models are connected, ask the person which to use and how many pictures, unless they already \
             said; never pick a paid one for them.",
            json!({ "type": "object", "properties": {
                "plugin": { "type": "string" },
                "panel": { "type": "string", "description": "default \"main\"" },
                "values": { "type": "object" } },
                "required": ["plugin"] }),
        ));
        v.push(tool(
            "plugin_run",
            "Presses a plugin's button (its `action`, e.g. \"generate\") with the panel's values, and returns the answer \
             and the pictures it made. Buttons that cost money (`spends` in plugin_panel) don't run until the person \
             presses Allow in ShapeCraft; this waits up to 5 minutes for that answer, and Don't Allow (or no answer) \
             means nothing was made or spent. Tell the person what you're about to make, with which service, before \
             calling it.",
            json!({ "type": "object", "properties": {
                "plugin": { "type": "string" },
                "action": { "type": "string" },
                "panel": { "type": "string", "description": "default \"main\"" } },
                "required": ["plugin", "action"] }),
        ));
    }
    v
}

fn text(v: impl ToString) -> Value {
    json!({ "content": [{ "type": "text", "text": v.to_string() }] })
}

fn tool_error(msg: impl ToString) -> Value {
    json!({ "content": [{ "type": "text", "text": msg.to_string() }], "isError": true })
}

fn image(png: &[u8]) -> Value {
    json!({ "content": [{ "type": "image", "data": b64::encode(png), "mimeType": "image/png" }] })
}

fn encode_png(w: u32, h: u32, px: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(px).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn view_named(name: &str) -> StandardView {
    match name {
        "front" => StandardView::Front,
        "back" => StandardView::Back,
        "top" => StandardView::Top,
        "bottom" => StandardView::Bottom,
        "right" => StandardView::Right,
        "left" => StandardView::Left,
        _ => StandardView::Default,
    }
}

impl Server {
    pub fn headless(kernel: Arc<dyn Kernel>) -> Self {
        let session = Box::new(Session::new(kernel.clone(), "Untitled Project"));
        Self { backend: Backend::Local { session, renderer: None }, kernel }
    }

    /// Bridges to a running app's control channel (`shapecraft --control PORT`).
    pub fn bridge(kernel: Arc<dyn Kernel>, addr: impl Into<String>) -> Self {
        Self { backend: Backend::Bridge { addr: addr.into(), conn: None, next_id: 1 }, kernel }
    }

    /// Serves until the input closes. Bridged, a plugin run (which can take minutes) is answered on a thread and a
    /// connection of its own, so other calls, more runs among them, go on meanwhile.
    pub fn run(&mut self, input: impl BufRead, output: impl Write + Send + 'static) -> std::io::Result<()> {
        fn say(output: &std::sync::Mutex<impl Write>, reply: Value) -> std::io::Result<()> {
            let mut out = output.lock().map_err(|_| std::io::Error::other("output lock"))?;
            writeln!(out, "{reply}")?;
            out.flush()
        }
        let output = Arc::new(std::sync::Mutex::new(output));
        let mut running = Vec::new();
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(mut side) = self.beside(&line) {
                let output = output.clone();
                running.retain(|h: &std::thread::JoinHandle<()>| !h.is_finished());
                running.push(std::thread::spawn(move || {
                    if let Some(reply) = side.handle_line(&line) {
                        let _ = say(&output, reply);
                    }
                }));
                continue;
            }
            if let Some(reply) = self.handle_line(&line) {
                say(&output, reply)?;
            }
        }
        for h in running {
            let _ = h.join();
        }
        Ok(())
    }

    /// A server of its own for `line` when it's a plugin run on a bridge, to answer beside the others.
    fn beside(&self, line: &str) -> Option<Server> {
        let Backend::Bridge { addr, .. } = &self.backend else { return None };
        let msg: Value = serde_json::from_str(line).ok()?;
        let long = msg.get("method").and_then(Value::as_str) == Some("tools/call")
            && msg.pointer("/params/name").and_then(Value::as_str) == Some("plugin_run")
            && msg.get("id").is_some();
        long.then(|| Server::bridge(self.kernel.clone(), addr.clone()))
    }

    /// One JSON-RPC message in, maybe one out (notifications get no reply).
    pub fn handle_line(&mut self, line: &str) -> Option<Value> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let id = id?; // notifications (no id) need no reply
        let result = match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL);
                let version = if SUPPORTED.contains(&asked) { asked } else { PROTOCOL };
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {}, "resources": {} },
                    "serverInfo": { "name": "shapecraft", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": GUIDE,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools(matches!(self.backend, Backend::Bridge { .. })) })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                if !args.is_object() {
                    Err((-32602, "arguments must be an object".to_string()))
                } else if !tools(true).iter().any(|t| t["name"] == name) {
                    Err((-32602, format!("unknown tool '{name}'")))
                } else {
                    Ok(self.call(name, &args))
                }
            }
            "resources/list" => Ok(json!({ "resources": [
                { "uri": "shapecraft://project", "name": "project", "description": "inspect output", "mimeType": "application/json" },
                { "uri": "shapecraft://commands", "name": "commands", "description": "command catalog", "mimeType": "application/json" },
            ] })),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                let body = match uri {
                    "shapecraft://project" => self.exec("inspect", json!({})),
                    "shapecraft://commands" => Ok(self.commands("")),
                    _ => Err(format!("unknown resource {uri}")),
                };
                match body {
                    Ok(v) => Ok(json!({ "contents": [{ "uri": uri, "mimeType": "application/json", "text": v.to_string() }] })),
                    Err(e) => Err((-32602, e)),
                }
            }
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
        })
    }

    fn call(&mut self, name: &str, args: &Value) -> Value {
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
        let out = match name {
            "execute" => match s("command") {
                Some(c) => self.exec(&c, args.get("params").cloned().unwrap_or(json!({}))).map(text),
                None => Err("'command' is required".into()),
            },
            "list_commands" => Ok(text(self.commands(&s("filter").unwrap_or_default()))),
            "inspect" => {
                let mut p = serde_json::Map::new();
                for k in ["body", "sketch", "faces"] {
                    if let Some(v) = args.get(k) {
                        p.insert(k.into(), v.clone());
                    }
                }
                self.exec("inspect", Value::Object(p))
            }
            .map(|v| text(serde_json::to_string_pretty(&v).unwrap_or_default())),
            "render" => {
                let w = args.get("width").and_then(Value::as_u64).unwrap_or(1200).clamp(64, 4096) as u32;
                let h = args.get("height").and_then(Value::as_u64).unwrap_or(800).clamp(64, 4096) as u32;
                self.render(&s("view").unwrap_or_default(), (w, h)).map(|png| image(&png))
            }
            "screenshot" => self.screenshot().map(|png| image(&png)),
            "plugins" => self.control("plugins.list", json!({})).map(|v| text(serde_json::to_string_pretty(&v).unwrap_or_default())),
            "plugin_panel" => match s("plugin") {
                Some(id) => self.plugin_panel(&id, &s("panel").unwrap_or_default(), args.get("values").cloned()),
                None => Err("'plugin' is required".into()),
            },
            "plugin_run" => match (s("plugin"), s("action")) {
                (Some(id), Some(action)) => self.plugin_run(&id, &s("panel").unwrap_or_default(), &action),
                _ => Err("'plugin' and 'action' are required".into()),
            },
            "new_project" => self.new_project(s("name")).map(|_| text("new project")),
            "open_project" => match s("path") {
                Some(p) => self.open_project(&p).map(|_| text(format!("opened {p}"))),
                None => Err("'path' is required".into()),
            },
            "save_project" => {
                let params = s("path").map(|p| json!({ "path": p })).unwrap_or(json!({}));
                self.exec("save", params).map(text)
            }
            "export" => match s("path") {
                Some(p) if p.to_ascii_lowercase().ends_with(".stl") => self.exec("export_stl", json!({ "path": p })).map(text),
                Some(p) => self.exec("export_step", json!({ "path": p })).map(text),
                None => Err("'path' is required".into()),
            },
            _ => Err(format!("unknown tool '{name}'")),
        };
        out.unwrap_or_else(tool_error)
    }

    fn commands(&mut self, filter: &str) -> Value {
        let f = filter.to_lowercase();
        Value::Array(
            shapecraft_engine::registry()
                .iter()
                .filter(|c| f.is_empty() || c.id.contains(&f) || c.label.to_lowercase().contains(&f))
                .map(|c| json!({ "id": c.id, "label": c.label, "shortcut": c.shortcut, "help": c.help, "params": c.params }))
                .collect(),
        )
    }

    fn exec(&mut self, command: &str, params: Value) -> Result<Value, String> {
        match &mut self.backend {
            Backend::Local { session, .. } => session.execute(command, &params).map(|o| o.value).map_err(|e| e.to_string()),
            Backend::Bridge { .. } => self.control("engine.execute", json!({ "command": command, "params": params })),
        }
    }

    fn control(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let Backend::Bridge { addr, conn, next_id } = &mut self.backend else { return Err("not bridged".into()) };
        if conn.is_none() {
            let stream = TcpStream::connect(addr.as_str())
                .map_err(|e| format!("can't reach ShapeCraft at {addr} ({e}); start it with `shapecraft --control PORT`"))?;
            let reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
            *conn = Some((reader, stream));
        }
        let id = *next_id;
        *next_id += 1;
        let req = json!({ "id": id, "method": method, "params": params });
        let result = (|| {
            let (reader, stream) = conn.as_mut().ok_or("no connection")?;
            writeln!(stream, "{req}").map_err(|e| e.to_string())?;
            let mut line = String::new();
            reader.read_line(&mut line).map_err(|e| e.to_string())?;
            if line.is_empty() {
                return Err("ShapeCraft closed the connection".to_string());
            }
            let reply: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
            match reply.get("error") {
                Some(e) if !e.is_null() => Err(e.as_str().map(str::to_string).unwrap_or_else(|| e.to_string())),
                _ => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
            }
        })();
        if result.as_ref().is_err_and(|e| e.contains("closed") || e.contains("Broken pipe")) {
            *conn = None;
        }
        result
    }

    fn render(&mut self, view: &str, size: (u32, u32)) -> Result<Vec<u8>, String> {
        match &mut self.backend {
            Backend::Local { session, renderer } => {
                if renderer.is_none() {
                    *renderer = Some(Box::new(Renderer::headless().map_err(|e| e.to_string())?));
                }
                let r = renderer.as_mut().ok_or("no renderer")?;
                let mut camera = Camera::default();
                if let Some((min, max)) = session.doc.bounds() {
                    camera.fit(min, max);
                }
                let camera = Camera::standard(view_named(view), camera.target, camera.distance);
                // Agents want to see the part, not the selection highlight.
                let scene = SceneInput {
                    doc: &session.doc,
                    selection: &[],
                    hover: None,
                    active_sketch: session.active_sketch,
                    plane_tiles: &[],
                    overlays: &[],
                    colors: SceneColors::default(),
                    show_axes: true,
                    show_edges: true,
                    show_hidden_edges: false,
                    show_decals: true,
                    grid: session.active_sketch().map(|s| s.plane),
                    grid_step: None,
                    display: Default::default(),
                    section: None,
                    presentation: false,
                    backdrop: shapecraft_render::Rgba::hex(0x101010),
                    shadow: 0.0,
                    ghosts: &[],
                    tints: &[],
                    drawn: &[],
                    defined: &[],
                    boxing: false,
                    bare: false,
                };
                r.render(&scene, &camera, size).map_err(|e| e.to_string())?;
                let (w, h, px) = r.read_pixels().map_err(|e| e.to_string())?;
                encode_png(w, h, &px)
            }
            Backend::Bridge { .. } => {
                self.control("ui.view", json!({ "view": if view.is_empty() { "default" } else { view } }))?;
                std::thread::sleep(std::time::Duration::from_millis(450));
                self.screenshot()
            }
        }
    }

    fn plugin_panel(&mut self, id: &str, panel: &str, values: Option<Value>) -> Result<Value, String> {
        let mut p = json!({ "id": id, "panel": if panel.is_empty() { "main" } else { panel } });
        if let Some(v) = values.filter(Value::is_object) {
            p["values"] = v;
        }
        let out = self.control("plugins.panel", p)?;
        Ok(text(serde_json::to_string_pretty(&out).unwrap_or_default()))
    }

    /// Runs a button. A paid one waits for the person's answer on screen (polling `plugins.approval`), then for the
    /// pictures; a run that's still going when this gives up keeps going in the app.
    fn plugin_run(&mut self, id: &str, panel: &str, action: &str) -> Result<Value, String> {
        let panel = if panel.is_empty() { "main" } else { panel };
        // `poll`: the app answers at once and runs it beside anything else (an older app ignores it and waits).
        let first = self.control("plugins.run", json!({ "id": id, "panel": panel, "action": action, "wait": true, "poll": true }))?;
        let Some(ask) = first.get("needs_approval").or_else(|| first.get("started")).cloned() else {
            return Ok(self.run_result(&first));
        };
        let request = ask.get("request").and_then(Value::as_u64).ok_or("no request number")?;
        let start = std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let st = self.control("plugins.approval", json!({ "request": request }))?;
            match st.get("state").and_then(Value::as_str).unwrap_or("") {
                "waiting" if start.elapsed().as_secs() >= 300 => {
                    let _ = self.control("plugins.approval", json!({ "request": request, "withdraw": true }));
                    return Err("The person didn't answer in ShapeCraft within 5 minutes, so nothing was made or spent.".into());
                }
                "waiting" => {}
                "running" => {
                    if start.elapsed().as_secs() >= 900 {
                        return Ok(text(format!(
                            "Allowed and still working after 15 minutes; the pictures will appear in ShapeCraft (request {request})."
                        )));
                    }
                }
                "denied" => {
                    return Err(st.get("reason").and_then(Value::as_str).unwrap_or("Not allowed; nothing was spent.").to_string());
                }
                "failed" => {
                    return Err(st.get("error").and_then(Value::as_str).unwrap_or("it failed").to_string());
                }
                _ => return Ok(self.run_result(&st)),
            }
        }
    }

    /// The plugin's answer, the files it made, and the pictures themselves (up to 4, when small enough to send).
    fn run_result(&self, out: &Value) -> Value {
        let results: Vec<String> = out
            .get("results")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let message = out.pointer("/answer/message").and_then(Value::as_str).unwrap_or("Done.");
        let mut content = vec![json!({ "type": "text", "text": format!("{message}\n{}", results.join("\n")) })];
        for path in results.iter().take(4) {
            if let Ok(png) = std::fs::read(path)
                && png.len() <= 8 << 20
            {
                content.push(json!({ "type": "image", "data": b64::encode(&png), "mimeType": "image/png" }));
            }
        }
        json!({ "content": content })
    }

    fn screenshot(&mut self) -> Result<Vec<u8>, String> {
        let path = std::env::temp_dir().join(format!("shapecraft-mcp-{}.png", std::process::id()));
        self.control("ui.screenshot", json!({ "path": path }))?;
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&path);
        Ok(bytes)
    }

    fn new_project(&mut self, name: Option<String>) -> Result<(), String> {
        match &mut self.backend {
            Backend::Local { session, .. } => {
                **session = Session::new(self.kernel.clone(), name.as_deref().unwrap_or("Untitled Project"));
                Ok(())
            }
            Backend::Bridge { .. } => self.control("project.new", json!({})).map(|_| ()),
        }
    }

    fn open_project(&mut self, path: &str) -> Result<(), String> {
        match &mut self.backend {
            Backend::Local { session, .. } => {
                let doc = project::load(self.kernel.as_ref(), &PathBuf::from(path)).map_err(|e| e.to_string())?;
                **session = Session::with_document(self.kernel.clone(), doc, Some(PathBuf::from(path)));
                Ok(())
            }
            Backend::Bridge { .. } => self.control("project.open", json!({ "path": path })).map(|_| ()),
        }
    }
}

#[cfg(test)]
mod tests;
