//! The tablet's touch model for a touch screen the app draws on itself (the Android app): winit's touches go through
//! the same `Router` as the page's, so a finger taps, long-presses, turns, pans and pinches as it does on the tablet,
//! and the screen is scaled so the interface fits, as the page scales it.

use std::time::Instant;

use egui::{Event, RawInput, TouchPhase};

use super::session::{FINGER_REACH, MIN_SIZE, PEN_REACH, TOUCH_ZOOM};
use super::touch::{Device, Kind, Nav, Router};
use crate::workspace::Workspace;

/// What a pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerTool {
    Finger,
    /// A stylus (its eraser end too): a precise mouse that can hover.
    Pen,
    Mouse,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
    /// Moving without touching (a pen above the glass, a mouse with no button held).
    Hover,
    /// The pen left hover range, or the mouse the window.
    Leave,
    /// A scroll wheel, in lines (x, y).
    Scroll(egui::Vec2),
}

/// One pointer event from the platform, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub tool: PointerTool,
    pub id: i64,
    pub phase: PointerPhase,
    pub pos: egui::Pos2,
    /// For a pen or mouse: 0 primary, 1 middle, 2 secondary (the pen's barrel button is secondary).
    pub button: u8,
}

#[derive(Default)]
pub struct NativeTouch {
    router: Router,
}

