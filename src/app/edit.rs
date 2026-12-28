//! Edit tab: media library, preview, inspector, timeline, export.

use super::*;
use crate::export;
use eframe::egui::{
    Align2, CursorIcon, FontFamily, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

impl App {
    pub(super) fn edit_tab(&mut self, ctx: &egui::Context) {
        self.edit_toolbar(ctx);
        self.timeline(ctx);
        self.library(ctx);
        self.inspector(ctx);
        self.preview_panel(ctx);
        self.export_window(ctx);
    }

    fn edit_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("edit_tools")
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if theme::ghost(ui, "+  Import media").clicked() {
                        if let Some(files) = pick_media() {
                            self.import(ctx, files);
                        }
                    }
                    if theme::ghost(ui, "T  Text").clicked() {
                        self.add_text();
                    }
                    if theme::ghost(ui, "CC  Captions").on_hover_text("Turn speech into captions").clicked() {
                        self.sel = Sel::Captions;
                    }
                    ui.add_space(8.0);
                    if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).on_hover_text("Undo  ⌘Z").clicked() {
                        self.do_undo();
                    }
                    if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo")).on_hover_text("Redo  ⇧⌘Z").clicked() {
                        self.do_redo();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut a = self.project.aspect;
                        egui::ComboBox::from_id_salt("aspect")
                            .width(110.0)
                            .selected_text(a.label())
                            .show_ui(ui, |ui| {
                                for x in Aspect::ALL {
                                    ui.selectable_value(&mut a, x, x.label());
                                }
                                if let Some(m) = self.first_video() {
                                    let x = Aspect::of(m.width, m.height);
                                    ui.selectable_value(&mut a, x, format!("Like the video ({})", x.label()));
                                }
                            });
                        ui.label(RichText::new("Format").color(theme::MUTED));
                        if a != self.project.aspect {
                            self.project.aspect = a;
                            self.stop();
                        }
                    });
                });
            });
    }

    fn library(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("library")
            .default_width(210.0)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::same(14)))
            .show(ctx, |ui| {
            title(ui, "Media");
            ui.add_space(4.0);
            if self.project.media.is_empty() {
                ui.weak("Drag video, audio or image files into the window.");
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                let items = self.project.media.clone();
                for m in items {
                    let selected = self.sel == Sel::Media(m.id);
                    let resp = ui
                        .dnd_drag_source(egui::Id::new(("media", m.id)), m.id, |ui| {
                            egui::Frame::new()
                                .fill(if selected { theme::SURFACE2 } else { theme::SURFACE })
                                .stroke(Stroke::new(1.0_f32, if selected { theme::ACCENT } else { theme::SURFACE }))
                                .corner_radius(10)
                                .inner_margin(6)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    if let Some(t) = self.thumbs.get(&m.id) {
                                        ui.add(egui::Image::new((t.id(), Vec2::new(160.0, 90.0))).corner_radius(6));
                                    } else {
                                        let (r, _) = ui.allocate_exact_size(Vec2::new(160.0, 40.0), Sense::hover());
                                        ui.painter().rect_filled(r, 3, C_AUDIO.gamma_multiply(0.6));
                                        ui.painter().text(r.center(), Align2::CENTER_CENTER, "♫ audio", FontId::proportional(14.0), Color32::WHITE);
                                    }
                                    ui.label(egui::RichText::new(m.name()).small());
                                    let d = if m.kind == MediaKind::Image { "image".into() } else { fmt_time(m.duration) };
                                    ui.weak(egui::RichText::new(d).small());
                                });
                        })
                        .response;
                    let resp = resp.interact(Sense::click());
                    if resp.clicked() {
                        self.sel = Sel::Media(m.id);
                    }
                    if resp.double_clicked() {
                        self.add_to_timeline(m.id, None);
                    }
                    resp.on_hover_text("Drag to the timeline, or double-click to add at the end");
                }
            });
        });
    }

    fn inspector(&mut self, ctx: &egui::Context) {
        let wide = self.sel == Sel::Captions;
        egui::SidePanel::right("inspector")
            .default_width(270.0)
            .min_width(if wide { 380.0 } else { 200.0 })
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::same(14)))
            .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.sel {
                Sel::Captions => self.captions_panel(ui),
                Sel::None => {
                    title(ui, "Properties");
                    ui.weak("Select a clip or text on the timeline.");
                    ui.add_space(12.0);
                    ui.weak("Space play/pause\nS split the selected clip\n⇧S split everything at the playhead\n⌫ delete\n⌘ or ⇧ click: pick more clips\n⌘Z undo, ⇧⌘Z redo\n← → frame step (⇧ 1 s)");
                }
                Sel::Media(id) => {
                    let Some(m) = self.project.media(id).cloned() else { return };
                    title(ui, "Media");
                    ui.label(m.name());
                    ui.weak(format!("{:?}  {}x{}  {}", m.kind, m.width, m.height, fmt_time(m.duration)));
                    if ui.button("Add to timeline").clicked() {
                        self.add_to_timeline(id, None);
                    }
                    if ui.button("Add at the playhead").on_hover_text("Goes on the first track with room").clicked() {
                        self.place_media(id, self.playhead, None);
                    }
                    if m.kind != MediaKind::Audio
                        && ui.button("Put over the video").on_hover_text("At the playhead, small in a corner, on the track above").clicked()
                    {
                        self.add_on_top(id);
                    }
                    if ui.button("Remove from project").clicked() {
                        self.delete_selected();
                    }
                }
                Sel::Clip(id) => {
                    let Some(ti) = self.project.track_of(id) else { return };
                    let kind = self.project.tracks[ti].kind;
                    let locked = self.project.tracks[ti].locked;
                    let label = self.project.track_label(ti);
                    let linked = self.project.linked(id);
                    let Some(c0) = self.project.clip(id).cloned() else { return };
                    let m = self.project.media(c0.media).cloned();
                    let is_image = m.as_ref().map(|m| m.kind == MediaKind::Image).unwrap_or(false);
                    // Volume lives on the sound: this clip, or the linked one on an audio track.
                    let p = &self.project;
                    let sound = if kind == TrackKind::Audio {
                        Some(id)
                    } else {
                        linked.iter().copied().find(|&l| p.track_of(l).map(|i| p.tracks[i].kind == TrackKind::Audio).unwrap_or(false))
                    };
                    let mut vol = sound.and_then(|s| p.clip(s)).map(|c| c.volume);
                    let mut c = c0.clone();
                    let mut unlink = false;
                    let has_before = self.project.tracks[ti].clip_before(&c0).is_some();
                    let room_before = has_before || c0.start > 1.0 / FPS;
                    let next = self.project.tracks[ti].clip_after(&c0).map(|n| (n.id, n.transition.clone()));
                    let mut next_tr = next.as_ref().and_then(|n| n.1.clone());

                    title(ui, if kind == TrackKind::Video { "Clip" } else { "Audio" });
                    if let Some(m) = &m {
                        ui.label(m.name());
                    }
                    ui.weak(format!("{label}  ·  starts {}  ·  length {}", fmt_time(c.start), fmt_time(c.duration())));
                    let n = self.selected_clips().len();
                    if n > 1 {
                        ui.label(RichText::new(format!("{n} clips picked. They move together.")).color(theme::YELLOW));
                    }
                    let tip = if n > 1 { "The first picked clip starts at the playhead, the rest keep their spacing" } else { "Starts at the playhead; clips behind it move back to make room" };
                    if ui.add_enabled(!locked, egui::Button::new(if n > 1 { "Move them to the playhead" } else { "Move to the playhead" })).on_hover_text(tip).clicked() {
                        self.move_to_playhead();
                        return;
                    }
                    ui.weak("⌘ or ⇧ click more clips to move them together.");
                    if locked {
                        ui.colored_label(theme::YELLOW, format!("{label} is locked. Unlock it on the timeline to change this clip."));
                    }
                    ui.add_enabled_ui(!locked, |ui| {
                        ui.separator();
                        if let Some(v) = vol.as_mut() {
                            volume_slider(ui, v);
                        }
                        if kind == TrackKind::Video {
                            ui.label("Size and position");
                            let mut pct = (c.scale * 100.0).round();
                            if ui.add(egui::Slider::new(&mut pct, 5.0..=200.0).suffix("%").max_decimals(0).text("Size")).changed() {
                                c.scale = pct / 100.0;
                            }
                            ui.horizontal_wrapped(|ui| {
                                for (name, x, y) in [("↖", 0.16, 0.2), ("↗", 0.84, 0.2), ("↙", 0.16, 0.78), ("↘", 0.84, 0.78), ("Center", 0.5, 0.5)] {
                                    if ui.button(name).clicked() {
                                        c.x = x;
                                        c.y = y;
                                    }
                                }
                                if ui.button("Fill frame").on_hover_text("Full size, centered").clicked() {
                                    c.scale = 1.0;
                                    c.x = 0.5;
                                    c.y = 0.5;
                                }
                            });
                            ui.weak("Tip: drag it in the preview, scroll or pull a corner to resize.");
                        }
                        if is_image {
                            let mut d = c.src_out - c.src_in;
                            ui.add(egui::Slider::new(&mut d, 0.5..=60.0).text("Duration s"));
                            c.src_out = c.src_in + d;
                        } else {
                            ui.separator();
                            ui.label("Speed");
                            ui.horizontal_wrapped(|ui| {
                                for x in [0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 8.0] {
                                    if ui.selectable_label((c.speed - x).abs() < 1e-6, format!("{x}×")).clicked() {
                                        c.speed = x;
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut c.speed).range(0.1..=16.0).speed(0.01).max_decimals(2).suffix("×"))
                                    .on_hover_text("How many times faster. Below 1 is slow motion. Drag or click to type.");
                                ui.weak(format!("length {}", fmt_time(c.duration())));
                            });
                            ui.separator();
                        }
                        ui.label("Fades");
                        ui.add(egui::Slider::new(&mut c.fade_in, 0.0..=5.0).text("Fade in s"));
                        ui.add(egui::Slider::new(&mut c.fade_out, 0.0..=5.0).text("Fade out s"));
                        if kind == TrackKind::Video {
                            ui.separator();
                            let note = (!has_before).then_some("No clip right before this one: it blends with the tracks below, around its start.");
                            transition_picker(ui, "Transition in", &mut c.transition, room_before, note);
                            ui.separator();
                            if next.is_some() {
                                transition_picker(ui, "Transition out", &mut next_tr, true, None);
                            } else {
                                let note = "No clip right after this one: it blends into the tracks below, around its end.";
                                transition_picker(ui, "Transition out", &mut c.out, true, Some(note));
                            }
                            ui.separator();
                            ui.label("Filter");
                            ui.horizontal_wrapped(|ui| {
                                for (name, b, ct, s) in [
                                    ("Original", 0.0, 1.0, 1.0),
                                    ("B&W", 0.0, 1.1, 0.0),
                                    ("Vivid", 0.02, 1.15, 1.5),
                                    ("Faded", 0.06, 0.8, 0.7),
                                    ("Moody", -0.08, 1.25, 0.8),
                                ] {
                                    if ui.small_button(name).clicked() {
                                        c.brightness = b;
                                        c.contrast = ct;
                                        c.saturation = s;
                                    }
                                }
                            });
                            ui.label("Adjust");
                            ui.add(egui::Slider::new(&mut c.brightness, -0.5..=0.5).text("Brightness"));
                            ui.add(egui::Slider::new(&mut c.contrast, 0.5..=2.0).text("Contrast"));
                            ui.add(egui::Slider::new(&mut c.saturation, 0.0..=3.0).text("Saturation"));
                        }
                        if c.link.is_some() {
                            ui.separator();
                            unlink = ui
                                .button("Unlink picture and sound")
                                .on_hover_text("Then they move, trim and delete on their own")
                                .clicked();
                        }
                    });
                    if let Some((nid, tr)) = next {
                        if tr != next_tr {
                            if let Some(x) = self.project.clip_mut(nid) {
                                x.transition = next_tr;
                            }
                        }
                    }
                    c.fade_in = c.fade_in.min(c.duration());
                    c.fade_out = c.fade_out.min(c.duration());
                    let speed_changed = c.speed != c0.speed;
                    let longer = c.duration() > c0.duration() + 1e-6;
                    if c != c0 {
                        if let Some(x) = self.project.clip_mut(id) {
                            *x = c.clone();
                        }
                    }
                    if speed_changed {
                        for l in linked.iter().filter(|&&l| l != id) {
                            if let Some(x) = self.project.clip_mut(*l) {
                                x.speed = c.speed;
                            }
                        }
                    }
                    if let (Some(s), Some(v)) = (sound, vol) {
                        if let Some(x) = self.project.clip_mut(s) {
                            x.volume = v;
                        }
                    }
                    if longer {
                        for l in self.project.linked(id) {
                            self.project.push_behind(l, 0);
                        }
                    }
                    if unlink {
                        self.unlink();
                    }
                }
                Sel::Text(id) => {
                    let Some(i) = self.project.texts.iter().position(|c| c.id == id) else { return };
                    let c = &mut self.project.texts[i];
                    title(ui, "Text");
                    ui.add(egui::TextEdit::multiline(&mut c.text).desired_rows(3));
                    ui.add(egui::Slider::new(&mut c.size, 16.0..=300.0).text("Size"));
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        ui.color_edit_button_srgb(&mut c.color);
                        ui.checkbox(&mut c.background, "Background");
                    });
                    ui.add(egui::Slider::new(&mut c.x, 0.0..=1.0).text("X"));
                    ui.add(egui::Slider::new(&mut c.y, 0.0..=1.0).text("Y"));
                    ui.add(egui::Slider::new(&mut c.duration, 0.2..=60.0).text("Duration s"));
                    ui.horizontal_wrapped(|ui| {
                        for (name, x, y) in [("Top", 0.5, 0.12), ("Center", 0.5, 0.5), ("Bottom", 0.5, 0.85)] {
                            if ui.small_button(name).clicked() {
                                c.x = x;
                                c.y = y;
                            }
                        }
                    });
                    ui.weak("Tip: drag the text in the preview.");
                }
            });
        });
    }

    fn timeline(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("timeline")
            .resizable(true)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 10)))
            .default_height(RULER_H + CAP_H + TEXT_H + 2.0 * VIDEO_H + 2.0 * AUDIO_H + 6.0 * GAP + 80.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let label = if self.playback.is_some() { "⏸" } else { "▶" };
                    if ui.button(label).clicked() {
                        self.toggle_play();
                    }
                    ui.monospace(format!("{} / {}", fmt_time(self.playhead), fmt_time(self.project.duration())));
                    ui.separator();
                    let mut pick: Option<Option<String>> = None;
                    let shown = if self.audio_dev.is_empty() { "No sound output".to_string() } else { self.audio_dev.clone() };
                    egui::ComboBox::from_id_salt("audio_out")
                        .width(170.0)
                        .truncate()
                        .selected_text(format!("🔊 {shown}"))
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(self.audio_choice.is_none(), "System default").clicked() {
                                pick = Some(None);
                            }
                            for n in output::names() {
                                if ui.selectable_label(self.audio_choice.as_deref() == Some(n.as_str()), &n).clicked() {
                                    pick = Some(Some(n));
                                }
                            }
                        })
                        .response
                        .on_hover_text("Where the preview sound plays");
                    if let Some(c) = pick {
                        self.set_output(c);
                    }
                    ui.separator();
                    if ui.button("✂ Split").on_hover_text("Cut the selected clip at the playhead  (S)").clicked() {
                        self.split();
                    }
                    if ui
                        .button("✂ Split all")
                        .on_hover_text("Cut everything at the playhead: video, sound, text, captions. Locked tracks stay whole.  (⇧S)")
                        .clicked()
                    {
                        self.split_all();
                    }
                    if ui.add_enabled(self.sel != Sel::None, egui::Button::new("🗑 Delete")).clicked() {
                        self.delete_selected();
                    }
                    ui.menu_button("+ Track", |ui| self.add_track_menu(ui));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::Slider::new(&mut self.zoom, 10.0..=400.0).logarithmic(true).show_value(false));
                        ui.label("Zoom");
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.timeline_tracks(ui));
            });
    }

    /// Timeline rows top to bottom: captions, texts, video tracks (top layer
    /// first), audio tracks. With each row's height.
    fn rows(&self) -> Vec<(Row, f32)> {
        let mut rows = vec![];
        if self.project.shows_captions() {
            rows.push((Row::Captions, CAP_H));
        }
        if self.project.shows_texts() {
            rows.push((Row::Texts, TEXT_H));
        }
        let t = &self.project.tracks;
        for i in (0..t.len()).rev().filter(|&i| t[i].kind == TrackKind::Video) {
            rows.push((Row::Track(i), VIDEO_H));
        }
        for i in (0..t.len()).filter(|&i| t[i].kind == TrackKind::Audio) {
            rows.push((Row::Track(i), AUDIO_H));
        }
        rows
    }

    /// Items of the + Track menu.
    fn add_track_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Video track").clicked() {
            self.project.add_track(TrackKind::Video);
            ui.close();
        }
        if ui.button("Audio track").clicked() {
            self.project.add_track(TrackKind::Audio);
            ui.close();
        }
        if ui.add_enabled(!self.project.shows_texts(), egui::Button::new("Text track")).clicked() {
            self.project.text_track = true;
            ui.close();
        }
        if ui
            .add_enabled(!self.project.shows_captions(), egui::Button::new("Caption track"))
            .on_hover_text("Then generate captions from speech, import an .srt or type them")
            .clicked()
        {
            self.project.caption_track = true;
            self.sel = Sel::Captions;
            ui.close();
        }
    }

    /// Frames side by side across clip `r` (only the `visible` part is drawn).
    /// Falls back to the single thumbnail until the filmstrip is ready.
    fn paint_strip(&self, painter: &egui::Painter, visible: Rect, r: Rect, media: u64, src_in: f64, speed: f64, zoom: f32) {
        if visible.width() <= 0.0 {
            return;
        }
        let p = painter.with_clip_rect(visible.shrink(1.0));
        let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let Some(s) = self.strips.get(&media).filter(|s| !s.frames.is_empty()) else {
            if let Some(tex) = self.thumbs.get(&media) {
                let tr = Rect::from_min_size(r.min, Vec2::new(r.height() * 16.0 / 9.0, r.height()));
                p.image(tex.id(), tr, full, Color32::WHITE);
            }
            return;
        };
        let tw = (r.height() * s.aspect).max(8.0);
        // Tiles stay put relative to the clip, so scrolling does not make them swim.
        let first = ((visible.left() - r.left()) / tw).floor().max(0.0) as usize;
        let mut x = r.left() + first as f32 * tw;
        while x < visible.right() {
            let t = (x + tw / 2.0 - r.left()) / zoom;
            let src = src_in + t as f64 * speed;
            let i = ((src / s.step) as usize).min(s.frames.len() - 1);
            p.image(s.frames[i].id(), Rect::from_min_size(Pos2::new(x, r.top()), Vec2::new(tw, r.height())), full, Color32::WHITE);
            x += tw;
        }
    }

    fn timeline_tracks(&mut self, ui: &mut egui::Ui) {
        let rows = self.rows();
        let total = self.project.duration().max(10.0) + 5.0;
        let height = (RULER_H + rows.iter().map(|(_, h)| h + GAP).sum::<f32>() + 14.0).max(if rows.is_empty() { 120.0 } else { 0.0 });
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
        let lane_x0 = rect.left() + HEAD_W;
        let lanes = Rect::from_min_max(Pos2::new(lane_x0, rect.top()), rect.max);
        let view_w = lanes.width().max(1.0);

        // Zoom with ⌘ + scroll or pinch, keeping the time under the pointer in place.
        if let Some(h) = resp.hover_pos().filter(|h| h.x > lane_x0) {
            let zd = ui.input(|i| i.zoom_delta());
            if zd != 1.0 {
                let t = (h.x - lane_x0 + self.tl_scroll) / self.zoom;
                self.zoom = (self.zoom * zd).clamp(10.0, 400.0);
                self.tl_scroll = t * self.zoom - (h.x - lane_x0);
            } else {
                let dx = ui.input(|i| i.smooth_scroll_delta.x);
                self.tl_scroll -= dx;
            }
        }
        let zoom = self.zoom;
        let content_w = total as f32 * zoom;
        let max_scroll = (content_w - view_w + 40.0).max(0.0);
        // Keep the playhead in view while playing.
        if self.playback.is_some() {
            let px = self.playhead as f32 * zoom - self.tl_scroll;
            if px > view_w - 40.0 || px < 0.0 {
                self.tl_scroll = self.playhead as f32 * zoom - view_w * 0.2;
            }
        }
        self.tl_scroll = self.tl_scroll.clamp(0.0, max_scroll);
        let scroll = self.tl_scroll;
        let x_of = |t: f64| lane_x0 + t as f32 * zoom - scroll;
        let t_of = |x: f32| ((x - lane_x0 + scroll) / zoom).max(0.0) as f64;

        let painter = ui.painter_at(rect);
        let lp = painter.with_clip_rect(lanes);

        // Ruler
        let ruler = Rect::from_min_size(rect.min, Vec2::new(width, RULER_H));
        painter.rect_filled(ruler, 0, theme::PANEL);
        let step = [0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0]
            .into_iter()
            .find(|s| *s as f32 * zoom >= 70.0)
            .unwrap_or(600.0);
        let mut t = (t_of(lane_x0) / step).floor() * step;
        while t <= total && x_of(t) < rect.right() {
            let x = x_of(t);
            lp.line_segment([Pos2::new(x, ruler.bottom() - 7.0), Pos2::new(x, ruler.bottom())], Stroke::new(1.0_f32, Color32::GRAY));
            lp.text(Pos2::new(x + 3.0, ruler.top() + 3.0), Align2::LEFT_TOP, fmt_time(t), FontId::monospace(10.0), Color32::GRAY);
            t += step;
        }

        // Row rects.
        let mut y = ruler.bottom() + GAP;
        let row_rects: Vec<(Row, Rect)> = rows
            .iter()
            .map(|(row, h)| {
                let r = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(width, *h));
                y += h + GAP;
                (*row, r)
            })
            .collect();
        let row_at = |pos: Pos2| row_rects.iter().find(|(_, r)| r.y_range().contains(pos.y)).map(|(row, _)| *row);

        // Headers and lanes.
        let track_count = self.project.tracks.len();
        let mut toggles: Vec<(Rect, Row, bool)> = vec![];
        for (row, r) in &row_rects {
            if self.project.tracks.len() != track_count {
                break;
            }
            let head = Rect::from_min_max(r.min, Pos2::new(lane_x0 - 4.0, r.bottom()));
            let lane = Rect::from_min_max(Pos2::new(lane_x0, r.top()), r.max);
            let (badge, name, color, locked, off) = self.row_info(*row);
            let dragged = matches!((&self.drag, row), (Drag::Track { cur }, Row::Track(i)) if cur == i);
            painter.rect_filled(head, 6, if dragged { theme::SURFACE2 } else { theme::SURFACE });
            if dragged {
                painter.rect_stroke(head, 6, Stroke::new(1.5_f32, theme::ACCENT), StrokeKind::Inside);
            }
            lp.rect_filled(lane, 4, theme::BG);
            // One line: badge, name, then lock and hide/mute on the right.
            let cy = head.center().y;
            let br = Rect::from_center_size(Pos2::new(head.left() + 21.0, cy), Vec2::new(30.0, 18.0));
            painter.rect_filled(br, 4, color.gamma_multiply(0.85));
            painter.text(br.center(), Align2::CENTER_CENTER, badge, FontId::proportional(11.0), Color32::WHITE);
            let s = 20.0;
            let off_r = Rect::from_center_size(Pos2::new(head.right() - 4.0 - s / 2.0, cy), Vec2::splat(s));
            let lock_r = off_r.translate(Vec2::new(-(s + 4.0), 0.0));
            let name_clip = Rect::from_min_max(Pos2::new(br.right() + 6.0, head.top()), Pos2::new(lock_r.left() - 4.0, head.bottom()));
            painter.with_clip_rect(name_clip).text(Pos2::new(name_clip.left(), cy), Align2::LEFT_CENTER, name, FontId::proportional(12.0), theme::TEXT);
            let audio = matches!(row, Row::Track(i) if self.project.tracks[*i].kind == TrackKind::Audio);
            paint_toggle(&painter, lock_r, Icon::Lock, locked);
            paint_toggle(&painter, off_r, if audio { Icon::Speaker } else { Icon::Eye }, off);
            toggles.push((lock_r, *row, false));
            toggles.push((off_r, *row, true));
            if locked {
                // Hatch a locked lane.
                let mut x = lane.left() - lane.height();
                while x < lane.right() {
                    lp.line_segment(
                        [Pos2::new(x, lane.bottom()), Pos2::new(x + lane.height(), lane.top())],
                        Stroke::new(1.0_f32, Color32::from_white_alpha(10)),
                    );
                    x += 10.0;
                }
            }
            let hr = ui.interact(head, ui.id().with(("track_head", *row)), Sense::click());
            hr.on_hover_text(match row {
                Row::Captions => "Captions. Drag one to move it, Shift+drag to move all of them. Right-click to add or delete tracks.",
                Row::Texts => "Texts. Right-click to add or delete tracks.",
                Row::Track(_) => "Drag up or down to reorder. Right-click for more.",
            })
            .context_menu(|ui| {
                self.add_track_menu(ui);
                ui.separator();
                if let Row::Track(i) = row {
                    let (i, p) = (*i, &mut self.project);
                    for (label, up) in [("Move up", true), ("Move down", false)] {
                        let to = p.track_neighbor(i, up);
                        if ui.add_enabled(to.is_some(), egui::Button::new(label)).clicked() {
                            p.move_track(i, to.unwrap());
                            ui.close();
                        }
                    }
                }
                let can = match row {
                    Row::Track(i) => self.project.tracks[*i].clips.is_empty(),
                    Row::Texts => self.project.texts.is_empty(),
                    Row::Captions => self.project.captions.is_empty(),
                };
                if ui
                    .add_enabled(can, egui::Button::new("Delete track"))
                    .on_disabled_hover_text("Only an empty track can be deleted")
                    .clicked()
                {
                    match row {
                        Row::Track(i) => {
                            self.project.tracks.remove(*i);
                        }
                        Row::Texts => self.project.text_track = false,
                        Row::Captions => self.project.caption_track = false,
                    }
                    ui.close();
                }
            });
        }
        // A track was added or deleted from a header menu: the rows are stale, draw again.
        if self.project.tracks.len() != track_count {
            ui.ctx().request_repaint();
            return;
        }
        for (r, row, off) in &toggles {
            let tr = ui.interact(*r, ui.id().with(("toggle", *row, *off)), Sense::click());
            let tip = match (off, row) {
                (false, _) => "Lock: nothing on this track can be moved, trimmed, split or deleted",
                (true, Row::Track(i)) if self.project.tracks[*i].kind == TrackKind::Audio => "Mute this track",
                (true, _) => "Hide this track",
            };
            if tr.on_hover_text(tip).clicked() {
                self.toggle_row(*row, *off);
            }
        }

        if rows.is_empty() {
            painter.text(
                lanes.center(),
                Align2::CENTER_CENTER,
                "Drag a video here to start. The timeline is made from it.",
                FontId::proportional(14.0),
                theme::MUTED,
            );
        }

        // Clips.
        let mut hits: Vec<(Rect, Hit)> = vec![];
        let picked = self.selected_clips();
        let sel_links: Vec<u64> = picked.iter().flat_map(|&id| self.project.linked(id)).collect();
        let pages = crate::captions::pages(&self.project.captions, self.project.caption_style.words);
        for (row, rr) in &row_rects {
            let inner = |s: f64, e: f64| {
                Rect::from_min_max(Pos2::new(x_of(s), rr.top() + 2.0), Pos2::new(x_of(e).max(x_of(s) + 3.0), rr.bottom() - 2.0))
            };
            match row {
                Row::Track(ti) => {
                    let track = &self.project.tracks[*ti];
                    let dim = if track.off { 0.35 } else { 1.0 };
                    for c in &track.clips {
                        let r = inner(c.start, c.end());
                        if !track.locked {
                            hits.push((r, Hit::Clip(c.id, Zone::Body)));
                        }
                        let vis = r.intersect(lanes);
                        if vis.width() <= 0.0 {
                            continue;
                        }
                        let mut name = self.project.media(c.media).map(|m| m.name()).unwrap_or_default();
                        if (c.speed - 1.0).abs() > 1e-6 {
                            name = format!("{}× {name}", (c.speed * 100.0).round() / 100.0);
                        }
                        if track.kind == TrackKind::Video {
                            lp.rect_filled(r, 4, C_VIDEO.gamma_multiply(dim));
                            self.paint_strip(&lp, vis, r, c.media, c.src_in, c.speed, zoom);
                            let shade = Rect::from_min_max(Pos2::new(vis.left(), r.bottom() - 16.0), Pos2::new(vis.right(), r.bottom()));
                            lp.rect_filled(shade, 0, Color32::from_black_alpha(150));
                            if track.off {
                                lp.rect_filled(r, 4, Color32::from_black_alpha(160));
                            }
                            lp.with_clip_rect(vis).text(Pos2::new(r.left() + 5.0, r.bottom() - 3.0), Align2::LEFT_BOTTOM, name, FontId::proportional(11.0), Color32::WHITE);
                            let (b, a) = track.transition_span(c);
                            if a + b > 0.0 {
                                // The transition: a light band over its seconds, across the cut, with a diagonal.
                                let tr = Rect::from_min_max(
                                    Pos2::new(x_of(c.start - b), r.top()),
                                    Pos2::new(x_of(c.start + a).max(x_of(c.start - b) + 6.0), r.bottom()),
                                );
                                let lv = lp.with_clip_rect(rr.intersect(lanes));
                                lv.rect_filled(tr, 4, Color32::from_white_alpha(60));
                                lv.line_segment([tr.left_bottom(), tr.right_top()], Stroke::new(1.5_f32, Color32::WHITE));
                            }
                            let (b, a) = track.out_span(c);
                            if a + b > 0.0 {
                                let tr = Rect::from_min_max(
                                    Pos2::new(x_of(c.end() - b), r.top()),
                                    Pos2::new(x_of(c.end() + a).max(x_of(c.end() - b) + 6.0), r.bottom()),
                                );
                                let lv = lp.with_clip_rect(rr.intersect(lanes));
                                lv.rect_filled(tr, 4, Color32::from_white_alpha(60));
                                lv.line_segment([tr.left_top(), tr.right_bottom()], Stroke::new(1.5_f32, Color32::WHITE));
                            }
                            lp.rect_stroke(r, 4, Stroke::new(1.5_f32, C_VIDEO), StrokeKind::Inside);
                        } else {
                            lp.rect_filled(r, 4, C_AUDIO.gamma_multiply(dim * 0.85));
                            let vol = if (c.volume - 1.0).abs() > 0.005 { format!("  {:.0}%", c.volume * 100.0) } else { String::new() };
                            lp.with_clip_rect(vis.shrink(2.0)).text(
                                Pos2::new(r.left() + 5.0, r.center().y),
                                Align2::LEFT_CENTER,
                                format!("♫ {name}{vol}"),
                                FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                        }
                        if self.sel == Sel::Clip(c.id) || picked.contains(&c.id) {
                            lp.rect_stroke(r, 4, Stroke::new(2.0_f32, C_SEL), StrokeKind::Inside);
                        } else if sel_links.contains(&c.id) {
                            lp.rect_stroke(r, 4, Stroke::new(1.0_f32, C_SEL.gamma_multiply(0.7)), StrokeKind::Inside);
                        }
                    }
                }
                Row::Texts => {
                    for (i, c) in self.project.texts.iter().enumerate() {
                        let r = inner(c.start, c.end());
                        if !self.project.texts_locked {
                            hits.push((r, Hit::Text(i, Zone::Body)));
                        }
                        let a = if self.project.texts_hidden { 0.35 } else { 1.0 };
                        lp.rect_filled(r, 4, C_TEXT.gamma_multiply(a));
                        lp.with_clip_rect(r.intersect(lanes)).text(
                            Pos2::new(r.left() + 4.0, r.center().y),
                            Align2::LEFT_CENTER,
                            format!("T {}", c.text.lines().next().unwrap_or("")),
                            FontId::proportional(11.0),
                            Color32::WHITE,
                        );
                        if self.sel == Sel::Text(c.id) {
                            lp.rect_stroke(r, 4, Stroke::new(2.0_f32, C_SEL), StrokeKind::Inside);
                        }
                    }
                }
                Row::Captions => {
                    let words = &self.project.captions;
                    for (i, pg) in pages.iter().enumerate() {
                        let r = inner(words[pg.first].start, words[pg.last - 1].end);
                        if !self.project.captions_locked {
                            hits.push((r, Hit::Caption(i, Zone::Body)));
                        }
                        if !r.intersects(lanes) {
                            continue;
                        }
                        let now = pg.start <= self.playhead && self.playhead < pg.end;
                        let a = if self.project.captions_hidden { 0.35 } else if now { 1.0 } else { 0.75 };
                        lp.rect_filled(r, 4, C_CAP.gamma_multiply(a));
                        lp.with_clip_rect(r.shrink(2.0).intersect(lanes)).text(
                            Pos2::new(r.left() + 4.0, r.center().y),
                            Align2::LEFT_CENTER,
                            crate::captions::page_text(words, *pg),
                            FontId::proportional(11.0),
                            Color32::WHITE,
                        );
                        if self.sel == Sel::Captions && now {
                            lp.rect_stroke(r, 4, Stroke::new(2.0_f32, C_SEL), StrokeKind::Inside);
                        }
                    }
                }
            }
        }

        let hit_test = |pos: Pos2| -> Option<Hit> {
            if pos.x < lane_x0 {
                return None;
            }
            hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|(r, h)| {
                let zone = if pos.x < r.left() + EDGE {
                    Zone::Left
                } else if pos.x > r.right() - EDGE {
                    Zone::Right
                } else {
                    Zone::Body
                };
                match *h {
                    Hit::Clip(id, _) => Hit::Clip(id, zone),
                    Hit::Text(i, _) => Hit::Text(i, zone),
                    Hit::Caption(i, _) => Hit::Caption(i, zone),
                }
            })
        };

        // Scrollbar under the lanes.
        let bar = Rect::from_min_max(Pos2::new(lane_x0, rect.bottom() - 8.0), Pos2::new(rect.right(), rect.bottom() - 2.0));
        let thumb_w = (view_w / (content_w + 40.0).max(view_w) * bar.width()).max(30.0);
        let thumb_x = if max_scroll > 0.0 { bar.left() + scroll / max_scroll * (bar.width() - thumb_w) } else { bar.left() };
        let thumb = Rect::from_min_size(Pos2::new(thumb_x, bar.top()), Vec2::new(thumb_w, bar.height()));
        if max_scroll > 0.0 {
            painter.rect_filled(bar, 3, theme::SURFACE);
            painter.rect_filled(thumb, 3, theme::BORDER);
        }

        if let Some(pos) = resp.hover_pos() {
            if let Some(Hit::Clip(_, z) | Hit::Text(_, z) | Hit::Caption(_, z)) = hit_test(pos) {
                if z != Zone::Body {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
            }
        }

        // Drop from the media library: onto the track under the pointer.
        if let Some(id) = resp.dnd_release_payload::<u64>() {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                let t = t_of(pos.x);
                match row_at(pos) {
                    Some(Row::Track(i)) => {
                        self.place_media(*id, t, Some(i));
                    }
                    _ => {
                        self.add_to_timeline(*id, Some(t));
                    }
                }
            }
        }

        let pointer = resp.interact_pointer_pos();
        if resp.clicked() {
            if let Some(pos) = pointer.filter(|p| p.x >= lane_x0 && !bar.expand(3.0).contains(*p)) {
                match hit_test(pos).filter(|_| !ruler.contains(pos)) {
                    Some(Hit::Clip(id, _)) if ui.input(|i| i.modifiers.command || i.modifiers.shift) => self.pick(id),
                    Some(Hit::Clip(id, _)) => {
                        self.picked.clear();
                        self.sel = Sel::Clip(id);
                    }
                    Some(Hit::Text(i, _)) => self.sel = Sel::Text(self.project.texts[i].id),
                    Some(Hit::Caption(..)) => {
                        self.sel = Sel::Captions;
                        self.cap_tab = super::captions::CapTab::Caption;
                    }
                    None => {
                        if !ruler.contains(pos) {
                            self.sel = Sel::None;
                        }
                    }
                }
                self.stop();
                self.playhead = t_of(pos.x);
            }
        }
        if resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos().or(ui.ctx().input(|i| i.pointer.press_origin())) {
                let x0 = pos.x;
                self.drag = if thumb.expand(3.0).contains(pos) {
                    Drag::Scroll { x0, s0: scroll }
                } else if pos.x < lane_x0 {
                    match row_at(pos) {
                        Some(Row::Track(cur)) => Drag::Track { cur },
                        _ => Drag::None,
                    }
                } else {
                    match hit_test(pos).filter(|_| !ruler.contains(pos)) {
                        Some(Hit::Clip(id, zone)) => {
                            if !(zone == Zone::Body && self.picked.contains(&id)) {
                                self.picked.clear();
                            }
                            self.sel = Sel::Clip(id);
                            let mut orig: Vec<Clip> = vec![];
                            for c in self.selected_clips().into_iter().flat_map(|c| self.project.linked(c)) {
                                if !orig.iter().any(|o| o.id == c) {
                                    orig.extend(self.project.clip(c).cloned());
                                }
                            }
                            Drag::Clip { id, x0, zone, orig }
                        }
                        Some(Hit::Text(idx, zone)) => {
                            self.sel = Sel::Text(self.project.texts[idx].id);
                            Drag::Text { idx, x0, zone, orig: self.project.texts[idx].clone() }
                        }
                        Some(Hit::Caption(_, Zone::Body)) if ui.input(|i| i.modifiers.shift) => {
                            self.sel = Sel::Captions;
                            self.cap_tab = super::captions::CapTab::Caption;
                            Drag::AllCaptions { x0, orig: self.project.captions.clone() }
                        }
                        Some(Hit::Caption(i, zone)) => {
                            self.sel = Sel::Captions;
                            self.cap_tab = super::captions::CapTab::Caption;
                            let pg = pages[i];
                            let w = &self.project.captions;
                            Drag::Caption {
                                first: pg.first,
                                last: pg.last,
                                x0,
                                zone,
                                s0: w[pg.first].start,
                                e0: w[pg.last - 1].end,
                                lo: if pg.first > 0 { w[pg.first - 1].end } else { 0.0 },
                                hi: w.get(pg.last).map(|n| n.start).unwrap_or(f64::MAX),
                            }
                        }
                        None => Drag::Playhead,
                    }
                };
                self.stop();
            }
        }
        if resp.dragged() {
            if let Some(pos) = pointer {
                if let Drag::Scroll { x0, s0 } = self.drag {
                    let k = if bar.width() > thumb_w { max_scroll / (bar.width() - thumb_w) } else { 0.0 };
                    self.tl_scroll = (s0 + (pos.x - x0) * k).clamp(0.0, max_scroll);
                } else if let Drag::Track { cur } = self.drag {
                    // Over another track of the same kind: take its place.
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    if let Some(Row::Track(j)) = row_at(pos) {
                        let p = &mut self.project;
                        if j != cur && cur < p.tracks.len() && p.tracks[j].kind == p.tracks[cur].kind {
                            p.move_track(cur, j);
                            self.drag = Drag::Track { cur: j };
                        }
                    }
                } else {
                    let target = match row_at(pos) {
                        Some(Row::Track(i)) => Some(i),
                        _ => None,
                    };
                    self.apply_drag(pos.x, zoom, t_of(pos.x), target);
                }
            }
        }
        if resp.drag_stopped() {
            // Clips on one track never cover each other.
            if let Drag::Clip { id, zone, orig, .. } = &self.drag {
                let ids: Vec<u64> = orig.iter().map(|c| c.id).collect();
                match zone {
                    Zone::Body => self.project.fit_clips(&ids),
                    Zone::Right => {
                        for i in self.project.linked(*id) {
                            self.project.push_behind(i, 0);
                        }
                    }
                    Zone::Left => {}
                }
            }
            self.drag = Drag::None;
            self.scrub_dirty = true;
        }

        // Playhead
        let x = x_of(self.playhead);
        if x >= lane_x0 - 1.0 {
            lp.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom() - 10.0)], Stroke::new(2.0_f32, C_HEAD));
            lp.add(egui::Shape::convex_polygon(
                vec![Pos2::new(x - 6.0, rect.top()), Pos2::new(x + 6.0, rect.top()), Pos2::new(x, rect.top() + 8.0)],
                C_HEAD,
                Stroke::NONE,
            ));
        }
    }

    /// Badge, name, color, locked and hidden/muted of a timeline row.
    fn row_info(&self, row: Row) -> (String, String, Color32, bool, bool) {
        let p = &self.project;
        match row {
            Row::Captions => ("ST1".into(), "Captions".into(), C_CAP, p.captions_locked, p.captions_hidden),
            Row::Texts => ("T1".into(), "Text".into(), C_TEXT, p.texts_locked, p.texts_hidden),
            Row::Track(i) => {
                let t = &p.tracks[i];
                let label = p.track_label(i);
                let (name, color) = match t.kind {
                    TrackKind::Video => (format!("Video {}", &label[1..]), C_VIDEO),
                    TrackKind::Audio => (format!("Audio {}", &label[1..]), C_AUDIO),
                };
                (label, name, color, t.locked, t.off)
            }
        }
    }

    /// Flips lock (`off` false) or hide/mute (`off` true) of a row.
    fn toggle_row(&mut self, row: Row, off: bool) {
        let p = &mut self.project;
        let flag = match (row, off) {
            (Row::Captions, false) => &mut p.captions_locked,
            (Row::Captions, true) => &mut p.captions_hidden,
            (Row::Texts, false) => &mut p.texts_locked,
            (Row::Texts, true) => &mut p.texts_hidden,
            (Row::Track(i), false) => &mut p.tracks[i].locked,
            (Row::Track(i), true) => &mut p.tracks[i].off,
        };
        *flag = !*flag;
        self.stop();
    }

    fn apply_drag(&mut self, x: f32, zoom: f32, t: f64, target: Option<usize>) {
        match &self.drag {
            Drag::None | Drag::Scroll { .. } | Drag::Track { .. } => {}
            Drag::Playhead => {
                self.playhead = t;
                self.scrub_dirty = true;
            }
            Drag::Clip { id, x0, zone, orig } => {
                let (id, zone, orig) = (*id, *zone, orig.clone());
                let mut dt = ((x - x0) / zoom) as f64;
                let Some(main) = orig.iter().find(|c| c.id == id).cloned() else { return };
                let ids: Vec<u64> = orig.iter().map(|c| c.id).collect();
                let p = &mut self.project;
                if zone == Zone::Body {
                    // Snap the moved clip's edges to other clips and the playhead.
                    let mut edges: Vec<f64> = vec![0.0, self.playhead];
                    for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| !ids.contains(&c.id)) {
                        edges.push(c.start);
                        edges.push(c.end());
                    }
                    let tol = (SNAP / zoom) as f64;
                    let mut best: Option<f64> = None;
                    for e in edges {
                        for edge in [main.start + dt, main.end() + dt] {
                            let d = e - edge;
                            if d.abs() < tol && best.map(|b: f64| d.abs() < b.abs()).unwrap_or(true) {
                                best = Some(d);
                            }
                        }
                    }
                    dt += best.unwrap_or(0.0);
                    let lo = orig.iter().map(|c| c.start).fold(f64::MAX, f64::min);
                    dt = dt.max(-lo);
                }
                for o in &orig {
                    let Some(ti) = p.track_of(o.id) else { continue };
                    if p.tracks[ti].locked {
                        continue;
                    }
                    let m = p.media(o.media).cloned();
                    let is_image = m.as_ref().map(|m| m.kind == MediaKind::Image).unwrap_or(false);
                    let max = m.map(|m| m.duration).unwrap_or(0.0);
                    // Pulling the left edge stops at the clip before it.
                    let lo = p.earliest_start(ti, o.id, o.start);
                    let Some(c) = p.clip_mut(o.id) else { continue };
                    match zone {
                        Zone::Body => c.start = o.start + dt,
                        Zone::Left if is_image => {
                            let d = dt.clamp(lo - o.start, o.duration() - 0.2);
                            c.start = o.start + d;
                            c.src_out = o.src_out - d;
                        }
                        Zone::Left => {
                            c.src_in = (o.src_in + dt * o.speed).clamp(0.0, o.src_out - 0.1);
                            c.start = o.start + (c.src_in - o.src_in) / o.speed;
                            if c.start < lo {
                                c.src_in += (lo - c.start) * o.speed;
                                c.start = lo;
                            }
                        }
                        Zone::Right if is_image => c.src_out = (o.src_out + dt).max(o.src_in + 0.2),
                        Zone::Right => c.src_out = (o.src_out + dt * o.speed).clamp(o.src_in + 0.1, max),
                    }
                }
                // Moving onto another unlocked track of the same kind takes only this clip.
                if zone == Zone::Body && self.picked.len() < 2 {
                    if let (Some(to), Some(from)) = (target, p.track_of(id)) {
                        let ok = to != from && p.tracks[to].kind == p.tracks[from].kind && !p.tracks[to].locked;
                        if ok {
                            let i = p.tracks[from].clips.iter().position(|c| c.id == id).unwrap();
                            let c = p.tracks[from].clips.remove(i);
                            p.tracks[to].clips.push(c);
                        }
                    }
                }
            }
            Drag::Caption { first, last, x0, zone, s0, e0, lo, hi } => {
                let p = &mut self.project;
                let dt = ((x - x0) / zoom) as f64;
                let (lo, hi) = (lo.min(*s0), hi.max(*e0));
                let (s, e) = match zone {
                    Zone::Body => {
                        let d = dt.clamp(lo - s0, hi - e0);
                        (s0 + d, e0 + d)
                    }
                    Zone::Left => ((s0 + dt).clamp(lo, e0 - 0.1), *e0),
                    Zone::Right => (*s0, (e0 + dt).clamp(s0 + 0.1, hi)),
                };
                let pg = crate::captions::Page { start: s, end: e, first: *first, last: *last };
                if *last <= p.captions.len() {
                    crate::captions::retime_page(&mut p.captions, pg, s, e);
                }
            }
            Drag::AllCaptions { x0, orig } => {
                self.project.captions = crate::captions::shift_all(orig, ((x - x0) / zoom) as f64);
            }
            Drag::Text { idx, x0, zone, orig } => {
                let p = &mut self.project;
                let dt = ((x - x0) / zoom) as f64;
                let Some(c) = p.texts.get_mut(*idx) else { return };
                match zone {
                    Zone::Body => c.start = (orig.start + dt).max(0.0),
                    Zone::Left => {
                        let d = dt.clamp(-orig.start, orig.duration - 0.2);
                        c.start = orig.start + d;
                        c.duration = orig.duration - d;
                    }
                    Zone::Right => c.duration = (orig.duration + dt).max(0.2),
                }
            }
        }
    }

    fn preview_panel(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
            let avail = ui.available_rect_before_wrap();
            let ratio = self.project.aspect.ratio();
            let mut size = Vec2::new(avail.width(), avail.width() / ratio);
            if size.y > avail.height() {
                size = Vec2::new(avail.height() * ratio, avail.height());
            }
            let rect = Rect::from_center_size(avail.center(), size);
            let resp = ui.allocate_rect(rect, Sense::click_and_drag());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0, Color32::BLACK);
            let (fw, _) = self.preview_dims;
            let px = if fw > 0 { rect.width() / fw as f32 } else { 1.0 };
            let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            for l in self.layers.iter().flatten() {
                let r = Rect::from_min_size(rect.min + Vec2::new(l.x as f32, l.y as f32) * px, Vec2::new(l.w as f32, l.h as f32) * px);
                painter.image(l.tex.id(), r, full, Color32::WHITE);
            }
            if !self.project.has_clips() && self.project.texts.is_empty() {
                painter.text(rect.center(), Align2::CENTER_CENTER, "Drop media here", FontId::proportional(18.0), Color32::from_gray(90));
            }

            // Where each visible video clip sits, top layer last, to pick and move them.
            let (pw, ph) = (1000u32, (1000.0 / ratio).round() as u32);
            let mut boxes: Vec<(Rect, u64)> = vec![];
            for t in self.project.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.off) {
                let Some(c) = t.clip_at(self.playhead) else { continue };
                let Some(m) = self.project.media(c.media) else { continue };
                let (w, h, x, y) = c.place(m, pw, ph);
                let k = rect.width() / pw as f32;
                let r = Rect::from_min_size(rect.min + Vec2::new(x as f32, y as f32) * k, Vec2::new(w as f32, h as f32) * k);
                if !t.locked {
                    boxes.push((r, c.id));
                }
            }
            let selected_box = boxes.iter().find(|(_, id)| self.sel == Sel::Clip(*id)).copied();
            if let Some((r, _)) = selected_box {
                painter.rect_stroke(r, 2, Stroke::new(1.5_f32, C_SEL), StrokeKind::Outside);
                theme::corner_handles(&painter, r);
            }

            let caption_rect = self.paint_captions(ui, rect);

            // Texts, drawn like the export does.
            let scale = rect.width().min(rect.height()) / 1080.0;
            let mut text_rects = vec![];
            let texts = if self.project.texts_hidden { vec![] } else { self.project.texts.clone() };
            for t in texts.iter().filter(|t| t.visible_at(self.playhead)) {
                let font = FontId::new((t.size * scale).max(4.0), FontFamily::Name("title".into()));
                let color = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
                let galleys: Vec<_> = t
                    .text
                    .lines()
                    .map(|l| painter.layout_no_wrap(l.to_string(), font.clone(), color))
                    .collect();
                let line_h = galleys.first().map(|g| g.size().y).unwrap_or(0.0);
                let text_w = galleys.iter().map(|g| g.size().x).fold(1.0, f32::max);
                let text_h = line_h * galleys.len() as f32;
                let pad = t.size * scale * textimg::PAD;
                let center = Pos2::new(rect.left() + t.x * rect.width(), rect.top() + t.y * rect.height());
                let box_r = Rect::from_center_size(center, Vec2::new(text_w + 2.0 * pad, text_h + 2.0 * pad));
                if t.background {
                    painter.rect_filled(box_r, 0, Color32::from_black_alpha(textimg::BG_ALPHA));
                }
                for (li, g) in galleys.into_iter().enumerate() {
                    let pos = Pos2::new(center.x - g.size().x / 2.0, box_r.top() + pad + li as f32 * line_h);
                    if !t.background {
                        let off = (t.size * scale * 0.05).max(1.0);
                        painter.galley_with_override_text_color(pos + Vec2::splat(off), g.clone(), Color32::BLACK);
                    }
                    painter.galley(pos, g, color);
                }
                if self.sel == Sel::Text(t.id) {
                    painter.rect_stroke(box_r, 2, Stroke::new(1.5_f32, C_SEL), StrokeKind::Outside);
                }
                text_rects.push((box_r, t.id));
            }

            // A clip that does not fill the frame can be picked in the preview;
            // the selected one can always be moved and resized.
            let pickable: Vec<(Rect, u64)> = boxes
                .iter()
                .copied()
                .filter(|(r, id)| self.sel == Sel::Clip(*id) || !r.expand(1.0).contains_rect(rect))
                .collect();
            if let Some(h) = resp.hover_pos() {
                if let Some((r, id)) = pickable.iter().rev().find(|(r, _)| r.expand(8.0).contains(h)).copied() {
                    let corner = self.sel == Sel::Clip(id) && theme::on_corner(r, h);
                    ui.ctx().set_cursor_icon(if corner || self.clip_resize { CursorIcon::ResizeNwSe } else { CursorIcon::Grab });
                    let dy = ui.input(|i| i.smooth_scroll_delta.y);
                    if dy != 0.0 && !self.clip_locked(id) {
                        if let Some(c) = self.project.clip_mut(id) {
                            c.scale = (c.scale * (1.0 + dy * 0.004)).clamp(0.05, 2.0);
                        }
                        self.sel = Sel::Clip(id);
                    }
                }
            }
            if resp.drag_started() {
                self.clip_resize = match (selected_box, resp.interact_pointer_pos()) {
                    (Some((r, _)), Some(h)) => theme::on_corner(r, h),
                    _ => false,
                };
            }

            if resp.clicked() || resp.drag_started() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if let Some((_, id)) = text_rects.iter().rev().find(|(r, _)| r.contains(pos)) {
                        self.sel = Sel::Text(*id);
                    } else if let Some((_, id)) = pickable.iter().rev().find(|(r, _)| r.expand(8.0).contains(pos)) {
                        self.sel = Sel::Clip(*id);
                    } else if caption_rect.map(|r| r.contains(pos)).unwrap_or(false) {
                        self.sel = Sel::Captions;
                    } else if resp.clicked() {
                        self.toggle_play();
                    }
                }
            }
            if resp.dragged() {
                let d = resp.drag_delta();
                match self.sel {
                    Sel::Text(id) if !self.project.texts_locked => {
                        if let Some(t) = self.project.texts.iter_mut().find(|t| t.id == id) {
                            t.x = (t.x + d.x / rect.width()).clamp(0.0, 1.0);
                            t.y = (t.y + d.y / rect.height()).clamp(0.0, 1.0);
                        }
                    }
                    Sel::Captions if !self.project.captions_locked => {
                        let s = &mut self.project.caption_style;
                        s.y = (s.y + d.y / rect.height()).clamp(0.05, 0.95);
                    }
                    Sel::Clip(id) if selected_box.is_some() => {
                        let ff = fit_frac(&self.project, id, ratio);
                        let pointer = resp.interact_pointer_pos();
                        let resize = self.clip_resize;
                        if let Some(c) = self.project.clip_mut(id) {
                            match (resize, pointer) {
                                (true, Some(h)) => {
                                    let center = Pos2::new(rect.left() + c.x * rect.width(), rect.top() + c.y * rect.height());
                                    let frac = 2.0 * (h.x - center.x).abs() / rect.width();
                                    c.scale = (frac / ff).clamp(0.05, 2.0);
                                }
                                _ => {
                                    c.x = (c.x + d.x / rect.width()).clamp(0.0, 1.0);
                                    c.y = (c.y + d.y / rect.height()).clamp(0.0, 1.0);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    fn export_window(&mut self, ctx: &egui::Context) {
        if !self.export_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Export video")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                let state = self.export.as_ref().map(|s| s.lock().unwrap().clone());
                match state {
                    None | Some(ExportState::Failed(_)) | Some(ExportState::Done(_)) => {
                        if let Some(ExportState::Failed(e)) = &state {
                            ui.colored_label(Color32::LIGHT_RED, e);
                        }
                        if let Some(ExportState::Done(p)) = &state {
                            ui.colored_label(Color32::LIGHT_GREEN, format!("Saved {}", p.display()));
                            if ui.button("Show in Finder").clicked() {
                                let _ = std::process::Command::new("open").arg("-R").arg(p).spawn();
                            }
                            ui.separator();
                        }
                        ui.label("Quality");
                        for (q, name) in [(480, "480p"), (720, "720p"), (1080, "1080p"), (2160, "4K")] {
                            let (w, h) = self.project.aspect.size(q);
                            ui.radio_value(&mut self.export_short, q, format!("{name}  ({w}x{h})"));
                        }
                        ui.weak(format!("Length {}  MP4 (H.264 + AAC)", fmt_time(self.project.duration())));
                        if ui.button("Export…").clicked() {
                            if let Some(out) = rfd::FileDialog::new()
                                .add_filter("MP4", &["mp4"])
                                .set_file_name(format!("{} {}.mp4", self.project_name(), crate::recorder::stamp()).trim_start())
                                .save_file()
                            {
                                self.stop();
                                self.export = Some(export::start(self.project.clone(), self.export_short, out));
                            }
                        }
                    }
                    Some(ExportState::Running(p)) => {
                        ui.label("Exporting…");
                        ui.add(egui::ProgressBar::new(p).show_percentage());
                        ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    }
                }
            });
        let running = matches!(self.export.as_ref().map(|s| s.lock().unwrap().clone()), Some(ExportState::Running(_)));
        if !open && !running {
            self.export_open = false;
            self.export = None;
        }
    }
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(17.0).strong());
    ui.add_space(2.0);
}

/// Volume in percent, 0 to 200, with a mute button.
fn volume_slider(ui: &mut egui::Ui, v: &mut f32) {
    ui.horizontal(|ui| {
        let icon = if *v <= 0.0 { "🔇" } else { "🔊" };
        if ui.small_button(icon).on_hover_text("Mute or set back to 100%").clicked() {
            *v = if *v <= 0.0 { 1.0 } else { 0.0 };
        }
        let mut pct = (*v * 100.0).round();
        if ui.add(egui::Slider::new(&mut pct, 0.0..=200.0).suffix("%").max_decimals(0).text("Volume")).changed() {
            *v = pct / 100.0;
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Row {
    Captions,
    Texts,
    /// Index into the project's tracks.
    Track(usize),
}

#[derive(Clone, Copy)]
enum Icon {
    Lock,
    Eye,
    Speaker,
}

/// A small header toggle with a drawn icon (no font glyphs needed). `on` means
/// locked, hidden or muted, shown lit and crossed out where it applies.
fn paint_toggle(p: &egui::Painter, r: Rect, icon: Icon, on: bool) {
    let (bg, fg) = match (icon, on) {
        (Icon::Lock, true) => (theme::YELLOW.gamma_multiply(0.85), Color32::BLACK),
        (_, true) => (theme::RED.gamma_multiply(0.85), Color32::WHITE),
        _ => (theme::SURFACE2, theme::MUTED),
    };
    p.rect_filled(r, 4, bg);
    let c = r.center();
    let s = Stroke::new(1.4_f32, fg);
    match icon {
        Icon::Lock => {
            let body = Rect::from_center_size(c + Vec2::new(0.0, 2.5), Vec2::new(9.0, 7.0));
            p.rect_filled(body, 1, fg);
            let top = c.y - 1.0;
            let lift = if on { 0.0 } else { 2.5 };
            let pts: Vec<Pos2> = (0..=12)
                .map(|k| {
                    let a = std::f32::consts::PI * k as f32 / 12.0;
                    Pos2::new(c.x - 3.0 * a.cos(), top - 3.5 * a.sin() - lift)
                })
                .collect();
            p.add(egui::Shape::line(pts, s));
            p.line_segment([Pos2::new(c.x + 3.0, top - lift), Pos2::new(c.x + 3.0, top)], s);
        }
        Icon::Eye => {
            let pts: Vec<Pos2> = (0..=24)
                .map(|k| {
                    let a = std::f32::consts::TAU * k as f32 / 24.0;
                    Pos2::new(c.x + 6.5 * a.cos(), c.y + 3.6 * a.sin())
                })
                .collect();
            p.add(egui::Shape::closed_line(pts, s));
            p.circle_filled(c, 1.9, fg);
            if on {
                p.line_segment([c + Vec2::new(-6.0, 5.0), c + Vec2::new(6.0, -5.0)], Stroke::new(1.6_f32, fg));
            }
        }
        Icon::Speaker => {
            let pts = vec![
                c + Vec2::new(-6.0, -2.0),
                c + Vec2::new(-3.0, -2.0),
                c + Vec2::new(1.0, -5.5),
                c + Vec2::new(1.0, 5.5),
                c + Vec2::new(-3.0, 2.0),
                c + Vec2::new(-6.0, 2.0),
            ];
            p.add(egui::Shape::convex_polygon(pts, fg, Stroke::NONE));
            if on {
                p.line_segment([c + Vec2::new(3.0, -3.0), c + Vec2::new(7.0, 3.0)], s);
                p.line_segment([c + Vec2::new(3.0, 3.0), c + Vec2::new(7.0, -3.0)], s);
            } else {
                p.line_segment([c + Vec2::new(3.5, -2.5), c + Vec2::new(3.5, 2.5)], s);
                p.line_segment([c + Vec2::new(6.0, -4.5), c + Vec2::new(6.0, 4.5)], s);
            }
        }
    }
}

/// Width of a size-1 clip as a fraction of the frame width.
fn fit_frac(p: &Project, id: u64, ratio: f32) -> f32 {
    p.clip(id)
        .and_then(|c| p.media(c.media))
        .map(|m| {
            let ar = if m.height > 0 { m.width as f32 / m.height as f32 } else { 16.0 / 9.0 };
            crate::model::fit(ar, ratio, 1.0).0 / ratio
        })
        .unwrap_or(1.0)
}

/// A transition at a cut: none, or one of the ffmpeg transitions by group,
/// its length and, when there is a clip on both sides, where it sits.
fn transition_picker(ui: &mut egui::Ui, name: &str, tr: &mut Option<Transition>, align: bool, note: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(name);
        if let Some(t) = tr.as_ref() {
            ui.weak(crate::model::transition_label(&t.kind));
            if ui.small_button("Remove").clicked() {
                *tr = None;
            }
        }
    });
    if let Some(t) = tr.as_mut() {
        ui.add(egui::Slider::new(&mut t.duration, 0.2..=3.0).text("Length s"));
        if align {
            ui.horizontal(|ui| {
                for (a, label, tip) in [
                    (Align::End, "End at cut", "All of it before the cut"),
                    (Align::Center, "Center on cut", "Half before the cut, half after"),
                    (Align::Start, "Start at cut", "All of it after the cut"),
                ] {
                    ui.selectable_value(&mut t.align, a, label).on_hover_text(tip);
                }
            });
        }
    }
    if let Some(note) = note {
        ui.weak(note);
    }
    for group in ["Dissolve", "Iris", "Motion", "Wipe"] {
        egui::CollapsingHeader::new(group).id_salt((name, group)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (kind, label, _) in crate::model::TRANSITIONS.iter().filter(|t| t.2 == group) {
                    let on = tr.as_ref().is_some_and(|t| t.kind == *kind);
                    if ui.selectable_label(on, *label).clicked() {
                        match tr.as_mut() {
                            Some(t) => t.kind = kind.to_string(),
                            None => *tr = Some(Transition { kind: kind.to_string(), duration: 1.0, align: Align::Center }),
                        }
                    }
                }
            });
        });
    }
}
