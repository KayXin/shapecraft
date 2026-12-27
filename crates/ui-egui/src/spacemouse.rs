//! A 3D mouse (3Dconnexion SpaceMouse) moving the view (#191): the device from `shapecraft-spacemouse`, its movement to
//! the camera (`workspace/camera.rs`), its buttons to the commands.

use serde_json::{Value, json};
use shapecraft_spacemouse::{AccessError, Axes, Button, Motion, SpaceMouse, Status};

use crate::workspace::Workspace;
use crate::workspace::toolbar::UiAction;

/// Status text and detail line in Preferences ▸ Input ▸ SpaceMouse when the device couldn't be opened.
pub(crate) fn no_access_copy(why: AccessError) -> (&'static str, &'static str) {
    match why {
        AccessError::InUse if cfg!(target_os = "macos") => (
            "In use by another app",
            "3Dconnexion's driver or another app has exclusive hold of it. Quit 3DconnexionHelper (or stop 3DxWare), then try again.",
        ),
        AccessError::InUse => {
            ("In use by another app", "Another app has exclusive hold of it. Close that app or 3Dconnexion's driver, then try again.")
        }
        AccessError::Permission if cfg!(target_os = "linux") => (
            "Can't be read",
            "It's plugged in, but this account may not read it. docs/3d-mouse.md on ShapeCraft's GitHub page has the one-time fix.",
        ),
        AccessError::Permission if cfg!(target_os = "macos") => (
            "Can't be read",
            "It's plugged in, but macOS didn't let ShapeCraft read it. In System Settings ▸ Privacy & Security ▸ Input Monitoring, remove ShapeCraft (−), add it back (+), and restart ShapeCraft.",
        ),
        AccessError::Permission => {
            ("Can't be read", "It's plugged in, but Windows didn't let ShapeCraft read it. Unplug it and plug it in again.")
        }
        AccessError::Other => {
            ("Can't be read", "It's plugged in, but the system wouldn't open it. Unplug it and plug it in again, or check shapecraft.log.")
        }
    }
}

/// How often a zoom in looks for what it's closing in on.
const AIM_EVERY_S: f64 = 0.25;

/// A script can't hold the puck longer than this.
const MAX_HOLD_S: f64 = 60.0;

/// This computer can have one: not the phones and tablets, nor their pages.
pub(crate) fn supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows", target_os = "linux")) && !crate::tablet::touch_ui()
}

fn status_key() -> egui::Id {
    egui::Id::unique("spacemouse-status")
}

/// What Preferences shows, as of this frame.
pub(crate) fn status(ctx: &egui::Context) -> Status {
    ctx.data(|d| d.get_temp(status_key())).unwrap_or_default()
}

pub(crate) struct Puck {
    device: SpaceMouse,
    motion: Motion,
    aimed: f64,
}

impl Puck {
    /// `live` looks for a real one, now and for as long as the app runs.
    pub fn new(ctx: &egui::Context, live: bool) -> Self {
        let ctx = ctx.clone();
        let wake = move || ctx.request_repaint();
        let device = if live { SpaceMouse::start(wake) } else { SpaceMouse::idle(wake) };
        Self { device, motion: Motion::default(), aimed: f64::NEG_INFINITY }
    }

    pub fn listen(&self, on: bool) {
        self.device.listen(on);
    }

    /// Moves the view by what the puck did since the last frame, and asks for the next one while it's still held.
    pub fn frame(&mut self, ctx: &egui::Context, ws: Option<&mut Workspace>) {
        let status = self.device.status();
        ctx.data_mut(|d| d.insert_temp(status_key(), status));
        let input = self.device.poll();
        let now = ctx.input(|i| i.time);
        let step = self.motion.step(&input, now);
        let Some(ws) = ws else { return };
        if let Some(step) = step {
            let aim = now - self.aimed >= AIM_EVERY_S;
            if aim {
                self.aimed = now;
            }
            ws.puck_moves(&step, aim);
            ctx.request_repaint();
        }
        for b in input.pressed {
            match b {
                Button::Fit => ws.ui_action(UiAction::ZoomToFit),
                Button::Views => ws.ui_action(UiAction::ViewsMenu),
                Button::Other(_) => {}
            }
        }
    }

