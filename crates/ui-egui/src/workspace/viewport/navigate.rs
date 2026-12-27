//! Camera navigation (orbit, pan, zoom) and keeping the hover up to date.

use egui::Ui;
use shapecraft_doc::Pick;

use crate::workspace::Workspace;
use crate::workspace::tools::{AxisPick, MirrorPlane, Tool};

impl Workspace {
    pub(super) fn navigate(&mut self, ui: &Ui, resp: &egui::Response) {
        let size = self.size();
        let (events, zoom, shift) = ui.input(|i| (i.events.clone(), i.zoom_delta(), i.modifiers.shift));
        if resp.hovered() {
            for ev in &events {
                if let egui::Event::MouseWheel { delta, source, unit, modifiers, .. } = ev {
                    if modifiers.command || modifiers.ctrl {
                        continue; // pinch / ctrl-scroll arrive as zoom_delta
                    }
                    let wheel = *source == egui::MouseWheelSource::Wheel || *unit != egui::MouseWheelUnit::Point;
                    if wheel {
                        let lines = if *unit == egui::MouseWheelUnit::Point { delta.y as f64 / 50.0 } else { delta.y as f64 };
                        let lines = if self.settings.reverse_scroll { lines } else { -lines };
                        if let Some(c) = self.cursor {
                            self.anim = None;
                            // Zoom towards the surface under the pointer, not past it (Speak3D, Discord).
                            if let Some((_, p)) = self.pick_at(c) {
                                self.camera.aim_at_depth(p);
                            }
                            self.camera.zoom_at(0.88f64.powf(lines), self.local(c), size);
                        }
                    } else if self.settings.preset().trackpad.pans(modifiers.shift, modifiers.alt) {
                        // A two-finger drag pans or orbits as the navigation preset has it (#206).
                        self.anim = None;
                        let (sx, sy) = self.settings.pan_signs();
                        self.camera.pan(-delta.x as f64 * sx, -delta.y as f64 * sy, size.y);
                    } else {
                        self.anim = None;
                        let (sx, sy) = self.settings.orbit_signs();
                        self.orbit_view(-delta.x as f64 * sx, delta.y as f64 * sy);
                    }
                }
            }
            if (zoom - 1.0).abs() > 1e-4
                && let Some(c) = self.cursor
            {
                self.anim = None;
                if zoom > 1.0
                    && let Some((_, p)) = self.pick_at(c)
                {
                    self.camera.aim_at_depth(p);
                }
                self.camera.zoom_at(1.0 / zoom as f64, self.local(c), size);
            }
        }
        // Mouse, as the chosen navigation preset maps it (the owner uses Blender's: middle-drag orbits, Shift pans,
        // Ctrl zooms). Left-drag on empty space orbits unless the preset uses it.
        let delta = resp.drag_delta();
        if delta != egui::Vec2::ZERO {
            use crate::settings::{Button, NavAction};
            let (ctrl, alt) = ui.input(|i| (i.modifiers.ctrl, i.modifiers.alt));
            let button = if resp.dragged_by(egui::PointerButton::Middle) {
                Some(Button::Middle)
            } else if resp.dragged_by(egui::PointerButton::Secondary) {
                Some(Button::Right)
            } else if resp.dragged_by(egui::PointerButton::Primary) {
                Some(Button::Left)
            } else {
                None
            };
            // Left-drag on nothing draws an Area Selection box where one applies, else it orbits.
            let primary_free = button == Some(Button::Left)
                && !self.dragging_handle()
                && (self.touch_drag || !self.tool.is_sketch_tool() && !self.area_open() && self.area.is_none());
            // The pen never moves the camera, as on iPad: fingers orbit, pan and zoom; the pen picks, draws and
            // (after a long press) drags an Area Selection.
            let action = if self.pen_input {
                None
            } else if self.space_pan.is_some() && button == Some(Button::Left) {
                self.space_pan = Some(true);
                Some(NavAction::Pan)
            } else {
                button.and_then(|b| self.settings.preset().action(b, shift, ctrl, alt)).or(primary_free.then_some(NavAction::Orbit))
            };
            match action {
                Some(NavAction::Zoom) => {
                    if let Some(c) = self.cursor {
                        self.anim = None;
                        self.camera.zoom_at(1.01f64.powf(delta.y as f64), self.local(c), size);
                    }
                }
                Some(NavAction::Pan) => {
                    self.anim = None;
                    let (sx, sy) = self.settings.pan_signs();
                    self.camera.pan(delta.x as f64 * sx, delta.y as f64 * sy, size.y);
                }
                Some(NavAction::Orbit) => {
                    self.anim = None;
                    let (sx, sy) = self.settings.orbit_signs();
                    self.orbit_view(delta.x as f64 * sx, delta.y as f64 * sy);
                }
                None => {}
            }
        }
    }

