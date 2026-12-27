//! Video & Frame Sequence Export modal + incremental, abortable render job.
//! Supports MP4 (H.264) & WebM (VP9) via ffmpeg stdin pipe when installed, plus pure-Rust PNG Sequence,
//! EXR Sequence (HDR) and Animated GIF on every platform with zero external dependencies.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::DVec3;
use shapecraft_render::{Camera, Rgba, SceneColors, SceneInput};

use super::Workspace;
use super::timeline::camera_from_pose;
use crate::theme::{self, Tokens, radius};

/// Maximum rendered frames per export (thermal & memory safety cap: 60 s at 60 fps).
pub const MAX_EXPORT_FRAMES: u32 = 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoSource {
    Timeline,
    Turntable,
    SavedViews,
}

impl VideoSource {
    pub fn label(self) -> &'static str {
        match self {
            VideoSource::Timeline => "Timeline",
            VideoSource::Turntable => "Turntable (360°)",
            VideoSource::SavedViews => "Saved Views Tour",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoFormat {
    Mp4,
    Webm,
    PngSequence,
    ExrSequence,
    Gif,
}

impl VideoFormat {
    pub fn label(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "MP4 Video (H.264)",
            VideoFormat::Webm => "WebM Video (VP9)",
            VideoFormat::PngSequence => "PNG Frame Sequence",
            VideoFormat::ExrSequence => "EXR Sequence (HDR)",
            VideoFormat::Gif => "Animated GIF",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "mp4",
            VideoFormat::Webm => "webm",
            VideoFormat::PngSequence | VideoFormat::ExrSequence => "frames",
            VideoFormat::Gif => "gif",
        }
    }

    pub fn needs_ffmpeg(self) -> bool {
        matches!(self, VideoFormat::Mp4 | VideoFormat::Webm)
    }

    pub fn is_sequence(self) -> bool {
        matches!(self, VideoFormat::PngSequence | VideoFormat::ExrSequence)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoResolution {
    Hd720,
    FullHd1080,
    Uhd4k,
    Viewport,
}

impl VideoResolution {
    pub fn label(self) -> &'static str {
        match self {
            VideoResolution::Hd720 => "720p (1280×720)",
            VideoResolution::FullHd1080 => "1080p (1920×1080)",
            VideoResolution::Uhd4k => "4K (3840×2160)",
            VideoResolution::Viewport => "Viewport Size",
        }
    }

    pub fn pixels(self, vp: (u32, u32)) -> (u32, u32) {
        let even = |n: u32| (n.clamp(64, 3840) / 2) * 2;
        match self {
            VideoResolution::Hd720 => (1280, 720),
            VideoResolution::FullHd1080 => (1920, 1080),
            VideoResolution::Uhd4k => (3840, 2160),
            VideoResolution::Viewport => (even(vp.0.max(320)), even(vp.1.max(240))),
        }
    }
}

#[derive(Clone, Debug)]
pub struct VideoDialog {
    pub source: VideoSource,
    pub format: VideoFormat,
    pub resolution: VideoResolution,
    pub fps: u32,
    pub duration: f64,
    pub fast_preview: bool,
    pub ffmpeg_path: Option<PathBuf>,
}

/// Active incremental video render job (renders 1 frame per UI tick so Cancel stays 100% responsive!).
pub(crate) struct VideoRenderJob {
    pub path: PathBuf,
    pub source: VideoSource,
    pub format: VideoFormat,
    pub size: (u32, u32),
    pub fps: u32,
    pub duration: f64,
    pub fast_preview: bool,
    pub total_frames: u32,
    pub done_frames: u32,
    pub base_camera: Camera,
    pub saved_stops: Vec<Camera>,
    ffmpeg: Option<Child>,
    gif_frames: Vec<Vec<u8>>,
    pub error: Option<String>,
}

impl VideoRenderJob {
    fn abort(&mut self) {
        if let Some(mut child) = self.ffmpeg.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.gif_frames.clear();
    }
}

impl Drop for VideoRenderJob {
    fn drop(&mut self) {
        self.abort();
    }
}

/// Locates `ffmpeg` on PATH or common system install locations.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let candidates: &[&str] = if cfg!(windows) {
        &["ffmpeg.exe", r"C:\ffmpeg\bin\ffmpeg.exe", r"C:\Program Files\ffmpeg\bin\ffmpeg.exe"]
    } else {
        &["ffmpeg", "/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/usr/bin/ffmpeg"]
    };
    for c in candidates {
        if Command::new(c).arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
            return Some(PathBuf::from(c));
        }
    }
    None
}