    /// The control channel's `ui.spacemouse`.
    pub fn control(&mut self, params: &Value) -> Result<Value, String> {
        if let Some(bytes) = params.get("report") {
            let bytes: Option<Vec<u8>> =
                bytes.as_array().filter(|b| b.len() <= 64).map(|b| b.iter().filter_map(|v| u8::try_from(v.as_u64()?).ok()).collect());
            self.device.script_report(&bytes.ok_or("'report' is up to 64 bytes")?);
            return Ok(Value::Null);
        }
        if let Some(b) = params.get("button") {
            let button = match b.as_str() {
                Some("fit") => Button::Fit,
                Some("views") => Button::Views,
                _ => return Err("'button' is fit or views".into()),
            };
            self.device.script_press(button);
            return Ok(Value::Null);
        }
        let three = |k: &str| -> Result<[f64; 3], String> {
            let Some(v) = params.get(k) else { return Ok([0.0; 3]) };
            let v: Option<Vec<f64>> = v.as_array().and_then(|a| a.iter().map(Value::as_f64).collect());
            let v: Option<[f64; 3]> = v.and_then(|v| v.try_into().ok());
            v.map(|v| v.map(|x| x.clamp(-1.0, 1.0))).ok_or(format!("'{k}' is three numbers, −1 to 1"))
        };
        let seconds = params.get("seconds").and_then(Value::as_f64).unwrap_or(0.25).clamp(0.0, MAX_HOLD_S);
        self.device.script(Axes { slide: three("slide")?, turn: three("turn")? }, seconds);
        Ok(json!({ "seconds": seconds }))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Shape, pos2, vec2};
    use glam::{DVec2, DVec3};
    use shapecraft_render::{Camera, StandardView};

    use crate::app::{Options, ShapeCraftApp};
    use crate::settings::Settings;