impl NativeTouch {
    /// Before a frame: the screen's pointers become the router's clicks and drags, and finger gestures turn into
    /// view changes on the workspace. `pointers` are the platform's own records with their tool (pen, finger, mouse);
    /// without them (None) winit's touches are taken as fingers. Either way the pointer events winit made up from the
    /// first finger are dropped.
    pub fn input(&mut self, raw: &mut RawInput, pointers: Option<Vec<Pointer>>, ws: Option<&mut Workspace>) {
        let now = Instant::now();
        let mut rest = Vec::with_capacity(raw.events.len());
        let from_platform = pointers.is_some();
        for ev in raw.events.drain(..) {
            match ev {
                Event::Touch { id, phase, pos, .. } if !from_platform => {
                    let kind = match phase {
                        TouchPhase::Start => Kind::Down,
                        TouchPhase::Move => Kind::Move,
                        TouchPhase::End => Kind::Up,
                        TouchPhase::Cancel => Kind::Cancel,
                    };
                    self.router.pointer(kind, Device::Touch, id.0 as i64, pos, 0, now);
                }
                Event::Touch { .. } | Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone => {}
                Event::MouseWheel { .. } if from_platform => {}
                other => {
                    // Shift- or Ctrl-clicks with a keyboard: the router's clicks carry the keys held.
                    if let Event::Key { modifiers, .. } = &other {
                        self.router.mods = *modifiers;
                    }
                    rest.push(other);
                }
            }
        }
        for p in pointers.unwrap_or_default() {
            if let PointerPhase::Scroll(delta) = p.phase {
                rest.push(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta,
                    phase: TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: self.router.mods,
                });
            } else {
                self.feed(p, now);
            }
        }
        let events = self.route(now, ws);
        rest.extend(events);
        raw.events = rest;
    }

    fn feed(&mut self, p: Pointer, now: Instant) {
        let device = match p.tool {
            PointerTool::Finger => Device::Touch,
            PointerTool::Pen => Device::Pen,
            PointerTool::Mouse => Device::Mouse,
        };
        let kind = match p.phase {
            PointerPhase::Down => Kind::Down,
            PointerPhase::Move => Kind::Move,
            PointerPhase::Up => Kind::Up,
            PointerPhase::Cancel => Kind::Cancel,
            PointerPhase::Hover => Kind::Hover,
            PointerPhase::Leave => Kind::Leave,
            PointerPhase::Scroll(_) => return,
        };
        self.router.pointer(kind, device, p.id, p.pos, p.button, now);
    }

    /// On a desktop with a touch screen or a pen beside the mouse (Linux): the mouse's events are its own and stay, and
    /// `pointers` (fingers and pens only) become the router's. The mouse takes over when it's used again.
    pub fn input_beside_mouse(&mut self, raw: &mut RawInput, pointers: Vec<Pointer>, mut ws: Option<&mut Workspace>) {
        let now = Instant::now();
        for e in &raw.events {
            if let Event::ModifiersChanged(m) | Event::Key { modifiers: m, .. } | Event::PointerButton { modifiers: m, .. } = e {
                self.router.mods = *m;
            }
        }
        let mouse = |e: &Event| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. } | Event::MouseWheel { .. });
        if pointers.is_empty() && raw.events.iter().any(mouse) {
            self.router.mouse_used();
        }
        // A keyboard in use needs no numpad beside it.
        if raw.events.iter().any(|e| matches!(e, Event::Key { .. }))
            && let Some(ws) = ws.as_deref_mut()
        {
            ws.typed_at = Some(ws.now);
        }
        for p in pointers {
            self.feed(p, now);
        }
        // Nothing but fingers: a finger held still is the right-click too.
        self.router.hold_menu = !super::pen_seen();
        let events = self.route(now, ws);
        raw.events.extend(events);
    }

    /// The router's events for this frame; its view changes go to the workspace.
    fn route(&mut self, now: Instant, ws: Option<&mut Workspace>) -> Vec<Event> {
        self.router.tick(now);
        let (events, nav) = self.router.take();
        if let Some(ws) = ws {
            ws.touch_drag = self.router.finger;
            ws.finger_nav = self.router.device == Device::Touch;
            ws.pen_input = self.router.device == Device::Pen;
            if ws.pen_input {
                super::mark_pen_seen();
            }
            ws.pen_held = self.router.pen_held;
            ws.pick_slop = match self.router.device {
                Device::Mouse => 1.0,
                Device::Pen => PEN_REACH,
                Device::Touch => FINGER_REACH,
            };
            for n in nav {
                match n {
                    Nav::Pan(d) => ws.touch_pan(d),
                    Nav::Zoom(f, at) => ws.touch_zoom(f, at),
                }
            }
        }
        events
    }

    /// The pointer used last: the pen, a finger or a mouse.
    pub fn last_tool(&self) -> PointerTool {
        match self.router.device {
            Device::Touch => PointerTool::Finger,
            Device::Pen => PointerTool::Pen,
            Device::Mouse => PointerTool::Mouse,
        }
    }

    /// After a frame: tells the router what the finger was over, and asks for the frames a pending gesture needs.
    pub fn after_frame(&mut self, ctx: &egui::Context, over_view: bool) {
        self.router.after_frame(over_view, ctx.dragged_id().is_some());
        // The next frame at once: a timed repaint doesn't wake the iPhone app, so a Pencil held still (an Area
        // Selection's long press) would never time out.
        if self.router.busy() {
            ctx.request_repaint();
        }
    }

    /// The zoom that gives the interface at least `MIN_SIZE` points on this screen, and makes it up to `TOUCH_ZOOM`
    /// bigger where there's room, as the tablet page scales it: from the window's pixels and the system's own pixels
    /// per point.
    pub fn fit_zoom(ctx: &egui::Context) -> Option<f32> {
        let native = ctx.native_pixels_per_point().filter(|p| p.is_finite() && *p > 0.0)?;
        let natural = ctx.content_rect().size() * ctx.pixels_per_point() / native;
        if !(natural.x > 1.0 && natural.y > 1.0) {
            return None;
        }
        Some(chosen(natural.x, natural.y))
    }

    /// The same zoom for a safe area of this many system points, for platforms whose window sizes reach egui
    /// already divided by the zoom while the safe-area insets don't (iOS): measured that way, the zoom can't feed
    /// back into itself.
    pub fn fit_zoom_for(w: f32, h: f32) -> Option<f32> {
        (w > 1.0 && h > 1.0).then(|| chosen(w, h))
    }

    /// Preferences' Interface Size and Same Size Upright and Sideways (#130), read by the zoom above.
    pub fn set_interface_size(s: &crate::settings::Settings) {
        let pct = s.interface_size.trim_end_matches('%').parse::<f32>().unwrap_or(100.0).clamp(50.0, 200.0);
        SIZE.store((pct / 100.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
        SAME.store(s.same_size_both_ways, std::sync::atomic::Ordering::Relaxed);
    }
}

static SIZE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);
static SAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The zoom with the user's size on it: optionally the smaller of upright and sideways, then scaled.
fn chosen(w: f32, h: f32) -> f32 {
    sized(w, h, f32::from_bits(SIZE.load(std::sync::atomic::Ordering::Relaxed)), SAME.load(std::sync::atomic::Ordering::Relaxed))
}