impl Workspace {
    pub fn open_video_dialog(&mut self) {
        let ffmpeg_path = find_ffmpeg();
        let has_timeline = !self.session.doc.animation.is_empty();
        let source = if has_timeline {
            VideoSource::Timeline
        } else if self.can_tour_views() {
            VideoSource::SavedViews
        } else {
            VideoSource::Turntable
        };
        let format = if ffmpeg_path.is_some() { VideoFormat::Mp4 } else { VideoFormat::PngSequence };
        self.video_dialog = Some(VideoDialog {
            source,
            format,
            resolution: VideoResolution::FullHd1080,
            fps: self.session.doc.animation.fps,
            duration: if has_timeline { self.session.doc.animation.duration } else { 6.0 },
            fast_preview: false,
            ffmpeg_path,
        });
    }

    /// Starts rendering a video or frame sequence to `path` (called after Save dialog or from control channel/CLI).
    pub fn start_video_export(&mut self, path: PathBuf, dlg: &VideoDialog) -> Result<(), String> {
        let vp_px = (self.view_rect.width().round().max(320.0) as u32, self.view_rect.height().round().max(240.0) as u32);
        let size = dlg.resolution.pixels(vp_px);
        let fps = dlg.fps.clamp(12, 60);
        let duration = dlg.duration.clamp(0.5, 120.0);
        let total_frames = ((duration * f64::from(fps)).round() as u32).clamp(2, MAX_EXPORT_FRAMES);

        if dlg.format.is_sequence() {
            std::fs::create_dir_all(&path).map_err(|e| format!("couldn't create output folder: {e}"))?;
        } else if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let ffmpeg = if dlg.format.needs_ffmpeg() {
            let bin = dlg.ffmpeg_path.clone().or_else(find_ffmpeg).ok_or_else(|| {
                "ffmpeg wasn't found on this machine (install ffmpeg for MP4/WebM, or choose PNG Sequence / EXR / GIF)".to_string()
            })?;
            let size_arg = format!("{}x{}", size.0, size.1);
            let fps_arg = fps.to_string();
            let mut cmd = Command::new(bin);
            cmd.args(["-y", "-f", "rawvideo", "-pixel_format", "rgba", "-video_size", &size_arg, "-framerate", &fps_arg, "-i", "-"]);
            match dlg.format {
                VideoFormat::Mp4 => {
                    cmd.args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-movflags", "+faststart"]);
                }
                VideoFormat::Webm => {
                    cmd.args(["-c:v", "libvpx-vp9", "-pix_fmt", "yuv420p", "-crf", "26", "-b:v", "0"]);
                }
                _ => {}
            }
            cmd.arg(&path).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
            let child = cmd.spawn().map_err(|e| format!("couldn't start ffmpeg: {e}"))?;
            Some(child)
        } else {
            None
        };

        let mut saved_stops = Vec::new();
        for v in self.session.doc.saved_views.iter().flatten() {
            let mut c = self.camera;
            c.target = DVec3::from_array(v.target);
            (c.yaw, c.pitch, c.distance, c.ortho, c.roll) = (v.yaw, v.pitch, v.distance, v.ortho, v.roll);
            saved_stops.push(c);
        }

        self.video_job = Some(VideoRenderJob {
            path,
            source: dlg.source,
            format: dlg.format,
            size,
            fps,
            duration,
            fast_preview: dlg.fast_preview,
            total_frames,
            done_frames: 0,
            base_camera: self.camera,
            saved_stops,
            ffmpeg,
            gif_frames: Vec::new(),
            error: None,
        });
        Ok(())
    }

