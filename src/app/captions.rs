//! Captions in the editor: speech model download, generate, edit words, style,
//! and the caption drawn over the preview.

use super::*;
use crate::captions;
use crate::model::CaptionStyle;
use crate::transcribe::{self, Job, SpeechModel, LANGUAGES};
use eframe::egui::{Pos2, Rect, RichText, Vec2};

pub enum SpeechTask {
    Download(transcribe::Handle),
    Listen(transcribe::Handle),
}

/// The caption image over the preview, rebuilt only when what it shows changes.
pub struct CaptionTex {
    key: String,
    /// Texture and its place in the frame in physical pixels.
    tex: Option<(TextureHandle, Rect)>,
}

/// Page text being typed, committed when the field loses focus.
pub struct PageEdit {
    first: usize,
    text: String,
}

/// Which half of the captions panel is shown.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum CapTab {
    #[default]
    Caption,
    Style,
}

/// Width of the name column in style rows.
const NAME_W: f32 = 92.0;
/// Caption list columns: number, times, characters per second.
const COL_NUM: f32 = 28.0;
const COL_TIME: f32 = 70.0;
const COL_CPS: f32 = 36.0;
const ROW_H: f32 = 46.0;
/// Faster than this is hard to read.
const CPS_MAX: f64 = 20.0;

/// Time with hundredths, like 1:02.35.
fn fmt_cs(t: f64) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor();
    format!("{}:{:05.2}", m as u64, t - m * 60.0)
}

/// Reads 1:02.35 or 62.35.
fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    match s.split_once(':') {
        Some((m, sec)) => Some(m.trim().parse::<f64>().ok()? * 60.0 + sec.trim().parse::<f64>().ok()?),
        None => s.parse().ok(),
    }
}

fn time_field(ui: &mut egui::Ui, name: &str, v: &mut f64, lo: f64, hi: f64) -> bool {
    ui.label(RichText::new(name).size(11.0).color(theme::MUTED));
    ui.add(
        egui::DragValue::new(v)
            .speed(0.01)
            .range(lo..=hi)
            .custom_formatter(|v, _| fmt_cs(v))
            .custom_parser(parse_time),
    )
    .on_hover_text("Drag or type a time")
    .changed()
}

fn reset_button(ui: &mut egui::Ui, on: bool) -> bool {
    let icon = RichText::new("⟳").color(if on { theme::TEXT } else { theme::BORDER });
    ui.add_enabled(on, egui::Button::new(icon).frame(false).min_size(Vec2::new(22.0, 22.0)))
        .on_hover_text("Reset")
        .clicked()
}

/// A style row: name on the left, the control, and a reset button that is lit
/// when the value differs from the default. Returns true when reset is clicked.
fn prop(ui: &mut egui::Ui, name: &str, changed: bool, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut reset = false;
    ui.horizontal(|ui| {
        let h = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(Vec2::new(NAME_W, h), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.set_min_width(NAME_W);
            ui.label(RichText::new(name).color(theme::MUTED));
        });
        let w = (ui.available_width() - 30.0).max(60.0);
        ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(w);
            ui.spacing_mut().slider_width = (w - 70.0).max(40.0);
            add(ui);
        });
        reset = reset_button(ui, changed);
    });
    reset
}

/// Color button and opacity slider for an RGBA color.
fn color_ctrl(ui: &mut egui::Ui, c: &mut [u8; 4]) {
    let mut rgb = [c[0], c[1], c[2]];
    if ui.color_edit_button_srgb(&mut rgb).changed() {
        c[..3].copy_from_slice(&rgb);
    }
    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(40.0);
    let mut a = (c[3] as f32 / 255.0 * 100.0).round();
    if ui
        .add(egui::Slider::new(&mut a, 0.0..=100.0).suffix("%").max_decimals(0))
        .on_hover_text("Opacity, 0% hides it")
        .changed()
    {
        c[3] = (a / 100.0 * 255.0).round() as u8;
    }
}

/// Collapsible group with a title and a reset button for the whole group.
/// Returns true when that reset is clicked.
fn group(ui: &mut egui::Ui, title: &str, changed: bool, body: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut reset = false;
    let id = ui.make_persistent_id(("caption_group", title));
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
        .show_header(ui, |ui| {
            ui.label(RichText::new(title).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| reset = reset_button(ui, changed));
        })
        .body(body);
    ui.add(egui::Separator::default().spacing(10.0));
    reset
}