    /// The app offscreen with an empty project open, a frame at a time.
    struct Bench {
        app: ShapeCraftApp,
        ctx: egui::Context,
        now: f64,
        fps: f64,
        focused: bool,
        root: std::path::PathBuf,
        shapes: Vec<egui::epaint::ClippedShape>,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    impl Bench {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("shapecraft-puck-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let opts = Options {
                projects_root: root.clone(),
                control_port: None,
                open: None,
                new_project: true,
                native_menu: false,
                settings_file: None,
                hosted: false,
            };
            let ctx = egui::Context::default();
            let app = ShapeCraftApp::new(std::sync::Arc::new(shapecraft_kernel_occt::OcctKernel::new()), opts, &ctx);
            let mut b = Self { app, ctx, now: 0.0, fps: 60.0, focused: true, root, shapes: vec![] };
            b.run(0.5);
            b
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.now += 1.0 / self.fps;
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0)));
            let input = egui::RawInput { screen_rect, time: Some(self.now), events, focused: self.focused, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| self.app.frame(ui, None));
            out.textures_delta.clear();
            self.shapes = out.shapes;
        }

        fn run(&mut self, seconds: f64) {
            for _ in 0..(seconds * self.fps).round() as usize {
                self.frame(vec![]);
            }
        }

        fn puck(&mut self, params: Value) {
            self.app.control_call("ui.spacemouse", &params).unwrap();
        }

        /// Holds the puck for a while and lets go.
        fn hold(&mut self, slide: [f64; 3], turn: [f64; 3], seconds: f64) {
            self.puck(json!({ "slide": slide, "turn": turn, "seconds": 60.0 }));
            self.run(seconds);
            self.puck(json!({}));
            self.frame(vec![]);
        }

        fn ws(&mut self) -> &mut Workspace {
            self.app.workspace().unwrap()
        }

        fn click(&mut self, at: Pos2) {
            let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            for e in [Event::PointerMoved(at), button(true), button(false)] {
                self.frame(vec![e]);
            }
            self.run(0.5);
        }

        fn find(&self, text: &str) -> Option<Pos2> {
            fn find(s: &Shape, text: &str) -> Option<Pos2> {
                match s {
                    Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
                    Shape::Vec(v) => v.iter().find_map(|s| find(s, text)),
                    _ => None,
                }
            }
            self.shapes.iter().find_map(|s| find(&s.shape, text))
        }
    }

    const SIZE: DVec2 = DVec2::new(1000.0, 800.0);

    fn seen(c: &Camera, p: DVec3) -> DVec2 {
        c.project(p, SIZE).unwrap().0
    }

    /// Each way the puck goes, on its own, and where the model goes: with the hand.
    #[test]
    fn the_model_follows_the_hand() {
        let mut b = Bench::new("axes");
        let was = b.ws().camera;
        // Points of the model: the middle, one near the person, one to the right.
        let (mid, near, right) = (was.target, was.target + was.back() * 20.0, was.target + was.basis().0 * 20.0);
        let mut after = |slide: [f64; 3], turn: [f64; 3]| {
            b.ws().camera = was;
            b.hold(slide, turn, 0.3);
            b.ws().camera
        };
        let on_screen = |c: &Camera, p: DVec3| seen(c, p) - seen(&was, p);
        let still = [0.0; 3];

        for sign in [1.0, -1.0] {
            let c = after([sign, 0.0, 0.0], still);
            let d = on_screen(&c, mid);
            assert!(d.x * sign > 50.0 && d.y.abs() < 1e-6, "pushed sideways: {d:?}");
            assert_eq!((c.yaw, c.pitch, c.distance), (was.yaw, was.pitch, was.distance));

            let c = after([0.0, sign, 0.0], still);
            let d = on_screen(&c, mid);
            assert!(d.y * sign < -50.0 && d.x.abs() < 1e-6, "lifted: {d:?}");

            let c = after([0.0, 0.0, sign], still);
            assert!(on_screen(&c, mid).length() < 1e-6);
            assert!((c.distance / was.distance).ln() * sign < -0.2, "pulled nearer it's bigger: {}", c.distance);

            let c = after(still, [0.0, sign, 0.0]);
            assert!(on_screen(&c, near).x * sign > 20.0, "twisted: {:?}", on_screen(&c, near));
            assert!(on_screen(&c, mid).length() < 1e-6 && c.distance == was.distance, "about the middle of the view");

            let c = after(still, [sign, 0.0, 0.0]);
            assert!(on_screen(&c, near).y * sign > 20.0, "tilted: {:?}", on_screen(&c, near));

            let c = after(still, [0.0, 0.0, sign]);
            assert_eq!(c, was, "the horizon is kept level");
        }
        b.ws().settings.puck_level = false;
        for sign in [1.0, -1.0] {
            b.ws().camera = was;
            b.hold(still, [0.0, 0.0, sign], 0.3);
            let c = b.ws().camera;
            assert!(on_screen(&c, right).y * sign < -20.0, "leant: {:?}", on_screen(&c, right));
            b.ws().camera = was;
            b.hold(still, [0.0, sign, 0.0], 0.3);
            let c = b.ws().camera;
            assert!(on_screen(&c, near).x * sign > 20.0);
            b.ws().camera = was;
            b.hold(still, [sign, 0.0, 0.0], 0.3);
            let c = b.ws().camera;
            assert!(on_screen(&c, near).y * sign > 20.0);
        }
    }

    /// Raw reports as the device sends them, both kinds, all the way to the camera.
    #[test]
    fn reports_reach_the_camera() {
        let mut b = Bench::new("reports");
        let was = b.ws().camera;
        // X 350: right.
        for _ in 0..20 {
            b.puck(json!({ "report": [1, 0x5e, 1, 0, 0, 0, 0] }));
            b.frame(vec![]);
        }
        let c = b.ws().camera;
        assert!(seen(&c, was.target).x > seen(&was, was.target).x + 50.0);
        // The device goes silent without a word: it stops by itself.
        b.run(0.5);
        let stopped = b.ws().camera;
        b.run(0.5);
        assert_eq!(b.ws().camera, stopped);
        b.puck(json!({ "report": [1, 0, 0, 0, 0, 0, 0] }));
        // Rz 350, about the axis pointing down: clockwise seen from above, the near side to the left.
        for _ in 0..20 {
            b.puck(json!({ "report": [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x5e, 1] }));
            b.frame(vec![]);
        }
        let c = b.ws().camera;
        assert!(c.yaw < stopped.yaw - 0.2 && c.target == stopped.target);
        b.puck(json!({ "report": [255, 255] }));
        assert!(b.app.control_call("ui.spacemouse", &json!({ "report": vec![0; 65] })).is_err());
        assert!(b.app.control_call("ui.spacemouse", &json!({ "slide": [1, 2] })).is_err());
        assert!(b.app.control_call("ui.spacemouse", &json!({ "button": "x" })).is_err());
    }

    #[test]
    fn the_same_way_at_any_frame_rate() {
        let mut b = Bench::new("fps");
        let was = b.ws().camera;
        let mut yaws = vec![];
        for fps in [30.0, 60.0, 144.0] {
            b.ws().camera = was;
            b.fps = fps;
            b.hold([0.0; 3], [0.0, 0.7, 0.0], 1.0);
            yaws.push(b.ws().camera.yaw - was.yaw);
        }
        assert!(yaws.iter().all(|y| (y / yaws[1] - 1.0).abs() < 0.04), "{yaws:?}");
    }

    #[test]
    fn it_takes_over_from_a_moving_camera_and_a_running_tool() {
        let mut b = Bench::new("tool");
        b.ws().standard_view(StandardView::Top);
        b.frame(vec![]);
        assert!(b.ws().animating());
        b.hold([1.0, 0.0, 0.0], [0.0; 3], 0.1);
        assert!(!b.ws().animating());

        b.app.control_call("engine.execute", &json!({ "command": "sketch", "params": { "plane": "xy", "look": false } })).unwrap();
        b.ws().start_tool(crate::workspace::toolbar::ToolKind::Rectangle);
        b.run(0.1);
        let at = b.ws().viewport_rect.center();
        for e in [
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            Event::PointerMoved(at + vec2(60.0, 40.0)),
        ] {
            b.frame(vec![e]);
        }
        let (tool, was) = (std::mem::discriminant(&b.ws().tool), b.ws().camera);
        b.hold([0.5, 0.0, 0.3], [0.0; 3], 0.3);
        assert_ne!(b.ws().camera, was, "with the button held and a rectangle half drawn");
        assert_eq!(std::mem::discriminant(&b.ws().tool), tool);
    }

    #[test]
    fn a_flat_view_stays_flat_until_its_turned() {
        let mut b = Bench::new("flat");
        b.ws().camera = Camera::standard(StandardView::Top, DVec3::ZERO, 100.0);
        b.hold([0.9, 0.0, 0.5], [0.1, 0.25, 0.0], 0.5);
        let c = b.ws().camera;
        assert!(c.is_ortho() && c.yaw == 0.0 && c.distance < 100.0);
        b.hold([0.0; 3], [0.0, 0.8, 0.0], 0.2);
        assert!(!b.ws().camera.is_ortho());
        // Always orthographic (field of view 0°): it turns and stays so.
        b.ws().camera = Camera { always_ortho: true, ..Camera::standard(StandardView::Top, DVec3::ZERO, 100.0) };
        b.hold([0.0; 3], [0.0, 0.25, 0.0], 0.5);
        assert!(b.ws().camera.is_ortho() && b.ws().camera.yaw > 0.0);
    }

    /// Leant on for minutes, every way at once, in both projections: the camera keeps to its limits.
    #[test]
    fn it_never_gets_lost() {
        let mut b = Bench::new("limits");
        b.fps = 12.0;
        b.ws().settings.puck_speed = "300%".into();
        for ortho in [false, true] {
            for level in [true, false] {
                b.ws().settings.puck_level = level;
                for s in [1.0, -1.0] {
                    b.ws().camera = Camera { always_ortho: ortho, ..Camera::default() };
                    b.hold([s, s, s], [s, -s, s], 25.0);
                    let c = b.ws().camera;
                    assert!(c.target.is_finite() && (1e-3..=1e7).contains(&c.distance), "{c:?}");
                    assert!(c.yaw.is_finite() && c.pitch.abs() <= 1.5709 && c.roll.is_finite(), "{c:?}");
                }
            }
        }
        let was = b.ws().camera;
        let bad = shapecraft_spacemouse::Step { slide: [f64::NAN; 3], turn: [f64::INFINITY; 3], turning: 1.0 };
        b.ws().puck_moves(&bad, true);
        let c = b.ws().camera;
        assert!(c.target.is_finite() && c.distance.is_finite() && c.yaw.is_finite(), "{was:?} {c:?}");
    }

    #[test]
    fn the_settings_apply() {
        let mut b = Bench::new("settings");
        let was = b.ws().camera;
        let mut go = |set: fn(&mut Settings), slide: [f64; 3], turn: [f64; 3]| {
            let s = &mut b.ws().settings;
            *s = Settings::default();
            set(s);
            b.ws().camera = was;
            b.hold(slide, turn, 0.2);
            b.ws().camera
        };
        let x = |c: Camera| seen(&c, was.target).x - seen(&was, was.target).x;
        let push = [1.0, 0.0, 0.0];
        let normal = x(go(|_| {}, push, [0.0; 3]));
        assert!((x(go(|s| s.puck_speed = "200%".into(), push, [0.0; 3])) / normal - 2.0).abs() < 0.01);
        assert!((x(go(|s| s.puck_speed = "50%".into(), push, [0.0; 3])) / normal - 0.5).abs() < 0.01);
        assert!((x(go(|s| s.puck_speed = "nonsense".into(), push, [0.0; 3])) / normal - 1.0).abs() < 0.01);
        assert!((x(go(|s| s.puck_invert_pan = true, push, [0.0; 3])) / normal + 1.0).abs() < 0.01);
        assert!(go(|s| s.puck_invert_zoom = true, [0.0, 0.0, 1.0], [0.0; 3]).distance > was.distance);
        assert!(go(|s| s.puck_invert_turn = true, [0.0; 3], [0.0, 1.0, 0.0]).yaw < was.yaw);
        // The mouse's own Invert X / Y leave it alone.
        let c = go(|s| (s.pan_invert_x, s.orbit_invert_x) = (true, true), push, [0.0; 3]);
        assert!((x(c) / normal - 1.0).abs() < 0.01);
    }

    #[test]
    fn the_buttons_fit_and_show_the_views() {
        let mut b = Bench::new("buttons");
        let part = json!({ "command": "primitive", "params": { "kind": "box", "at": [0, 0, 0], "length": 40, "width": 20, "height": 10 } });
        b.app.control_call("engine.execute", &part).unwrap();
        b.ws().session.selection.clear();
        let (lo, hi) = b.ws().session.doc.bounds().unwrap();
        b.ws().camera.target = DVec3::splat(500.0);
        b.puck(json!({ "report": [3, 1, 0] }));
        b.run(1.0);
        assert!(b.ws().camera.target.distance((lo + hi) / 2.0) < 1e-6, "the left one fits");

        b.puck(json!({ "report": [3, 0, 0] }));
        b.puck(json!({ "report": [3, 2, 0] }));
        b.run(0.7);
        assert!(b.find("Nearest Ortho View").is_some(), "the right one opens the View popover");
        // Its rows work from there, and the puck still moves the view under it.
        let top = b.find("Top").unwrap();
        b.click(top);
        b.run(0.5);
        assert_eq!(b.ws().current_view(), Some(StandardView::Top));
        b.puck(json!({ "button": "views" }));
        b.run(0.7);
        assert!(b.find("Nearest Ortho View").is_some());
        b.puck(json!({ "button": "views" }));
        b.run(0.7);
        assert!(b.find("Nearest Ortho View").is_none(), "again closes it");
    }

    /// Nothing moves behind a window, in a name field, on a drawing, with another app in front, or on the home screen.
    #[test]
    fn it_waits_where_theres_nothing_to_move() {
        let mut b = Bench::new("waits");
        let covers: [(&str, fn(&mut Workspace, bool)); 5] = [
            ("Preferences", |ws, on| ws.prefs_open = on),
            ("Help", |ws, on| ws.help_open = on),
            ("Keyboard Shortcuts", |ws, on| ws.show_shortcuts = on),
            ("the project's name", |ws, on| ws.renaming = on.then(|| (None, "Part".into(), true))),
            ("Calibrate", |ws, on| ws.calibrating = on.then_some((4.0, false))),
        ];
        for (name, cover) in covers {
            cover(b.ws(), true);
            b.run(0.1);
            let was = b.ws().camera;
            b.hold([1.0; 3], [1.0; 3], 0.3);
            b.puck(json!({ "button": "views" }));
            b.run(0.1);
            assert_eq!(b.ws().camera, was, "{name}");
            assert!(b.ws().right_pop.is_none(), "{name}");
            cover(b.ws(), false);
            b.run(0.1);
            b.hold([1.0, 0.0, 0.0], [0.0; 3], 0.1);
            assert_ne!(b.ws().camera, was, "{name} closed");
        }
        b.focused = false;
        b.run(0.1);
        let was = b.ws().camera;
        b.hold([1.0; 3], [1.0; 3], 0.3);
        assert_eq!(b.ws().camera, was, "another window in front");
        b.focused = true;
        b.run(0.1);
        assert_eq!(b.ws().camera, was, "what it did meanwhile is forgotten");

        b.app.control_call("project.home", &Value::Null).unwrap();
        b.run(0.1);
        b.hold([1.0; 3], [1.0; 3], 0.2);
        b.puck(json!({ "button": "fit" }));
        b.run(0.1);
        assert!(b.app.workspace().is_none());
    }

    /// Let go, it asks for no more frames.
    #[test]
    fn at_rest_it_costs_nothing() {
        let mut b = Bench::new("rest");
        b.run(3.0);
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = asked.clone();
        b.ctx.set_request_repaint_callback(move |_| {
            n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        let count = || asked.swap(0, std::sync::atomic::Ordering::Relaxed);
        for _ in 0..50 {
            b.puck(json!({ "slide": [0.02, 0.0, 0.0] }));
        }
        assert_eq!(count(), 0, "a hand resting on it");
        b.puck(json!({ "slide": [1.0, 0.0, 0.0], "seconds": 10.0 }));
        assert_eq!(count(), 1);
        b.frame(vec![]);
        assert!(count() > 0, "held, the next frame is asked for");
    }

    /// Preferences ▸ General is longer than its window: the wheel brings its last switch up, and it can be clicked there.
    #[test]
    fn the_last_switch_in_general_can_be_reached() {
        let mut b = Bench::new("prefs-general");
        b.app.control_call("ui.toggle", &json!({ "panel": "preferences", "tab": 0 })).unwrap();
        b.run(1.0);
        let over = b.find("Hide edges where faces join smoothly").unwrap();
        b.frame(vec![Event::PointerMoved(over)]);
        for _ in 0..30 {
            b.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -60.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: egui::MouseWheelSource::Wheel,
            }]);
        }
        b.run(0.5);
        let done = b.find("Done").unwrap();
        let row = b.find("Tutorials show every tool in the column").unwrap();
        assert!(row.y < done.y - 45.0, "{row:?} above {done:?}");
        b.click(pos2(done.x - 2.0, row.y));
        assert!(b.ws().settings.tutorial_full_column);
    }

    /// Clicked in Preferences ▸ Input, and still so after a restart.
    #[test]
    fn preferences_are_shown_and_kept() {
        let mut b = Bench::new("prefs");
        b.app.control_call("ui.toggle", &json!({ "panel": "preferences", "tab": 2 })).unwrap();
        b.run(1.0);
        assert!(b.find("No SpaceMouse found").is_some());
        assert!(b.find("Speed").is_some() && b.find("Keep the horizon level").is_some());
        // Down the page, where the rest of it is.
        let over = b.find("Speed").unwrap();
        b.frame(vec![Event::PointerMoved(over)]);
        for _ in 0..30 {
            b.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -60.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: egui::MouseWheelSource::Wheel,
            }]);
        }
        b.run(0.5);
        let right = b.find("Reverse Zoom Scroll Direction").map(|_| ()).and(b.find("Done")).unwrap().x;
        for (label, on) in [("Keep the horizon level", false), ("Invert Pan", true), ("Invert Zoom", true), ("Invert Rotation", true)] {
            let row = b.find(label).unwrap_or_else(|| panic!("{label}"));
            b.click(pos2(right - 2.0, row.y));
            let s = &b.ws().settings;
            let now = match label {
                "Invert Pan" => s.puck_invert_pan,
                "Invert Zoom" => s.puck_invert_zoom,
                "Invert Rotation" => s.puck_invert_turn,
                _ => s.puck_level,
            };
            assert_eq!(now, on, "{label}");
        }
        b.ws().settings.puck_speed = "150%".into();
        let path = b.root.join("settings.json");
        b.ws().settings.save(&path).unwrap();
        let s = Settings::load(&path);
        assert_eq!((s.puck_level, s.puck_invert_pan, s.puck_invert_zoom, s.puck_invert_turn), (false, true, true, true));
        assert_eq!(s.puck_speed(), 1.5);
        // Preferences from before there was one.
        std::fs::write(&path, r#"{"nav_preset": "Blender"}"#).unwrap();
        let s = Settings::load(&path);
        assert!(s.puck_level && !s.puck_invert_pan && s.puck_speed() == 1.0);
    }
}