fn sized(w: f32, h: f32, size: f32, same: bool) -> f32 {
    let z = if same { fit(w, h).min(fit(h, w)) } else { fit(w, h) };
    z * size
}

/// The zoom for a screen of this many natural points.
fn fit(w: f32, h: f32) -> f32 {
    1.0 / (MIN_SIZE[0] / w).max(MIN_SIZE[1] / h).max(1.0 / TOUCH_ZOOM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_screens_keep_their_size_and_phones_shrink_to_fit() {
        // A Galaxy Tab sideways (1280 × 800 dp): an iPad point is 1.21 dp, still 1058 × 661 points.
        assert!((fit(1280.0, 800.0) - TOUCH_ZOOM).abs() < 1e-6);
        // Just over the minimum: only as much bigger as still leaves 1000 points.
        assert!((1100.0 / fit(1100.0, 900.0) - 1000.0).abs() < 1e-3);
        // A phone held sideways: 640 points tall.
        assert!((411.0 / fit(914.0, 411.0) - 640.0).abs() < 1e-3);
        // Upright: 1000 points wide.
        assert!((411.0 / fit(411.0, 914.0) - 1000.0).abs() < 1e-3);
    }

    #[test]
    fn the_interface_size_scales_and_can_match_upright() {
        // #130: a 1280 × 800 dp tablet is bigger sideways (1.21) than upright (0.8).
        assert!((sized(1280.0, 800.0, 1.0, false) - TOUCH_ZOOM).abs() < 1e-6);
        assert!((sized(1280.0, 800.0, 1.0, true) - sized(800.0, 1280.0, 1.0, false)).abs() < 1e-6);
        assert!((sized(800.0, 1280.0, 1.0, true) - sized(800.0, 1280.0, 1.0, false)).abs() < 1e-6);
        assert!((sized(1280.0, 800.0, 0.8, false) - TOUCH_ZOOM * 0.8).abs() < 1e-6);
    }

    #[test]
    fn a_mouse_beside_the_pen_stays_the_mouse() {
        let mut t = NativeTouch::default();
        let at = egui::pos2(100.0, 200.0);
        let pen = |phase, button| Pointer { tool: PointerTool::Pen, id: 1, phase, pos: at, button };
        let mut raw = RawInput::default();
        t.input_beside_mouse(&mut raw, vec![pen(PointerPhase::Hover, 0), pen(PointerPhase::Down, 0), pen(PointerPhase::Up, 0)], None);
        let pressed = |e: &Event| matches!(e, Event::PointerButton { pressed: true, button: egui::PointerButton::Primary, .. });
        assert!(raw.events.iter().any(pressed));
        assert_eq!(t.last_tool(), PointerTool::Pen);
        // A mouse move reaches the app as it came, once, and picks with a mouse's reach again.
        let mut raw = RawInput { events: vec![Event::PointerMoved(at)], ..Default::default() };
        t.input_beside_mouse(&mut raw, Vec::new(), None);
        assert_eq!(raw.events, [Event::PointerMoved(at)]);
        assert_eq!(t.last_tool(), PointerTool::Mouse);
    }

    #[test]
    fn a_tap_is_a_click_and_winit_pointer_events_are_dropped() {
        let mut t = NativeTouch::default();
        let at = egui::pos2(100.0, 200.0);
        let touch = |phase| Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(7), phase, pos: at, force: None };
        let mut raw = RawInput { events: vec![touch(TouchPhase::Start), Event::PointerMoved(at)], ..Default::default() };
        t.input(&mut raw, None, None);
        let mut seen = raw.events.clone();
        let mut raw = RawInput { events: vec![touch(TouchPhase::End)], ..Default::default() };
        t.input(&mut raw, None, None);
        seen.extend(raw.events.clone());
        for _ in 0..3 {
            let mut raw = RawInput::default();
            t.input(&mut raw, None, None);
            seen.extend(raw.events);
        }
        let presses: Vec<bool> = seen
            .iter()
            .filter_map(|e| match e {
                Event::PointerButton { button: egui::PointerButton::Primary, pressed, pos, .. } if *pos == at => Some(*pressed),
                _ => None,
            })
            .collect();
        assert_eq!(presses, [true, false], "{seen:?}");
        assert!(!seen.iter().any(|e| matches!(e, Event::Touch { .. })));
    }

    #[test]
    fn a_pen_stroke_is_a_mouse_drag_and_fingers_from_the_platform_still_tap() {
        let mut t = NativeTouch::default();
        let p = |phase, x: f32, tool| Pointer { tool, id: 1, phase, pos: egui::pos2(x, 50.0), button: 0 };
        let mut seen = Vec::new();
        for batch in [
            vec![p(PointerPhase::Hover, 10.0, PointerTool::Pen)],
            vec![p(PointerPhase::Down, 10.0, PointerTool::Pen)],
            vec![p(PointerPhase::Move, 40.0, PointerTool::Pen)],
            vec![p(PointerPhase::Up, 40.0, PointerTool::Pen)],
        ] {
            // A finger winit also reported is ignored when the platform's own records come in.
            let ghost = Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(9),
                phase: TouchPhase::Start,
                pos: egui::pos2(500.0, 500.0),
                force: None,
            };
            let mut raw = RawInput { events: vec![ghost], ..Default::default() };
            t.input(&mut raw, Some(batch), None);
            seen.extend(raw.events);
        }
        assert_eq!(t.last_tool(), PointerTool::Pen);
        let buttons: Vec<(bool, f32)> = seen
            .iter()
            .filter_map(|e| match e {
                Event::PointerButton { pressed, pos, .. } => Some((*pressed, pos.x)),
                _ => None,
            })
            .collect();
        assert_eq!(buttons, [(true, 10.0), (false, 40.0)], "{seen:?}");
        assert!(seen.iter().any(|e| matches!(e, Event::PointerMoved(p) if p.x == 40.0)));
        assert!(!seen.iter().any(|e| matches!(e, Event::PointerButton { pos, .. } if pos.x == 500.0)));
    }
}