impl App {
    pub(super) fn poll_speech(&mut self, ctx: &egui::Context) {
        let Some(task) = &self.speech else { return };
        let (h, listen) = match task {
            SpeechTask::Download(h) => (h, false),
            SpeechTask::Listen(h) => (h, true),
        };
        let job = h.lock().unwrap().clone();
        match job {
            Job::Running(..) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Job::Failed(e) => {
                self.speech = None;
                self.say(e);
            }
            Job::Done(words) => {
                self.speech = None;
                if listen {
                    let n = words.len();
                    self.project.captions = words;
                    self.sel = Sel::Captions;
                    self.say(format!("Captions ready: {n} words."));
                } else {
                    self.say("Speech model ready.");
                }
            }
        }
    }

    pub(super) fn captions_panel(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Captions").size(17.0).strong());
        ui.add_space(4.0);

        if let Some(task) = &self.speech {
            let h = match task {
                SpeechTask::Download(h) | SpeechTask::Listen(h) => h,
            };
            if let Job::Running(stage, pr) = h.lock().unwrap().clone() {
                ui.label(stage);
                ui.add(egui::ProgressBar::new(pr).show_percentage());
            }
            return;
        }

        if self.project.captions.is_empty() {
            theme::section(ui, "From speech");
            self.speech_controls(ui);
            theme::section(ui, "Or yourself");
            ui.horizontal(|ui| {
                if ui.button("Import .srt").clicked() {
                    self.import_srt();
                }
                if ui.button("+  Add caption").on_hover_text("Type captions by hand, starting at the playhead").clicked() {
                    let t = self.playhead;
                    captions::insert_text(&mut self.project.captions, t, t + 2.0, "New caption");
                    self.cap_tab = CapTab::Caption;
                    self.stop();
                    self.playhead = t + 0.01;
                    self.scrub_dirty = true;
                }
            });
            return;
        }

        theme::segmented(ui, &mut self.cap_tab, &[(CapTab::Caption, "Caption"), (CapTab::Style, "Style")]);
        ui.add_space(6.0);
        match self.cap_tab {
            CapTab::Caption => self.caption_tab(ui),
            CapTab::Style => self.style_tab(ui),
        }
    }