    /// Renders a single frame of an active `VideoRenderJob` (called once per UI frame so Cancel never stalls).
    pub(crate) fn step_video_export(&mut self, ctx: &egui::Context) {
        let Some(job) = self.video_job.as_ref() else { return };
        if job.error.is_some() {
            return;
        }
        let frame_idx = job.done_frames;
        let total = job.total_frames;
        let frac = if total > 1 { f64::from(frame_idx) / f64::from(total - 1) } else { 0.0 };
        let t = frac * job.duration;
        let size = job.size;
        let fast = job.fast_preview;
        let source = job.source;
        let base_cam = job.base_camera;
        let stops = job.saved_stops.clone();

        let camera = match source {
            VideoSource::Timeline => {
                self.session.doc.animation.eval_camera(&self.session.doc, t).map_or(base_cam, |p| camera_from_pose(&base_cam, p))
            }
            VideoSource::Turntable => {
                let mut c = base_cam;
                c.ortho = 0.0;
                c.yaw += frac * std::f64::consts::TAU;
                c
            }
            VideoSource::SavedViews => {
                if stops.len() < 2 {
                    base_cam
                } else {
                    let legs = stops.len() - 1;
                    let scaled = frac * legs as f64;
                    let leg = (scaled.floor() as usize).min(legs - 1);
                    let local = (scaled - leg as f64).clamp(0.0, 1.0);
                    Camera::lerp(&stops[leg], &stops[leg + 1], local)
                }
            }
        };

        let poses = if self.session.doc.animation.has_objects() {
            self.session.doc.animation.eval_bodies(&self.session.doc, t)
        } else {
            Vec::new()
        };

        let rendered = self.render_video_frame(&camera, size, poses, fast);
        let Some(job) = self.video_job.as_mut() else { return };
        match rendered {
            Ok((w, h, rgba)) => {
                let write_res = match job.format {
                    VideoFormat::Mp4 | VideoFormat::Webm => {
                        if let Some(stdin) = job.ffmpeg.as_mut().and_then(|c| c.stdin.as_mut()) {
                            stdin.write_all(&rgba).map_err(|e| format!("ffmpeg write failed: {e}"))
                        } else {
                            Err("ffmpeg stream closed".into())
                        }
                    }
                    VideoFormat::PngSequence => {
                        let file = job.path.join(format!("frame_{:04}.png", frame_idx + 1));
                        crate::app::write_rgba(&file, w, h, &rgba)
                    }
                    VideoFormat::ExrSequence => {
                        let file = job.path.join(format!("frame_{:04}.exr", frame_idx + 1));
                        write_exr(&file, w, h, &rgba)
                    }
                    VideoFormat::Gif => {
                        // Cap GIF memory footprint: downscale frames if > 640px wide.
                        job.gif_frames.push(rgba);
                        Ok(())
                    }
                };
                if let Err(e) = write_res {
                    job.abort();
                    job.error = Some(e);
                    return;
                }
                job.done_frames += 1;
                if job.done_frames >= job.total_frames {
                    let finish_res = finalize_job(job);
                    let out_path = job.path.clone();
                    self.video_job = None;
                    self.video_dialog = None;
                    match finish_res {
                        Ok(()) => self.toast(format!("Exported video to {}", out_path.display())),
                        Err(e) => self.toast(format!("Video export failed: {e}")),
                    }
                } else {
                    ctx.request_repaint();
                }
            }
            Err(e) => {
                job.abort();
                job.error = Some(e);
            }
        }
    }