/// Extrude on a touch screen, by pen and finger, of imported sketches, faces and regions that go while it runs (a
/// crash on an iPad that was never seen again).
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod extrude_tests {
    use std::sync::Arc;

    use glam::DVec3;
    use serde_json::json;
    use shapecraft_doc::Pick;

    use super::*;
    use crate::workspace::toolbar::{ToolKind, UiAction};
    use crate::workspace::{Tool, Workspace};

    struct Pad {
        ws: Workspace,
        touch: NativeTouch,
        ctx: egui::Context,
    }

    impl Pad {
        fn frame(&mut self, pointers: Vec<Pointer>) {
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1194.0, 834.0)));
            let mut raw = RawInput { screen_rect, ..Default::default() };
            self.touch.input(&mut raw, Some(pointers), Some(&mut self.ws));
            let mut out = self.ctx.run_ui(raw, |ui| self.ws.ui(ui, None));
            out.textures_delta.clear();
            self.touch.after_frame(&self.ctx, true);
        }

        fn stroke(&mut self, tool: PointerTool, from: egui::Pos2, to: egui::Pos2) {
            let p = |phase, pos| Pointer { tool, id: 1, phase, pos, button: 0 };
            self.frame(vec![p(PointerPhase::Down, from)]);
            for k in 1..=5 {
                if from != to {
                    self.frame(vec![p(PointerPhase::Move, from + (to - from) * (k as f32 / 5.0))]);
                }
            }
            self.frame(vec![p(PointerPhase::Up, to)]);
            for _ in 0..3 {
                self.frame(Vec::new());
            }
        }
    }

    /// An imported drawing (a plate with a hole and a letter), an imported solid and a block of its own.
    fn pad(dir: &std::path::Path) -> Pad {
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let kernel = Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let mut s = shapecraft_engine::Session::new(kernel.clone(), "Other");
        s.execute("primitive", &json!({"kind": "cylinder", "at": [60, 0, 0], "diameter": 20, "height": 15})).unwrap();
        s.execute("export_step", &json!({"path": at("part.step")})).unwrap();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><rect width="40" height="20"/><circle cx="20" cy="10" r="5"/></svg>"#;
        std::fs::write(dir.join("plate.svg"), svg).unwrap();
        let mut s = shapecraft_engine::Session::new(kernel, "Pad");
        s.execute("import_file", &json!({"path": at("plate.svg")})).unwrap();
        s.execute("import_file", &json!({"path": at("part.step")})).unwrap();
        s.execute("primitive", &json!({"kind": "box", "at": [0, 60, 0], "length": 20, "width": 20, "height": 10})).unwrap();
        s.selection.clear();
        let ws = Workspace::new(s, crate::settings::Settings::default());
        let mut pad = Pad { ws, touch: NativeTouch::default(), ctx: egui::Context::default() };
        for _ in 0..3 {
            pad.frame(Vec::new());
        }
        pad.ws.anim = None;
        pad.ws.camera.fit(DVec3::new(-20.0, -20.0, 0.0), DVec3::new(70.0, 70.0, 15.0));
        pad.frame(Vec::new());
        pad
    }

    #[test]
    fn extruding_what_goes_away_under_it_never_crashes() {
        let dir = std::env::temp_dir().join(format!("shapecraft-pad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let spots = {
            let p = pad(&dir);
            let s = &p.ws.session;
            let sk = &s.doc.sketches[0];
            let mut spots: Vec<DVec3> = sk.regions().iter().map(|r| sk.plane.to_world(r.centroid)).collect();
            // Beside the hole.
            spots.push(sk.plane.to_world(sk.regions()[0].centroid + glam::DVec2::new(8.0, 0.0)));
            spots.extend([DVec3::new(60.0, 0.0, 15.0), DVec3::new(0.0, 60.0, 10.0)]);
            spots
        };
        let mut pulled = 0;
        for (k, at) in spots.iter().enumerate() {
            for tool in [PointerTool::Pen, PointerTool::Finger] {
                for gone in ["nothing", "undo", "item", "step", "suppress", "face"] {
                    for by in [DVec3::Z * 12.0, DVec3::Z * -40.0] {
                        for when in ["before", "after"] {
                            // Each way in and each depth, with one of the two pointers.
                            if (by.z > 0.0) == (when == "after") || (k % 2 == 0) == (tool == PointerTool::Finger) && k != 3 {
                                continue;
                            }
                            let mut p = pad(&dir);
                            let c = p.ws.to_screen(*at).unwrap();
                            p.stroke(tool, c, c);
                            let Some(pick) = p.ws.session.selection.first().copied() else { continue };
                            p.ws.start_tool(ToolKind::Extrude);
                            p.frame(Vec::new());
                            let steps = p.ws.session.doc.history.len();
                            let go = |p: &mut Pad| {
                                let _ = match gone {
                                    "undo" => p.ws.session.execute("undo", &json!({})),
                                    "item" => p.ws.session.execute("delete", &json!({"items": [pick.item().unwrap().0]})),
                                    "step" => p.ws.session.execute("delete_step", &json!({"step": steps - 1})),
                                    "suppress" => p.ws.session.execute("suppress_step", &json!({"step": 0, "suppressed": true})),
                                    "face" => match pick {
                                        Pick::Face { .. } => {
                                            p.ws.session.selection = vec![pick];
                                            p.ws.session.execute("delete", &json!({}))
                                        }
                                        _ => return,
                                    },
                                    _ => return,
                                };
                            };
                            if when == "before" {
                                go(&mut p);
                                p.frame(Vec::new());
                            }
                            let end = p.ws.to_screen(*at + by).unwrap();
                            p.stroke(tool, c, end);
                            pulled += usize::from(matches!(&p.ws.tool, Tool::Extrude(t) if t.distance != 0.0));
                            if when == "after" {
                                go(&mut p);
                                p.frame(Vec::new());
                                p.stroke(tool, end, c);
                            }
                            p.ws.ui_action(UiAction::ToolDone);
                            p.frame(Vec::new());
                            p.stroke(tool, c, c);
                            let _ = p.ws.session.execute("undo", &json!({}));
                            p.frame(Vec::new());
                            assert!(p.ws.session.doc.bodies.len() <= 6, "spot {k}, {tool:?}, {gone}, {when}");
                        }
                    }
                }
            }
        }
        assert!(pulled > 8, "the arrow was pulled: {pulled}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