    /// Orbits by pixels, about Z or about the screen (Preferences ▸ General ▸ Orbit).
    pub(in crate::workspace) fn orbit_view(&mut self, dx: f64, dy: f64) {
        if self.settings.free_orbit {
            self.camera.orbit_free(dx, dy);
        } else {
            self.camera.orbit(dx, dy);
        }
    }

    /// A tool is running, so typed numbers go to it (the tablet offers its number keyboard).
    pub fn takes_numbers(&self) -> bool {
        !matches!(self.tool, Tool::Idle)
    }

    /// Two fingers moved the view (tablet): the model follows them.
    pub fn touch_pan(&mut self, delta: egui::Vec2) {
        if delta == egui::Vec2::ZERO || !delta.is_finite() {
            return;
        }
        self.anim = None;
        let (sx, sy) = self.settings.pan_signs();
        self.camera.pan(delta.x as f64 * sx, delta.y as f64 * sy, self.size().y);
    }

    /// Two fingers pinched (tablet): `factor` > 1 spreads them, closer in, around the point between them.
    pub fn touch_zoom(&mut self, factor: f32, at: egui::Pos2) {
        if !factor.is_finite() || (factor - 1.0).abs() < 1e-4 {
            return;
        }
        self.anim = None;
        let size = self.size();
        self.camera.zoom_at(1.0 / factor.clamp(0.5, 2.0) as f64, self.local(at), size);
    }

    /// The part of the canvas nothing floats over: where pills that have to be clicked may go.
    pub(super) fn reachable(&self) -> egui::Rect {
        let vp = self.viewport_rect;
        let left: f32 = if self.compact { 64.0 } else { 210.0 };
        egui::Rect::from_min_max(
            egui::pos2(vp.left() + left.min(vp.width() / 3.0), vp.top() + 70.0),
            egui::pos2(vp.right() - 16.0, vp.bottom() - 60.0),
        )
    }

    pub(in crate::workspace) fn dragging_handle(&self) -> bool {
        self.side_drag.is_some()
            || self.light_drag.is_some()
            || self.print.drag.is_some()
            || self.curve_drag.is_some()
            || self.refused_drag
            || self.label_drag.is_some()
            // Trim: a drag trims (continuous trimming), it doesn't orbit or box.
            || self.trim_drag.is_some()
            || matches!(self.tool, Tool::Trim { .. }) && !self.touch_drag
            || self.text_drag.is_some()
            || self.fillet_drag
            || matches!(&self.tool, Tool::Text { at: Some(_), .. })
                && self.text_handle_points().zip(self.cursor).is_some_and(|(h, c)| h[1..].iter().any(|q| q.distance(c) < 14.0))
            || matches!(&self.tool, Tool::Move(t) if t.dragging.is_some() || t.relocating)
            || matches!(&self.tool, Tool::Align { drag: Some(_), .. })
            || self.align_let_go
            || self.section.is_some_and(|s| s.dragging.is_some() || s.turning.is_some())
            || matches!(&self.tool, Tool::Pattern(t) if t.dragging.is_some() || t.relocating)
            || matches!(&self.tool, Tool::CircularPattern(t) if t.dragging.is_some() || t.relocating)
            || matches!(&self.tool, Tool::Extrude(t) if t.dragging.is_some() || t.drafting.is_some() || t.two_dragging.is_some())
            || matches!(&self.tool, Tool::Fillet(t) if t.dragging.is_some() || t.slider.is_some() || t.two.as_ref().is_some_and(|w| w.dragging.is_some()))
            || matches!(&self.tool, Tool::Revolve(t) if t.dragging.is_some() || t.lifting.is_some())
            || matches!(&self.tool, Tool::Shell(t) if t.dragging.is_some())
            || matches!(&self.tool, Tool::Primitive(t) if t.dragging.is_some())
            || matches!(&self.tool, Tool::OffsetFace(t) if t.dragging.is_some())
            || matches!(&self.tool, Tool::Scale(t) if t.dragging.is_some() || t.relocating)
            || matches!(&self.tool, Tool::RotateAxis(t) if t.dragging.is_some())
            || matches!(&self.tool, Tool::EdgePlane(t) if t.dragging.is_some())
            || matches!(&self.tool, Tool::BodyEdgeOffset(t) if t.dragging.is_some())
            || matches!(&self.tool, Tool::OffsetEdge(t) if t.dragging.is_some())
            || matches!(&self.tool, Tool::OffsetPlane(t) if t.dragging.is_some())
    }