    /// Replaces the captions with an .srt file the user picks.
    fn import_srt(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Subtitles", &["srt"]).pick_file() else { return };
        let res = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| captions::parse_srt(&String::from_utf8_lossy(&b)));
        match res {
            Ok((words, most)) => {
                let n = words.len();
                self.project.captions = words;
                // Keep each cue whole on screen.
                self.project.caption_style.words = most.clamp(1, 12);
                self.sel = Sel::Captions;
                self.cap_tab = CapTab::Caption;
                self.say(format!("Imported {n} words."));
            }
            Err(e) => self.say(e),
        }
    }

    /// Model, language and the button that downloads the model or listens.
    fn speech_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Model");
            egui::ComboBox::from_id_salt("speech_model")
                .width(ui.available_width())
                .selected_text(self.speech_model.label())
                .show_ui(ui, |ui| {
                    for m in SpeechModel::ALL {
                        let mark = if m.installed() { "  ✓" } else { "" };
                        ui.selectable_value(&mut self.speech_model, m, format!("{}{mark}", m.label()));
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label("Language");
            egui::ComboBox::from_id_salt("speech_lang")
                .width(ui.available_width())
                .selected_text(LANGUAGES[self.speech_lang].1)
                .show_ui(ui, |ui| {
                    for (i, (_, name)) in LANGUAGES.iter().enumerate() {
                        ui.selectable_value(&mut self.speech_lang, i, *name);
                    }
                });
        });
        ui.add_space(4.0);
        if !self.speech_model.installed() {
            ui.weak("The speech model runs on this Mac, nothing is uploaded. It is downloaded once.");
            if theme::primary(ui, "Download speech model").clicked() {
                self.speech = Some(SpeechTask::Download(transcribe::download(self.speech_model)));
            }
        } else {
            let label = if self.project.captions.is_empty() { "Generate captions" } else { "Generate again" };
            let can = self.project.duration() > 0.5;
            if ui.add_enabled(can, egui::Button::new(RichText::new(label).color(Color32::WHITE).strong()).fill(theme::ACCENT)).clicked() {
                self.stop();
                let lang = LANGUAGES[self.speech_lang].0;
                self.speech = Some(SpeechTask::Listen(transcribe::start(self.project.clone(), self.speech_model, lang)));
            }
            if !self.project.captions.is_empty() {
                ui.weak("Generating again replaces your edits.");
            }
        }
    }

    /// The caption at the playhead in an editor, then the list of all captions.
    fn caption_tab(&mut self, ui: &mut egui::Ui) {
        let words = &self.project.captions;
        let pages = captions::pages(words, self.project.caption_style.words);
        if pages.is_empty() {
            return;
        }
        let cur = pages.iter().rposition(|p| p.start <= self.playhead + 1e-6).unwrap_or(0);
        let p = pages[cur];
        let (mut s, mut e) = (words[p.first].start, words[p.last - 1].end);
        let lo = if cur > 0 { words[pages[cur - 1].last - 1].end.min(s) } else { 0.0 };
        let hi = pages.get(cur + 1).map(|n| words[n.first].start).unwrap_or(f64::MAX).max(e);

        let mut seek = None;
        let mut retime = None;
        let mut commit = None;
        let mut remove = false;
        let mut add = false;

        theme::card().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.horizontal(|ui| {
                let a = time_field(ui, "In", &mut s, lo, e - 0.05);
                let b = time_field(ui, "Out", &mut e, s + 0.05, hi);
                if a || b {
                    retime = Some((s, e));
                }
            });
            let editing = self.cap_edit.as_ref().filter(|x| x.first == p.first);
            let mut text = match editing {
                Some(x) => x.text.clone(),
                None => captions::page_text(words, p),
            };
            let r = ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text("Empty removes this caption"),
            );
            if r.gained_focus() || r.changed() {
                self.cap_edit = Some(PageEdit { first: p.first, text: text.clone() });
            }
            if r.lost_focus() {
                if let Some(x) = self.cap_edit.take() {
                    commit = Some(x.text);
                }
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} characters", text.chars().count())).size(11.0).color(theme::MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("🗑").on_hover_text("Remove this caption").clicked() {
                        remove = true;
                    }
                });
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if theme::ghost(ui, "+  Add new").on_hover_text("New caption at the playhead").clicked() {
                add = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(cur + 1 < pages.len(), egui::Button::new("Next  ▶")).clicked() {
                    seek = Some(pages[cur + 1].start + 0.01);
                }
                if ui.add_enabled(cur > 0, egui::Button::new("◀  Prev")).clicked() {
                    seek = Some(pages[cur - 1].start + 0.01);
                }
            });
        });
        ui.add_space(6.0);

        // List header.
        let w = ui.available_width();
        let (hr, _) = ui.allocate_exact_size(Vec2::new(w, 24.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(hr, egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, theme::BG);
        let cap_x = hr.left() + COL_NUM + COL_TIME;
        let head = egui::FontId::proportional(11.0);
        for (x, t) in [(hr.left() + 8.0, "#"), (hr.left() + COL_NUM, "Time"), (cap_x, "Caption")] {
            painter.text(Pos2::new(x, hr.center().y), egui::Align2::LEFT_CENTER, t, head.clone(), theme::MUTED);
        }
        painter.text(Pos2::new(hr.right() - 8.0, hr.center().y), egui::Align2::RIGHT_CENTER, "CPS", head, theme::MUTED);

        egui::ScrollArea::vertical()
            .id_salt("caption_rows")
            .max_height(420.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, pg) in pages.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, ROW_H), egui::Sense::click());
                    if i == cur && self.cap_row != Some(cur) {
                        resp.scroll_to_me(None);
                        self.cap_row = Some(cur);
                    }
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let painter = ui.painter_at(r);
                    let fill = if i == cur {
                        theme::SURFACE2
                    } else if resp.hovered() {
                        theme::SURFACE
                    } else {
                        Color32::TRANSPARENT
                    };
                    painter.rect_filled(r, 0, fill);
                    if i == cur {
                        painter.rect_filled(Rect::from_min_size(r.min, Vec2::new(3.0, r.height())), 0, theme::ACCENT);
                    }
                    painter.hline(r.x_range(), r.bottom() - 0.5, egui::Stroke::new(1.0_f32, theme::BORDER));

                    let (ws, we) = (words[pg.first].start, words[pg.last - 1].end);
                    let text = captions::page_text(words, *pg);
                    let small = egui::FontId::proportional(11.0);
                    let mono = egui::FontId::monospace(11.0);
                    painter.text(Pos2::new(r.left() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, (i + 1).to_string(), small.clone(), theme::MUTED);
                    let tc = if i == cur { theme::TEXT } else { theme::MUTED };
                    painter.text(Pos2::new(r.left() + COL_NUM, r.center().y - 1.0), egui::Align2::LEFT_BOTTOM, fmt_cs(ws), mono.clone(), tc);
                    painter.text(Pos2::new(r.left() + COL_NUM, r.center().y + 1.0), egui::Align2::LEFT_TOP, fmt_cs(we), mono, tc);

                    let cw = (r.right() - COL_CPS - cap_x - 6.0).max(20.0);
                    let mut job = egui::text::LayoutJob::single_section(
                        text.clone(),
                        egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: theme::TEXT, ..Default::default() },
                    );
                    job.wrap = egui::text::TextWrapping { max_width: cw, max_rows: 2, break_anywhere: false, overflow_character: Some('…') };
                    let g = painter.layout_job(job);
                    painter.galley(Pos2::new(cap_x, r.center().y - g.size().y / 2.0), g, theme::TEXT);

                    let cps = text.chars().count() as f64 / (we - ws).max(0.05);
                    let cc = if cps > CPS_MAX { theme::RED } else { theme::TEXT };
                    painter.text(Pos2::new(r.right() - 8.0, r.center().y), egui::Align2::RIGHT_CENTER, format!("{cps:.0}"), small, cc);

                    let resp = resp.on_hover_text(if cps > CPS_MAX { "Too fast to read comfortably" } else { "Jump here" });
                    if resp.clicked() {
                        seek = Some(pg.start + 0.01);
                    }
                }
            });

        ui.add_space(10.0);
        egui::CollapsingHeader::new("Generate again").default_open(false).show(ui, |ui| {
            self.speech_controls(ui);
            ui.add_space(6.0);
            if ui.button("Import .srt").on_hover_text("Replaces the captions").clicked() {
                self.import_srt();
            }
            if ui.button("Remove all captions").clicked() {
                self.project.captions.clear();
            }
        });

        let words = &mut self.project.captions;
        if let Some((s, e)) = retime {
            captions::retime_page(words, p, s, e);
        }
        if let Some(text) = commit {
            if text.split_whitespace().next().is_none() {
                words.drain(p.first..p.last);
            } else if text.split_whitespace().collect::<Vec<_>>().join(" ") != captions::page_text(words, p) {
                captions::set_page_text(words, p, &text);
            }
        } else if remove {
            words.drain(p.first..p.last);
        }
        if add {
            // At the playhead when it is between captions, else right after this one.
            let t = if self.playhead > e { self.playhead } else { e + 0.05 };
            let next = pages.get(cur + 1).map(|n| n.start).unwrap_or(f64::MAX);
            let end = (t + 1.5).min(next - 0.05).max(t + 0.3);
            captions::insert_text(words, t, end, "New caption");
            seek = Some(t + 0.01);
        }
        if let Some(t) = seek {
            self.stop();
            self.playhead = t;
            self.scrub_dirty = true;
        }
    }

    /// Font, stroke, background and position, each with a reset.
    fn style_tab(&mut self, ui: &mut egui::Ui) {
        let d = CaptionStyle::default();
        let s = &mut self.project.caption_style;

        let changed = s.words != d.words
            || s.size != d.size
            || s.color != d.color
            || s.uppercase != d.uppercase
            || s.highlight != d.highlight
            || s.active != d.active;
        let all = group(ui, "Character", changed, |ui| {
            if prop(ui, "Words at once", s.words != d.words, |ui| {
                let mut n = s.words as u32;
                if ui.add(egui::Slider::new(&mut n, 1..=12)).changed() {
                    s.words = n as usize;
                }
            }) {
                s.words = d.words;
            }
            if prop(ui, "Size", s.size != d.size, |ui| {
                ui.add(egui::Slider::new(&mut s.size, 24.0..=180.0).max_decimals(0));
            }) {
                s.size = d.size;
            }
            if prop(ui, "Color", s.color != d.color, |ui| color_ctrl(ui, &mut s.color)) {
                s.color = d.color;
            }
            if prop(ui, "Case", s.uppercase != d.uppercase, |ui| {
                egui::ComboBox::from_id_salt("caption_case")
                    .width(ui.available_width())
                    .selected_text(if s.uppercase { "UPPERCASE" } else { "Mixed" })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut s.uppercase, false, "Mixed");
                        ui.selectable_value(&mut s.uppercase, true, "UPPERCASE");
                    });
            }) {
                s.uppercase = d.uppercase;
            }
            if prop(ui, "Spoken word", s.highlight != d.highlight || s.active != d.active, |ui| {
                ui.checkbox(&mut s.highlight, "").on_hover_text("Color the word being spoken");
                if s.highlight {
                    color_ctrl(ui, &mut s.active);
                }
            }) {
                s.highlight = d.highlight;
                s.active = d.active;
            }
        });
        if all {
            s.words = d.words;
            s.size = d.size;
            s.color = d.color;
            s.uppercase = d.uppercase;
            s.highlight = d.highlight;
            s.active = d.active;
        }

        let changed = s.outline != d.outline || s.outline_w != d.outline_w;
        let all = group(ui, "Stroke", changed, |ui| {
            if prop(ui, "Color", s.outline != d.outline, |ui| color_ctrl(ui, &mut s.outline)) {
                s.outline = d.outline;
            }
            if prop(ui, "Size", s.outline_w != d.outline_w, |ui| {
                let mut w = s.outline_w * 100.0;
                if ui.add(egui::Slider::new(&mut w, 0.0..=25.0).max_decimals(1)).changed() {
                    s.outline_w = w / 100.0;
                }
            }) {
                s.outline_w = d.outline_w;
            }
        });
        if all {
            s.outline = d.outline;
            s.outline_w = d.outline_w;
        }

        let all = group(ui, "Background", s.background != d.background, |ui| {
            if prop(ui, "Color", s.background != d.background, |ui| color_ctrl(ui, &mut s.background)) {
                s.background = d.background;
            }
        });
        if all {
            s.background = d.background;
        }

        let all = group(ui, "Position", s.y != d.y, |ui| {
            if prop(ui, "Height", s.y != d.y, |ui| {
                let mut y = s.y * 100.0;
                if ui.add(egui::Slider::new(&mut y, 5.0..=95.0).suffix("%").max_decimals(0)).changed() {
                    s.y = y / 100.0;
                }
            }) {
                s.y = d.y;
            }
            prop(ui, "Anchor", false, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (name, y) in [("Top", 0.12), ("Middle", 0.5), ("Bottom", 0.82)] {
                    if ui.selectable_label((s.y - y).abs() < 0.005, name).clicked() {
                        s.y = y;
                    }
                }
            });
            ui.weak("You can also drag the caption in the preview.");
        });
        if all {
            s.y = d.y;
        }
    }

    /// Draws the caption for the playhead over the preview `rect`. Returns its
    /// rect in points, for picking and dragging.
    pub(super) fn paint_captions(&mut self, ui: &egui::Ui, rect: Rect) -> Option<Rect> {
        if self.project.captions.is_empty() || self.project.captions_hidden {
            return None;
        }
        let ppp = ui.ctx().pixels_per_point();
        let (fw, fh) = ((rect.width() * ppp).round() as u32, (rect.height() * ppp).round() as u32);
        if fw < 8 || fh < 8 {
            return None;
        }
        let style = &self.project.caption_style;
        let words = &self.project.captions;
        let pages = captions::pages(words, style.words);
        let state = captions::state_at(&pages, words, style, self.playhead);
        let key = match state {
            Some((p, a)) => format!(
                "{fw}x{fh} {} {a:?} {} {}",
                p.first,
                captions::page_text(words, p),
                serde_json::to_string(style).unwrap_or_default()
            ),
            None => String::new(),
        };
        if self.cap_tex.as_ref().map(|c| c.key != key).unwrap_or(true) {
            let tex = state.and_then(|(p, a)| captions::render(words, style, p, a, fw, fh)).map(|img| {
                let ci = ColorImage::from_rgba_unmultiplied([img.w as usize, img.h as usize], &img.rgba);
                let t = ui.ctx().load_texture("captions", ci, TextureOptions::LINEAR);
                (t, Rect::from_min_size(Pos2::new(img.x as f32, img.y as f32), Vec2::new(img.w as f32, img.h as f32)))
            });
            self.cap_tex = Some(CaptionTex { key, tex });
        }
        let (tex, r) = self.cap_tex.as_ref()?.tex.as_ref()?;
        let r = Rect::from_min_size(rect.min + r.min.to_vec2() / ppp, r.size() / ppp);
        ui.painter_at(rect).image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        if self.sel == Sel::Captions {
            ui.painter_at(rect.expand(2.0)).rect_stroke(r, 2, egui::Stroke::new(1.5_f32, C_SEL), egui::StrokeKind::Outside);
        }
        Some(r)
    }
}
