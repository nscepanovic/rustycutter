//! Record tab: live preview of exactly what will be recorded (screen or window plus
//! the camera where it will sit), sound levels, and Zoom-like controls.

use super::*;
use crate::camera::CameraSession;
use crate::live::{FrameSlot, MicMeter, ScreenPreview};
use crate::recorder::{self, Devices, Options, Source};
use eframe::egui::{Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Final,
    Screen,
    Camera,
}

#[derive(Default)]
struct Tex {
    tex: Option<TextureHandle>,
    seq: u64,
    size: [usize; 2],
}

impl Tex {
    /// Shows the newest frame. `trim` cuts black bars, like the import does for camera files.
    fn update(&mut self, ctx: &egui::Context, name: &str, slot: Option<&FrameSlot>, trim: bool) {
        let Some(mut f) = slot.and_then(|s| s.newer(self.seq)) else { return };
        self.seq = f.seq;
        if trim {
            if let Some(r) = crate::live::black_bars(&f) {
                f = crate::live::crop(&f, r);
            }
        }
        self.size = [f.w, f.h];
        let img = ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
        match &mut self.tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture(name, img, TextureOptions::LINEAR)),
        }
    }
    fn clear(&mut self) {
        *self = Tex::default();
    }
    fn aspect(&self) -> Option<f32> {
        (self.size[1] > 0 && self.tex.is_some()).then(|| self.size[0] as f32 / self.size[1] as f32)
    }
}

#[derive(Default)]
pub struct Studio {
    devices: Option<Result<Devices, String>>,
    screen: Option<ScreenPreview>,
    screen_key: Option<(Source, bool)>,
    screen_err: Option<String>,
    cam: Option<CameraSession>,
    cam_key: Option<(String, Option<String>)>,
    cam_err: Option<String>,
    mic: Option<MicMeter>,
    mic_key: Option<String>,
    screen_tex: Tex,
    cam_tex: Tex,
    mic_lvl: f32,
    sys_lvl: f32,
    view: Option<View>,
    error: Option<String>,
    last_mic: Option<String>,
    last_cam: Option<String>,
    /// Dragging a corner of the camera box resizes it instead of moving it.
    cam_resize: bool,
    /// Last look for cameras and mics, and its result from a worker thread.
    av_at: Option<Instant>,
    av_new: Arc<Mutex<Option<AvList>>>,
}

type AvList = (Vec<(String, String)>, Vec<(String, String)>, Option<usize>);

impl Studio {
    /// Stops all previews (camera light goes off).
    pub fn close(&mut self) {
        self.screen = None;
        self.screen_key = None;
        self.cam = None;
        self.cam_key = None;
        self.mic = None;
        self.mic_key = None;
        self.screen_tex.clear();
        self.cam_tex.clear();
        self.devices = None;
        self.error = None;
        self.screen_err = None;
        self.cam_err = None;
    }

    fn refresh(&mut self) {
        self.devices = Some(recorder::list_devices());
    }
}

/// The devices a setup points at right now.
struct Resolved {
    source: Result<Source, String>,
    camera: Option<(String, String)>,
    mic: Option<(String, String)>,
}

fn resolve(s: &RecSetup, d: &Devices) -> Resolved {
    let source = match s.kind {
        RecKind::Screen => d
            .displays
            .get(s.display)
            .or(d.displays.first())
            .map(|x| Source::Display(x.id))
            .ok_or_else(|| "No screen found".to_string()),
        RecKind::Window => {
            let app = s.window.split(" - ").next().unwrap_or("");
            d.windows
                .iter()
                .find(|w| w.label == s.window)
                .or_else(|| d.windows.iter().find(|w| !app.is_empty() && w.label.split(" - ").next() == Some(app)))
                .map(|w| Source::Window(w.id))
                .ok_or_else(|| "Pick a window to record".to_string())
        }
        RecKind::Camera => Ok(Source::CameraOnly),
    };
    let camera = s.camera.as_ref().and_then(|n| d.cameras.iter().find(|c| &c.0 == n).cloned());
    let mic = s.mic.as_ref().and_then(|n| d.mics.iter().find(|m| &m.1 == n).cloned());
    Resolved { source, camera, mic }
}