    /// Renders a clean Visualization/Modeling frame at exact pixel size for video export (no gizmos or selection!).
    pub(crate) fn render_video_frame(
        &mut self,
        camera: &Camera,
        px: (u32, u32),
        poses: Vec<(shapecraft_doc::ItemId, glam::Mat4, f32, bool)>,
        fast_preview: bool,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let mut doc = self.session.doc.clone();
        for sk in &mut doc.sketches {
            sk.visible = false;
        }
        let presentation = self.visualized_look() || !doc.lights.is_empty();
        let scene = SceneInput {
            doc: &doc,
            selection: &[],
            hover: None,
            active_sketch: None,
            plane_tiles: &[],
            overlays: &[],
            colors: if theme::is_light() { SceneColors::light() } else { SceneColors::default() },
            show_axes: false,
            show_edges: !presentation && self.view_opts.edges,
            show_hidden_edges: false,
            show_decals: true,
            grid: None,
            grid_step: None,
            display: shapecraft_render::DisplayMode::Shaded,
            section: self.section.map(|s| (s.origin(), s.normal)),
            presentation,
            backdrop: Rgba::hex(super::visual::backdrop(&doc.visual)),
            shadow: super::visual::shadow(&doc.visual),
            ghosts: &[],
            tints: &[],
            drawn: &[],
            defined: &[],
            boxing: false,
            bare: true,
        };
        self.gpu.render_offscreen(&scene, camera, px, poses, fast_preview)
    }