    /// The hover for this frame. In an open sketch with no tool running, a press holds what is lit until it turns
    /// into a drag, and nothing is lit during one (as observed): the hover comes before the drag moves the shape, so
    /// it would test the pointer against the last frame's shape and flash the face or the curve beside.
    pub(super) fn track_hover(&mut self, ui: &Ui, resp: &egui::Response) {
        let editing = self.session.active_sketch.is_some() && matches!(self.tool, Tool::Idle);
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.press_at = self.cursor;
        }
        // (A curve's drag is still on in the frame that ends it, when the pointer isn't dragging any more.)
        if self.over_lock(ui.ctx())
            || self.curve_drag.is_some()
            || self.side_drag.is_some()
            || self.label_drag.is_some()
            || editing && resp.dragged_by(egui::PointerButton::Primary)
        {
            self.hover = None;
        } else if !(editing && ui.input(|i| i.pointer.primary_down() && !i.pointer.primary_pressed())) {
            self.update_hover();
        }
    }

    pub(super) fn update_hover(&mut self) {
        self.hover_axis = None;
        let Some(c) = self.cursor.filter(|_| self.anim.is_none()) else {
            self.hover = None;
            return;
        };
        // A step's profiles being picked: only its sketch's regions light up.
        if self.profile_edit.is_some() {
            self.hover = None;
            return;
        }
        if self.section_pick.is_some() {
            let tile = self.tile_under(c);
            self.section_pick = Some(tile);
            // A face under the pointer doesn't light up meanwhile (as observed); a click on one still takes it.
            self.hover = None;
            return;
        }
        // Over one of Offset Plane's squares, what's behind doesn't light up: the square takes the click.
        if self.offset_plane_squares().is_some() && self.tile_under(c).is_some() {
            self.hover = None;
            return;
        }
        match &mut self.tool {
            Tool::PickPlane { .. } => {
                let tile = self.tile_under(c);
                if let Tool::PickPlane { hovered } = &mut self.tool {
                    *hovered = tile;
                }
                // With a tool waiting, aiming at a round edge's center lights the flat face around it (#157).
                let rim = if self.pending_tool.is_some() { self.rim_center_face(c) } else { None };
                self.hover = if tile.is_some() {
                    None
                } else if let Some((body, face, _)) = rim {
                    Some(Pick::Face { body, face })
                } else {
                    self.pick_at(c).map(|(p, _)| p).filter(|p| matches!(p, Pick::Face { .. } | Pick::Plane { .. }))
                };
            }
            Tool::Mirror(_) => {
                let tile = self.mirror_tile_under(c);
                // An origin axis mirrors sketch curves too (#104): hovered as 3 + its index.
                let axis = if tile.is_none() { self.mirror_axis_under(c).map(|(i, _)| 3 + i) } else { None };
                if let Tool::Mirror(t) = &mut self.tool {
                    t.hovered = tile.or(axis);
                }
                // In a sketch a straight line can be the mirror too (s11-091/092).
                let sketch = self.session.active_sketch;
                self.hover = if tile.is_none() && axis.is_none() {
                    let split = matches!(&self.tool, Tool::Mirror(t) if t.split);
                    self.pick_at(c).map(|(p, _)| p).filter(|p| {
                        matches!(p, Pick::Face { .. } | Pick::Plane { .. })
                            || matches!(p, Pick::SketchEntity { sketch: s, .. } if split || Some(*s) == sketch)
                    })
                } else {
                    None
                };
            }
            Tool::BodyMirror(_) => {
                let tile = self.mirror_tile_under(c);
                if let Tool::BodyMirror(t) = &mut self.tool {
                    t.hovered = tile;
                }
                self.hover = if tile.is_none() {
                    let s = &self.session;
                    self.mirror_pick_at(c)
                        .map(|(p, _)| p)
                        .filter(|p| matches!(p, Pick::Body { .. } | Pick::Face { .. }) || MirrorPlane::of(s, *p).is_some())
                } else {
                    None
                };
            }
            Tool::Trim { .. } | Tool::Extend { .. } => {
                let found = match self.pick_at(c) {
                    Some((Pick::SketchEntity { sketch, entity }, hit)) => {
                        self.session.doc.sketch(sketch).map(|sk| (sketch, entity, sk.plane.to_local(hit)))
                    }
                    _ => None,
                };
                let extends =
                    |sketch: shapecraft_doc::ItemId, e: u32| {
                        self.session.doc.sketch(sketch).and_then(|sk| sk.entities.get(e as usize)).is_some_and(|e| {
                            matches!(e, shapecraft_doc::SketchEntity::Line { .. } | shapecraft_doc::SketchEntity::Arc { .. })
                        })
                    };
                let grows = found.filter(|(s, e, _)| extends(*s, *e));
                match &mut self.tool {
                    Tool::Trim { target } => *target = found,
                    Tool::Extend { target, .. } => *target = grows,
                    _ => {}
                }
                self.hover = None;
            }
            Tool::Project => self.hover = self.pick_to_project(c).map(|(p, _)| p),
            t if t.is_sketch_tool() => self.hover = None,
            _ => {
                if let Some(AxisPick::World(i)) = self.axis_under(c) {
                    self.hover_axis = Some(i);
                }
                // A line's end (a rectangle's corner) lights up itself, as a click or a drag there takes it.
                let end = if matches!(self.tool, Tool::Idle) { self.line_end_at(c) } else { None };
                // What lies behind the axis doesn't light up with it.
                self.hover = end.or_else(|| if self.hover_axis.is_none() { self.pick_at(c).map(|(p, _)| p) } else { None });
            }
        }
    }
}