impl App {
    fn camera_frames(&self) -> Option<FrameSlot> {
        match &self.rec {
            Some(r) => r.camera_frames(),
            None => self.studio.cam.as_ref().map(|c| c.frames.clone()),
        }
    }

    /// Keeps previews in line with the setup. Runs every frame while in a project.
    pub(super) fn sync_studio(&mut self, ctx: &egui::Context) {
        let active = self.screen == Screen::Project && (self.tab == Tab::Record || self.rec.is_some());
        if !active {
            if self.rec.is_none() && (self.studio.cam.is_some() || self.studio.screen.is_some() || self.studio.mic.is_some()) {
                self.studio.close();
            }
            return;
        }
        if self.studio.devices.is_none() {
            self.studio.refresh();
            self.studio.av_at = Some(Instant::now());
        }
        // Cameras and mics come and go (an Osmo switched on later): look again every 2 s,
        // off the UI thread.
        if let (Some(av), Some(Ok(d))) = (self.studio.av_new.lock().unwrap().take(), self.studio.devices.as_mut()) {
            if av.0 != d.cameras || av.1 != d.mics {
                (d.cameras, d.mics, d.default_mic) = av;
            }
        }
        if self.rec.is_none() && self.studio.av_at.map(|t| t.elapsed() > Duration::from_secs(2)).unwrap_or(true) {
            self.studio.av_at = Some(Instant::now());
            let slot = self.studio.av_new.clone();
            std::thread::spawn(move || {
                *slot.lock().unwrap() = Some(recorder::list_av());
            });
        }
        let Some(Ok(d)) = self.studio.devices.clone() else { return };
        let setup = self.project.rec.clone();
        let r = resolve(&setup, &d);

        let want_screen = r.source.as_ref().ok().filter(|s| **s != Source::CameraOnly).map(|s| (s.clone(), setup.system_audio));
        if want_screen != self.studio.screen_key {
            self.studio.screen = None;
            self.studio.screen_tex.clear();
            self.studio.screen_err = None;
            self.studio.screen_key = want_screen.clone();
            if let Some((s, a)) = want_screen {
                match ScreenPreview::start(&s, a) {
                    Ok(p) => self.studio.screen = Some(p),
                    Err(e) => self.studio.screen_err = Some(e),
                }
            }
        }

        // The camera belongs to the recording while one runs.
        if self.rec.is_none() {
            let want_cam = r.camera.as_ref().map(|c| (c.1.clone(), r.mic.as_ref().map(|m| m.0.clone())));
            if want_cam != self.studio.cam_key {
                self.studio.cam = None;
                self.studio.cam_tex.clear();
                self.studio.cam_err = None;
                self.studio.cam_key = want_cam.clone();
                if let Some((id, mic)) = want_cam {
                    match CameraSession::open(&id, mic.as_deref()) {
                        Ok(c) => self.studio.cam = Some(c),
                        Err(e) => self.studio.cam_err = Some(e),
                    }
                }
            }
        }

        let want_mic = r.mic.as_ref().map(|m| m.1.clone());
        if want_mic != self.studio.mic_key {
            self.studio.mic = None;
            self.studio.mic_key = want_mic.clone();
            if let Some(n) = want_mic {
                self.studio.mic = MicMeter::start(&n).ok();
            }
        }

        let screen_slot = self.studio.screen.as_ref().map(|s| s.frames.clone());
        self.studio.screen_tex.update(ctx, "live_screen", screen_slot.as_ref(), false);
        let cam_slot = self.camera_frames();
        self.studio.cam_tex.update(ctx, "live_camera", cam_slot.as_ref(), true);
        let m = self.studio.mic.as_ref().map(|m| m.level.take()).unwrap_or(0.0);
        self.studio.mic_lvl = m.max(self.studio.mic_lvl * 0.8);
        let s = self.studio.screen.as_ref().map(|s| s.level.take()).unwrap_or(0.0);
        self.studio.sys_lvl = s.max(self.studio.sys_lvl * 0.8);
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    pub(super) fn record_tab(&mut self, ctx: &egui::Context) {
        self.controls_bar(ctx);
        self.setup_panel(ctx);
        self.stage(ctx);
    }

    fn setup_panel(&mut self, ctx: &egui::Context) {
        let recording = self.rec.is_some();
        egui::SidePanel::right("rec_setup")
            .exact_width(320.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18, 14)))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!recording, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.setup_controls(ui));
                });
            });
    }

    fn setup_controls(&mut self, ui: &mut egui::Ui) {
        let devs = match &self.studio.devices {
            Some(Ok(d)) => d.clone(),
            Some(Err(e)) => {
                ui.colored_label(theme::RED, e);
                if theme::ghost(ui, "Try again").clicked() {
                    self.studio.refresh();
                }
                return;
            }
            None => return,
        };
        let s = &mut self.project.rec;

        theme::section(ui, "Record");
        theme::segmented(ui, &mut s.kind, &[(RecKind::Screen, "🖥 Screen"), (RecKind::Window, "🗔 Window"), (RecKind::Camera, "📷 Camera")]);
        let mut refresh = false;
        match s.kind {
            RecKind::Screen if devs.displays.len() > 1 => {
                egui::ComboBox::from_id_salt("rec_display")
                    .width(ui.available_width())
                    .selected_text(devs.displays.get(s.display).map(|d| d.label.clone()).unwrap_or_default())
                    .show_ui(ui, |ui| {
                        for (i, d) in devs.displays.iter().enumerate() {
                            ui.selectable_value(&mut s.display, i, &d.label);
                        }
                    });
            }
            RecKind::Window => {
                ui.horizontal(|ui| {
                    let label = if s.window.is_empty() { "Choose a window…".to_string() } else { s.window.clone() };
                    egui::ComboBox::from_id_salt("rec_window")
                        .width(ui.available_width() - 42.0)
                        .truncate()
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for w in &devs.windows {
                                ui.selectable_value(&mut s.window, w.label.clone(), &w.label);
                            }
                        });
                    if ui.button("⟳").on_hover_text("Refresh windows").clicked() {
                        refresh = true;
                    }
                });
            }
            RecKind::Camera if s.camera.is_none() => {
                s.camera = devs.cameras.first().map(|c| c.0.clone());
            }
            _ => {}
        }

        theme::section(ui, "Camera");
        let cam_before = s.camera.clone();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("rec_cam")
                .width(ui.available_width() - 42.0)
                .truncate()
                .selected_text(s.camera.clone().unwrap_or("No camera".into()))
                .show_ui(ui, |ui| {
                    if s.kind != RecKind::Camera {
                        ui.selectable_value(&mut s.camera, None, "No camera");
                    }
                    for c in &devs.cameras {
                        ui.selectable_value(&mut s.camera, Some(c.0.clone()), &c.0);
                    }
                });
            if ui.button("⟳").on_hover_text("Refresh cameras and microphones").clicked() {
                refresh = true;
            }
        });
        // A camera with its own mic (e.g. an Osmo) brings that mic along.
        if s.camera != cam_before {
            if let Some(name) = &s.camera {
                if devs.mics.iter().any(|m| &m.1 == name) {
                    s.mic = Some(name.clone());
                }
            }
        }
        if let Some(e) = &self.studio.cam_err {
            ui.colored_label(theme::RED, e);
        }
        if s.camera.is_some() && s.kind != RecKind::Camera {
            ui.add(egui::Slider::new(&mut s.cam_scale, theme::MIN_SCALE..=theme::MAX_SCALE).show_value(false).text("Size"));
            ui.horizontal(|ui| {
                for (name, x, y) in [("↖", 0.16, 0.2), ("↗", 0.84, 0.2), ("↙", 0.16, 0.78), ("↘", 0.84, 0.78)] {
                    if ui.button(name).clicked() {
                        s.cam_x = x;
                        s.cam_y = y;
                    }
                }
                ui.label(RichText::new("drag it, scroll or pull a corner to resize").color(theme::MUTED).size(12.0));
            });
        }

        theme::section(ui, "Microphone");
        egui::ComboBox::from_id_salt("rec_mic")
            .width(ui.available_width())
            .truncate()
            .selected_text(s.mic.clone().unwrap_or("No microphone".into()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.mic, None, "No microphone");
                for m in &devs.mics {
                    ui.selectable_value(&mut s.mic, Some(m.1.clone()), &m.1);
                }
            });
        let mic_on = s.mic.is_some();
        theme::meter(ui, self.studio.mic_lvl, ui.available_width(), mic_on);
        if mic_on && s.mic.as_ref().map(|n| !devs.mics.iter().any(|m| &m.1 == n)).unwrap_or(false) {
            ui.colored_label(theme::YELLOW, "This microphone is not connected.");
        }

        if s.kind != RecKind::Camera {
            theme::section(ui, "Computer sound");
            ui.checkbox(&mut s.system_audio, "Record sound from apps");
            theme::meter(ui, self.studio.sys_lvl, ui.available_width(), s.system_audio);
            theme::section(ui, "Options");
            ui.checkbox(&mut s.cursor, "Show mouse pointer");
        }
        if let Some(e) = &self.studio.screen_err {
            ui.colored_label(theme::RED, e);
        }

        ui.add_space(12.0);
        ui.label(RichText::new("Recordings are saved in the project folder and added to the Edit timeline.").color(theme::MUTED).size(12.0));
        if refresh {
            self.studio.refresh();
        }
    }

    /// Zoom-like bar: mic, camera, start/stop, timer.
    fn controls_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("rec_controls")
            .exact_height(92.0)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(18, 12)))
            .show(ctx, |ui| {
                let total = 64.0 * 2.0 + 16.0 * 3.0 + 220.0;
                let x0 = (ui.available_width() - total) / 2.0;
                ui.horizontal(|ui| {
                    ui.add_space(x0.max(0.0));
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let recording = self.rec.is_some();
                    let s = &mut self.project.rec;

                    let mic_on = s.mic.is_some();
                    let r = ui.add_enabled_ui(!recording, |ui| theme::round_button(ui, "🎤", if mic_on { "Mute" } else { "Unmute" }, mic_on, false)).inner;
                    if r.clicked() {
                        if mic_on {
                            self.studio.last_mic = s.mic.take();
                        } else {
                            s.mic = self.studio.last_mic.clone().or_else(|| match &self.studio.devices {
                                Some(Ok(d)) => d.default_mic.and_then(|i| d.mics.get(i)).map(|m| m.1.clone()),
                                _ => None,
                            });
                        }
                    }
                    let cam_on = s.camera.is_some();
                    let can_toggle = !recording && s.kind != RecKind::Camera;
                    let r = ui.add_enabled_ui(can_toggle, |ui| theme::round_button(ui, "📷", if cam_on { "Stop video" } else { "Start video" }, cam_on, false)).inner;
                    if r.clicked() {
                        if cam_on {
                            self.studio.last_cam = s.camera.take();
                        } else {
                            s.camera = self.studio.last_cam.clone().or_else(|| match &self.studio.devices {
                                Some(Ok(d)) => d.cameras.first().map(|c| c.0.clone()),
                                _ => None,
                            });
                        }
                    }

                    // Big start/stop.
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(220.0, 52.0), Sense::click());
                    let p = ui.painter();
                    let (label, fill) = match &self.rec {
                        None => ("⏺  Start recording".to_string(), theme::RED),
                        Some(r) if r.is_stopping() => ("Saving…".to_string(), theme::SURFACE2),
                        Some(r) => (format!("■  Stop   {}", clock(r.started.elapsed().as_secs_f64())), theme::SURFACE2),
                    };
                    let fill = if resp.hovered() && self.rec.is_none() { Color32::from_rgb(248, 90, 90) } else { fill };
                    p.rect_filled(rect, 26, fill);
                    if self.rec.is_some() {
                        p.rect_stroke(rect, 26, Stroke::new(1.5_f32, theme::RED), StrokeKind::Inside);
                    }
                    p.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(16.0), Color32::WHITE);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        match &mut self.rec {
                            None => self.start_recording(),
                            Some(r) => r.request_stop(),
                        }
                    }
                });
                if let Some(e) = &self.studio.error {
                    ui.vertical_centered(|ui| ui.colored_label(theme::RED, e));
                }
            });
    }

    /// The live picture: final composition, or one source alone.
    fn stage(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(20, 14)))
            .show(ctx, |ui| {
                let kind = self.project.rec.kind;
                let has_screen = kind != RecKind::Camera;
                let has_cam = self.project.rec.camera.is_some();
                let mut views = vec![];
                if has_screen {
                    views.push((View::Final, "Final video"));
                    views.push((View::Screen, if kind == RecKind::Window { "Window" } else { "Screen" }));
                }
                if has_cam {
                    views.push((View::Camera, "Camera"));
                }
                let mut view = self.studio.view.filter(|v| views.iter().any(|(x, _)| x == v)).unwrap_or(views.first().map(|v| v.0).unwrap_or(View::Camera));

                ui.horizontal(|ui| {
                    if views.len() > 1 {
                        theme::segmented(ui, &mut view, &views);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if kind != RecKind::Camera {
                            audio_chip(ui, "🔊", "Computer", self.studio.sys_lvl, self.project.rec.system_audio);
                        }
                        let mic_name = self.project.rec.mic.clone().unwrap_or("Muted".into());
                        audio_chip(ui, "🎤", &mic_name, self.studio.mic_lvl, self.project.rec.mic.is_some());
                    });
                });
                self.studio.view = Some(view);
                ui.add_space(10.0);

                let avail = ui.available_rect_before_wrap();
                let main_tex = if view == View::Camera || !has_screen { &self.studio.cam_tex } else { &self.studio.screen_tex };
                let ratio = main_tex.aspect().unwrap_or(16.0 / 9.0);
                let mut size = Vec2::new(avail.width(), avail.width() / ratio);
                if size.y > avail.height() {
                    size = Vec2::new(avail.height() * ratio, avail.height());
                }
                let rect = Rect::from_center_size(avail.center(), size);
                let resp = ui.allocate_rect(rect, Sense::drag());
                let p = ui.painter_at(rect.expand(4.0));
                p.rect_filled(rect, 12, Color32::BLACK);
                match &main_tex.tex {
                    Some(t) => {
                        egui::Image::new((t.id(), rect.size())).corner_radius(12).paint_at(ui, rect);
                    }
                    None => {
                        let msg = if view != View::Camera && has_screen {
                            let no_window = kind == RecKind::Window
                                && !matches!(&self.studio.screen_key, Some((Source::Window(_), _)));
                            if no_window {
                                "Choose a window on the right".to_string()
                            } else {
                                self.studio.screen_err.clone().unwrap_or("Starting preview…".into())
                            }
                        } else {
                            self.studio.cam_err.clone().unwrap_or(if has_cam { "Starting camera…".into() } else { "No camera".into() })
                        };
                        p.text(rect.center(), Align2::CENTER_CENTER, msg, FontId::proportional(15.0), theme::MUTED);
                    }
                }

                // Camera where it will sit in the video.
                if view == View::Final && has_cam {
                    let s = &self.project.rec;
                    let car = self.studio.cam_tex.aspect().unwrap_or(16.0 / 9.0);
                    let w = s.cam_scale * rect.width();
                    let h = w / car;
                    let cr = Rect::from_center_size(Pos2::new(rect.left() + s.cam_x * rect.width(), rect.top() + s.cam_y * rect.height()), Vec2::new(w, h));
                    match &self.studio.cam_tex.tex {
                        Some(t) => {
                            egui::Image::new((t.id(), cr.size())).paint_at(ui, cr);
                        }
                        None => {
                            p.rect_filled(cr, 0, theme::SURFACE);
                            p.text(cr.center(), Align2::CENTER_CENTER, "📷", FontId::proportional(18.0), theme::MUTED);
                        }
                    }
                    let hpos = resp.hover_pos();
                    let hover = hpos.map(|h| cr.expand(8.0).contains(h)).unwrap_or(false);
                    p.rect_stroke(cr, 0, Stroke::new(if hover { 2.0 } else { 1.0_f32 }, if hover { theme::ACCENT } else { Color32::from_white_alpha(60) }), StrokeKind::Outside);
                    let editable = self.rec.is_none();
                    if hover && editable {
                        theme::corner_handles(&p, cr);
                        let corner = hpos.map(|h| theme::on_corner(cr, h)).unwrap_or(false);
                        ui.ctx().set_cursor_icon(if corner || self.studio.cam_resize { egui::CursorIcon::ResizeNwSe } else { egui::CursorIcon::Grab });
                        theme::scroll_scale(ui, &mut self.project.rec.cam_scale);
                    }
                    if resp.drag_started() {
                        self.studio.cam_resize = resp.interact_pointer_pos().map(|h| theme::on_corner(cr, h)).unwrap_or(false);
                    }
                    if resp.dragged() && editable {
                        let s = &mut self.project.rec;
                        if self.studio.cam_resize {
                            if let Some(h) = resp.interact_pointer_pos() {
                                s.cam_scale = theme::corner_scale(rect, cr.center(), h);
                            }
                        } else {
                            let d = resp.drag_delta();
                            s.cam_x = (s.cam_x + d.x / rect.width()).clamp(0.0, 1.0);
                            s.cam_y = (s.cam_y + d.y / rect.height()).clamp(0.0, 1.0);
                        }
                    }
                }

                if let Some(r) = &self.rec {
                    p.rect_stroke(rect, 12, Stroke::new(3.0_f32, theme::RED), StrokeKind::Outside);
                    let badge = Rect::from_min_size(rect.min + Vec2::new(14.0, 14.0), Vec2::new(110.0, 30.0));
                    p.rect_filled(badge, 15, Color32::from_black_alpha(170));
                    let blink = (r.started.elapsed().as_millis() / 600) % 2 == 0;
                    if blink {
                        p.circle_filled(badge.left_center() + Vec2::new(16.0, 0.0), 6.0, theme::RED);
                    }
                    p.text(badge.left_center() + Vec2::new(30.0, 0.0), Align2::LEFT_CENTER, format!("REC {}", clock(r.started.elapsed().as_secs_f64())), FontId::proportional(14.0), Color32::WHITE);
                }
            });
    }

    fn start_recording(&mut self) {
        let Some(dir) = self.dir.clone() else { return };
        let Some(Ok(d)) = self.studio.devices.clone() else { return };
        let s = self.project.rec.clone();
        let r = resolve(&s, &d);
        let source = match r.source {
            Ok(x) => x,
            Err(e) => {
                self.studio.error = Some(e);
                return;
            }
        };
        if source == Source::CameraOnly && r.camera.is_none() {
            self.studio.error = Some("Choose a camera to record.".into());
            return;
        }
        let opts = Options {
            source,
            camera: r.camera,
            mic: r.mic,
            system_audio: s.system_audio && s.kind != RecKind::Camera,
            cursor: s.cursor,
        };
        self.stop();
        self.save_now();
        self.studio.error = None;
        let cam = self.studio.cam.take();
        match Recording::start(&opts, &dir, cam) {
            Ok(rec) => self.rec = Some(rec),
            Err(e) => {
                self.studio.error = Some(e);
                self.studio.cam_key = None;
            }
        }
    }

    pub(super) fn poll_recording(&mut self, ctx: &egui::Context) {
        if !self.rec.as_ref().map(|r| r.is_finished()).unwrap_or(false) {
            return;
        }
        let (out, cam) = self.rec.take().unwrap().finish();
        // The camera keeps running for the preview.
        self.studio.cam = cam;
        // After the last clip on V1.
        let at = self.project.tracks.iter().find(|t| t.kind == TrackKind::Video).map(|t| t.end()).unwrap_or(0.0);
        let files: Vec<PathBuf> = [&out.screen, &out.camera].into_iter().flatten().cloned().collect();
        let before = self.project.media.len();
        self.import(ctx, files);
        let new: Vec<MediaItem> = self.project.media[before..].to_vec();
        let find = |p: &Option<PathBuf>| p.as_ref().and_then(|p| new.iter().find(|m| &m.path == p).cloned());
        let screen = find(&out.screen);
        let mut camera = find(&out.camera);
        // Some cameras letterbox their picture; cut the black bars off the overlay.
        if let Some(c) = camera.as_mut() {
            if let Some(cr) = media::detect_crop(c) {
                c.crop = Some(cr);
                c.width = cr[0];
                c.height = cr[1];
                if let Some(m) = self.project.media.iter_mut().find(|m| m.id == c.id) {
                    *m = c.clone();
                }
                self.load_thumb(ctx, c);
            }
        }
        match (screen, camera) {
            (Some(s), cam) => {
                let sid = self.place_media(s.id, at, None);
                if let (Some(c), Some(sid)) = (cam, sid) {
                    let below = self.project.track_of(sid);
                    if let Some(id) = self.place_media(c.id, at, below) {
                        // Both files end when they were stopped, so their starts follow from lengths.
                        let lead = (c.duration - s.duration) - out.camera_stop_after_screen;
                        let (mut start, mut src_in) = (at, 0.0);
                        if lead >= 0.0 {
                            src_in = lead.min((c.duration - 0.5).max(0.0));
                        } else {
                            start = at - lead;
                        }
                        let src_out = (src_in + s.duration).min(c.duration);
                        let ratio = self.project.aspect.ratio();
                        let ar = if c.height > 0 { c.width as f32 / c.height as f32 } else { 16.0 / 9.0 };
                        let fit = crate::model::fit(ar, ratio, 1.0).0 / ratio;
                        let rec = self.project.rec.clone();
                        for l in self.project.linked(id) {
                            if let Some(x) = self.project.clip_mut(l) {
                                x.start = start;
                                x.src_in = src_in;
                                x.src_out = src_out;
                                x.x = rec.cam_x;
                                x.y = rec.cam_y;
                                x.scale = rec.cam_scale / fit;
                            }
                        }
                    }
                }
                self.say("Recording added to the timeline.");
            }
            (None, Some(c)) => {
                self.add_to_timeline(c.id, None);
                self.say("Recording added to the timeline.");
            }
            (None, None) => self.say("Recording failed: no file was written."),
        }
        self.playhead = at;
        self.scrub_dirty = true;
        self.tab = Tab::Edit;
        self.save_now();
    }
}

fn audio_chip(ui: &mut egui::Ui, icon: &str, name: &str, level: f32, on: bool) {
    egui::Frame::new()
        .fill(theme::SURFACE)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            // Laid out right to left, like the row it sits in.
            ui.horizontal(|ui| {
                theme::meter(ui, level, 70.0, on);
                let short: String = name.chars().take(22).collect();
                ui.label(RichText::new(short).size(12.0).color(if on { theme::TEXT } else { theme::MUTED }));
                ui.label(RichText::new(icon).color(if on { theme::TEXT } else { theme::RED }));
            });
        });
}

fn clock(t: f64) -> String {
    let s = t as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}