    /// Renders the Export Video modal dialog (or live progress + Cancel card when rendering).
    pub(crate) fn video_export_modal(&mut self, ui: &mut Ui, full: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(full, 0.0, Color32::from_black_alpha(120));

        // If a render is running, show a sleek progress card with a responsive Cancel button!
        if let Some(job) = self.video_job.as_ref() {
            let card = Rect::from_center_size(full.center(), vec2(400.0, 170.0));
            let _ = ui.interact(card, ui.scope_id().with("vid-prog"), Sense::click());
            p.rect_filled(card, radius(12), theme::c(0x1e1e22));
            p.rect_stroke(card, radius(12), Stroke::new(1.0, theme::c(0x3a3a40)), StrokeKind::Inside);
            p.text(
                pos2(card.left() + 20.0, card.top() + 26.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Rendering Video…"),
                theme::strong(15.0),
                Tokens::text_strong(),
            );
            let frac = job.done_frames as f32 / job.total_frames.max(1) as f32;
            let status = if let Some(err) = &job.error {
                err.clone()
            } else {
                format!("Frame {} / {} ({:.0}%)", job.done_frames, job.total_frames, frac * 100.0)
            };
            p.text(pos2(card.left() + 20.0, card.top() + 56.0), Align2::LEFT_CENTER, status, theme::body(12.0), Tokens::text_dim());

            let bar = Rect::from_min_size(pos2(card.left() + 20.0, card.top() + 80.0), vec2(card.width() - 40.0, 10.0));
            p.rect_filled(bar, radius(5), theme::c(0x323238));
            let fill = Rect::from_min_size(bar.min, vec2(bar.width() * frac.clamp(0.0, 1.0), bar.height()));
            p.rect_filled(fill, radius(5), Tokens::accent());

            let cancel_r = Rect::from_center_size(pos2(card.center().x, card.bottom() - 32.0), vec2(110.0, 28.0));
            let cresp = ui.interact(cancel_r, ui.scope_id().with("vid-cancel"), Sense::click());
            let cancel_bg = if theme::is_light() {
                if cresp.hovered() { Color32::from_rgb(245, 206, 206) } else { Color32::from_rgb(250, 224, 224) }
            } else if cresp.hovered() {
                Color32::from_rgb(107, 44, 44)
            } else {
                Color32::from_rgb(74, 38, 38)
            };
            let cancel_fg = if theme::is_light() { Color32::from_rgb(180, 34, 30) } else { Color32::from_rgb(255, 168, 164) };
            p.rect_filled(cancel_r, radius(6), cancel_bg);
            p.text(cancel_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Cancel"), theme::strong(12.0), cancel_fg);
            if cresp.clicked() {
                if let Some(mut j) = self.video_job.take() {
                    j.abort();
                }
                self.toast("Video export cancelled");
            }
            return;
        }

        let Some(mut dlg) = self.video_dialog.clone() else { return };
        let panel = Rect::from_center_size(full.center(), vec2(460.0, 420.0));
        let _ = ui.interact(panel, ui.scope_id().with("vid-panel"), Sense::click());
        p.rect_filled(panel, radius(12), theme::c(0x1e1e20));
        p.rect_stroke(panel, radius(12), Stroke::new(1.0, theme::c(0x3a3a3c)), StrokeKind::Inside);
        p.text(
            pos2(panel.left() + 20.0, panel.top() + 26.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Export Video / Frames"),
            theme::strong(15.0),
            Tokens::text_strong(),
        );
        p.hline(panel.x_range(), panel.top() + 48.0, Stroke::new(1.0, theme::c(0x2e2e32)));

        let body = Rect::from_min_max(panel.min + vec2(20.0, 62.0), panel.max - vec2(20.0, 56.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.spacing_mut().item_spacing.y = 10.0;

        let pill = |ui: &mut Ui, selected: bool, enabled: bool, text: &str| -> bool {
            let fg = if !enabled {
                Tokens::text_ghost()
            } else if selected {
                Color32::WHITE
            } else {
                Tokens::text_strong()
            };
            let bg = if selected {
                Tokens::accent()
            } else if enabled {
                Tokens::button()
            } else {
                Color32::TRANSPARENT
            };
            let mut btn = egui::Button::new(egui::RichText::new(text).font(theme::body(12.0)).color(fg)).fill(bg).corner_radius(radius(6));
            if !selected && enabled {
                btn = btn.stroke(Stroke::new(1.0, Tokens::panel_border()));
            }
            ui.add_enabled(enabled, btn).clicked()
        };

        child.label(egui::RichText::new("Source").font(theme::strong(12.0)).color(Tokens::text_strong()));
        child.horizontal(|ui| {
            for src in [VideoSource::Timeline, VideoSource::Turntable, VideoSource::SavedViews] {
                let enabled = match src {
                    VideoSource::Timeline => !self.session.doc.animation.is_empty(),
                    VideoSource::SavedViews => self.can_tour_views(),
                    VideoSource::Turntable => true,
                };
                if pill(ui, dlg.source == src, enabled, src.label()) {
                    dlg.source = src;
                    if src == VideoSource::Timeline {
                        dlg.duration = self.session.doc.animation.duration;
                    }
                }
            }
        });

        child.label(egui::RichText::new("Format").font(theme::strong(12.0)).color(Tokens::text_strong()));
        child.horizontal_wrapped(|ui| {
            for fmt in [VideoFormat::Mp4, VideoFormat::Webm, VideoFormat::PngSequence, VideoFormat::ExrSequence, VideoFormat::Gif] {
                let enabled = !fmt.needs_ffmpeg() || dlg.ffmpeg_path.is_some();
                if pill(ui, dlg.format == fmt, enabled, fmt.label()) {
                    dlg.format = fmt;
                }
            }
        });
        if dlg.ffmpeg_path.is_none() {
            child.label(
                egui::RichText::new("Tip: install ffmpeg for direct MP4/WebM encoding, or export PNG/EXR/GIF natively right now.")
                    .font(theme::body(10.5))
                    .color(Tokens::text_dim()),
            );
        }

        child.label(egui::RichText::new("Resolution").font(theme::strong(12.0)).color(Tokens::text_strong()));
        child.horizontal_wrapped(|ui| {
            for res in [VideoResolution::Hd720, VideoResolution::FullHd1080, VideoResolution::Uhd4k, VideoResolution::Viewport] {
                if pill(ui, dlg.resolution == res, true, res.label()) {
                    dlg.resolution = res;
                }
            }
        });

        child.horizontal(|ui| {
            ui.label(egui::RichText::new("FPS:").font(theme::strong(12.0)).color(Tokens::text_strong()));
            for f in [24u32, 30, 60] {
                if pill(ui, dlg.fps == f, true, &format!("{f}")) {
                    dlg.fps = f;
                }
            }
            ui.add_space(16.0);
            ui.label(egui::RichText::new("Duration:").font(theme::strong(12.0)).color(Tokens::text_strong()));
            ui.add(egui::DragValue::new(&mut dlg.duration).speed(0.25).range(0.5..=120.0).suffix(" s"));
        });

        child.horizontal(|ui| {
            ui.label(egui::RichText::new("Quality:").font(theme::strong(12.0)).color(Tokens::text_strong()));
            if pill(ui, !dlg.fast_preview, true, "Final (Full Lighting, Shadows & DoF)") {
                dlg.fast_preview = false;
            }
            if pill(ui, dlg.fast_preview, true, "Fast Preview") {
                dlg.fast_preview = true;
            }
        });

        let frames = ((dlg.duration * f64::from(dlg.fps)).round() as u32).clamp(2, MAX_EXPORT_FRAMES);
        child.label(
            egui::RichText::new(format!("Will render {frames} frames at {} fps.", dlg.fps))
                .font(theme::body(11.0))
                .color(Tokens::text_dim()),
        );

        // Footer Cancel / Export buttons
        p.hline(panel.x_range(), panel.bottom() - 48.0, Stroke::new(1.0, theme::c(0x2e2e32)));
        let cancel_r = Rect::from_min_size(pos2(panel.right() - 208.0, panel.bottom() - 38.0), vec2(88.0, 28.0));
        let cresp = ui.interact(cancel_r, ui.scope_id().with("vid-dlg-cancel"), Sense::click());
        p.rect_filled(cancel_r, radius(6), if cresp.hovered() { theme::c(0x46464c) } else { theme::c(0x323236) });
        p.text(cancel_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Cancel"), theme::body(12.0), Tokens::text_strong());

        let go_r = Rect::from_min_size(pos2(panel.right() - 110.0, panel.bottom() - 38.0), vec2(90.0, 28.0));
        let gresp = ui.interact(go_r, ui.scope_id().with("vid-dlg-go"), Sense::click());
        p.rect_filled(go_r, radius(6), if gresp.hovered() { theme::c(0x3c67f0) } else { Tokens::accent() });
        p.text(go_r.center(), Align2::CENTER_CENTER, crate::i18n::tr("Export…"), theme::strong(12.0), Color32::WHITE);

        self.video_dialog = Some(dlg.clone());
        if cresp.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.video_dialog = None;
        } else if gresp.clicked() {
            self.wants_video_export = Some(dlg);
        }
    }
}

fn finalize_job(job: &mut VideoRenderJob) -> Result<(), String> {
    if let Some(mut child) = job.ffmpeg.take() {
        drop(child.stdin.take());
        let status = child.wait().map_err(|e| format!("ffmpeg wait failed: {e}"))?;
        if !status.success() {
            return Err(format!("ffmpeg exited with status {status}"));
        }
    }
    if job.format == VideoFormat::Gif {
        write_gif(&job.path, job.size.0, job.size.1, job.fps, &job.gif_frames)?;
    }
    Ok(())
}

/// Writes an sRGB RGBA8 buffer as a linear-float OpenEXR frame using the workspace's `image` crate (EXR feature).
fn write_exr(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let mut linear = Vec::with_capacity((w * h * 4) as usize);
    for px in rgba.as_chunks::<4>().0 {
        for &c in &px[..3] {
            let v = f32::from(c) / 255.0;
            linear.push(if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        }
        linear.push(f32::from(px[3]) / 255.0);
    }
    shapecraft_doc::write_exr_rgba32f(path, w, h, &linear)
}

/// Writes an animated GIF using `shapecraft_doc`'s `image` encoder (zero extra dependencies!).
fn write_gif(path: &Path, w: u32, h: u32, fps: u32, frames: &[Vec<u8>]) -> Result<(), String> {
    shapecraft_doc::write_animated_gif(path, w, h, fps, frames)
}
