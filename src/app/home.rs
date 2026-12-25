//! Home: the list of projects, and creating a new one with what it records.

use super::*;
use crate::projects::ProjectInfo;
use eframe::egui::{Align2, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use std::time::SystemTime;

const CARD_W: f32 = 250.0;
const CARD_H: f32 = 212.0;

#[derive(Default)]
pub struct Home {
    list: Option<Vec<ProjectInfo>>,
    covers: HashMap<PathBuf, Option<TextureHandle>>,
    new_open: bool,
    new_name: String,
    new_kind: RecKind,
    new_camera: bool,
    renaming: Option<(PathBuf, String)>,
    deleting: Option<PathBuf>,
}

impl Home {
    pub fn reload(&mut self) {
        self.list = None;
        self.covers.clear();
    }
}

fn ago(t: SystemTime) -> String {
    let s = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86399 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86400),
    }
}

impl App {
    pub(super) fn home_screen(&mut self, ctx: &egui::Context) {
        if self.home.list.is_none() {
            self.home.list = Some(projects::list());
        }
        let list = self.home.list.clone().unwrap_or_default();
        let mut open: Option<PathBuf> = None;

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(40, 32)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    logo(ui, 30.0);
                    ui.label(RichText::new("Rusty Cutter").size(26.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::primary(ui, "+  New project").clicked() {
                            self.home.new_open = true;
                            self.home.new_name = format!("Project {}", list.len() + 1);
                            self.home.new_kind = RecKind::Screen;
                            self.home.new_camera = true;
                        }
                        if theme::ghost(ui, "📁  Open folder").clicked() {
                            let _ = std::fs::create_dir_all(projects::root());
                            let _ = std::process::Command::new("open").arg(projects::root()).spawn();
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Record your screen, an app or your camera, then edit and export.").color(theme::MUTED));
                if self.no_ffmpeg {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("ffmpeg is not installed. Install it with Homebrew: brew install ffmpeg, then restart the app.")
                            .color(egui::Color32::from_rgb(240, 110, 110)),
                    );
                }
                ui.add_space(24.0);
                ui.label(RichText::new("Your projects").size(18.0).strong());
                ui.add_space(8.0);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let cols = ((ui.available_width() + 16.0) / (CARD_W + 16.0)).floor().max(1.0) as usize;
                    let mut items: Vec<Option<&ProjectInfo>> = vec![None];
                    items.extend(list.iter().map(Some));
                    for row in items.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            for it in row {
                                match it {
                                    None => {
                                        if self.new_card(ui).clicked() {
                                            self.home.new_open = true;
                                            self.home.new_name = format!("Project {}", list.len() + 1);
                                            self.home.new_kind = RecKind::Screen;
                                            self.home.new_camera = true;
                                        }
                                    }
                                    Some(p) => {
                                        if self.project_card(ui, ctx, p) {
                                            open = Some(p.dir.clone());
                                        }
                                    }
                                }
                            }
                        });
                        ui.add_space(16.0);
                    }
                });
            });

        self.new_project_window(ctx);
        self.rename_window(ctx);
        self.delete_window(ctx);
        if let Some(dir) = open {
            self.open_project(ctx, dir);
        }
    }

    fn new_card(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(CARD_W, CARD_H), Sense::click());
        let p = ui.painter();
        let hover = resp.hovered();
        p.rect_filled(r, 14, if hover { theme::SURFACE } else { theme::PANEL });
        p.rect_stroke(r, 14, Stroke::new(1.5_f32, if hover { theme::ACCENT } else { theme::BORDER }), StrokeKind::Inside);
        p.circle_filled(r.center() - Vec2::new(0.0, 16.0), 24.0, theme::ACCENT);
        let c = r.center() - Vec2::new(0.0, 16.0);
        p.line_segment([c - Vec2::new(9.0, 0.0), c + Vec2::new(9.0, 0.0)], Stroke::new(2.5_f32, Color32::WHITE));
        p.line_segment([c - Vec2::new(0.0, 9.0), c + Vec2::new(0.0, 9.0)], Stroke::new(2.5_f32, Color32::WHITE));
        p.text(r.center() + Vec2::new(0.0, 30.0), Align2::CENTER_CENTER, "New project", FontId::proportional(15.0), theme::TEXT);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// Draws one project card. True when clicked.
    fn project_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, info: &ProjectInfo) -> bool {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(CARD_W, CARD_H), Sense::click());
        let hover = resp.hovered();
        let p = ui.painter();
        p.rect_filled(r, 14, if hover { theme::SURFACE2 } else { theme::SURFACE });
        let img = Rect::from_min_size(r.min + Vec2::splat(8.0), Vec2::new(CARD_W - 16.0, (CARD_W - 16.0) * 9.0 / 16.0));
        p.rect_filled(img, 10, theme::BG);

        if !self.home.covers.contains_key(&info.dir) {
            let tex = info.cover.as_ref().and_then(media::thumbnail).map(|rgba| {
                let im = ColorImage::from_rgba_unmultiplied([THUMB_W as usize, THUMB_H as usize], &rgba);
                ctx.load_texture(format!("cover{}", info.dir.display()), im, TextureOptions::LINEAR)
            });
            self.home.covers.insert(info.dir.clone(), tex);
        }
        let p = ui.painter();
        match self.home.covers.get(&info.dir).and_then(|t| t.as_ref()) {
            Some(t) => {
                egui::Image::new((t.id(), img.size())).corner_radius(10).paint_at(ui, img);
            }
            None => {
                p.circle_stroke(img.center(), 16.0, Stroke::new(2.0_f32, theme::BORDER));
                p.circle_filled(img.center(), 8.0, theme::BORDER);
            }
        }
        let p = ui.painter();
        p.text(
            Pos2::new(r.left() + 12.0, img.bottom() + 12.0),
            Align2::LEFT_TOP,
            &info.name,
            FontId::proportional(15.0),
            theme::TEXT,
        );
        let meta = if info.clips == 0 {
            format!("Empty  ·  {}", ago(info.modified))
        } else {
            format!("{}  ·  {}", fmt_time(info.duration), ago(info.modified))
        };
        p.text(
            Pos2::new(r.left() + 12.0, img.bottom() + 34.0),
            Align2::LEFT_TOP,
            meta,
            FontId::proportional(12.0),
            theme::MUTED,
        );
        if hover {
            p.rect_stroke(r, 14, Stroke::new(1.5_f32, theme::ACCENT), StrokeKind::Inside);
        }
        let clicked = resp.clicked();
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).context_menu(|ui| {
            if ui.button("Open").clicked() {
                self.home.renaming = None;
                ui.close();
            }
            if ui.button("Rename…").clicked() {
                self.home.renaming = Some((info.dir.clone(), info.name.clone()));
                ui.close();
            }
            if ui.button("Show in Finder").clicked() {
                let _ = std::process::Command::new("open").arg(&info.dir).spawn();
                ui.close();
            }
            ui.separator();
            if ui.button(RichText::new("Move to Trash").color(theme::RED)).clicked() {
                self.home.deleting = Some(info.dir.clone());
                ui.close();
            }
        });
        clicked
    }

    fn new_project_window(&mut self, ctx: &egui::Context) {
        if !self.home.new_open {
            return;
        }
        let mut open = true;
        let mut create = false;
        egui::Window::new("New project")
            .collapsible(false)
            .resizable(false)
            .fixed_size(Vec2::new(460.0, 0.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                theme::section(ui, "Name");
                let r = ui.add(egui::TextEdit::singleline(&mut self.home.new_name).desired_width(f32::INFINITY).margin(Vec2::new(10.0, 8.0)));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    create = true;
                }
                theme::section(ui, "What will you record?");
                ui.horizontal(|ui| {
                    for (k, icon, label) in [
                        (RecKind::Screen, "🖥", "Screen"),
                        (RecKind::Window, "🗔", "App window"),
                        (RecKind::Camera, "📷", "Camera only"),
                    ] {
                        let on = self.home.new_kind == k;
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(136.0, 86.0), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, 12, if on { theme::SURFACE2 } else { theme::SURFACE });
                        p.rect_stroke(r, 12, Stroke::new(1.5_f32, if on { theme::ACCENT } else { theme::BORDER }), StrokeKind::Inside);
                        p.text(r.center() - Vec2::new(0.0, 12.0), Align2::CENTER_CENTER, icon, FontId::proportional(24.0), theme::TEXT);
                        p.text(r.center() + Vec2::new(0.0, 22.0), Align2::CENTER_CENTER, label, FontId::proportional(13.0), theme::TEXT);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.home.new_kind = k;
                        }
                    }
                });
                if self.home.new_kind != RecKind::Camera {
                    ui.checkbox(&mut self.home.new_camera, "Show me on camera too");
                }
                ui.label(RichText::new("You can change all of this later in the Record tab.").color(theme::MUTED).size(12.0));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if theme::primary(ui, "Create project").clicked() {
                        create = true;
                    }
                    if theme::ghost(ui, "Cancel").clicked() {
                        self.home.new_open = false;
                    }
                });
            });
        if !open {
            self.home.new_open = false;
        }
        if create {
            let mut p = Project::default();
            p.rec.kind = self.home.new_kind;
            let devs = crate::recorder::list_devices().ok();
            if self.home.new_camera || self.home.new_kind == RecKind::Camera {
                p.rec.camera = devs.as_ref().and_then(|d| d.cameras.first()).map(|c| c.0.clone());
            }
            p.rec.mic = devs
                .as_ref()
                .and_then(|d| d.default_mic.and_then(|i| d.mics.get(i)).or(d.mics.first()))
                .map(|m| m.1.clone());
            match projects::create(&self.home.new_name, &p) {
                Ok(dir) => {
                    self.home.new_open = false;
                    self.home.reload();
                    self.open_project(ctx, dir);
                }
                Err(e) => self.say(format!("Cannot create project: {e}")),
            }
        }
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some((dir, mut name)) = self.home.renaming.clone() else { return };
        let mut open = true;
        let mut done = false;
        egui::Window::new("Rename project")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(320.0).margin(Vec2::new(10.0, 8.0)));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = true;
                }
                if theme::primary(ui, "Rename").clicked() {
                    done = true;
                }
            });
        self.home.renaming = if open { Some((dir.clone(), name.clone())) } else { None };
        if done {
            self.home.renaming = None;
            match projects::rename(&dir, &name) {
                Ok(_) => self.home.reload(),
                Err(e) => self.say(format!("Cannot rename: {e}")),
            }
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.home.deleting.clone() else { return };
        let name = dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let mut open = true;
        let mut yes = false;
        egui::Window::new("Move to Trash?")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(format!("\"{name}\" and its recordings go to the Trash. You can restore them from there."));
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Move to Trash").color(Color32::WHITE)).fill(theme::RED)).clicked() {
                        yes = true;
                    }
                    if theme::ghost(ui, "Cancel").clicked() {
                        self.home.deleting = None;
                    }
                });
            });
        if !open {
            self.home.deleting = None;
        }
        if yes {
            self.home.deleting = None;
            match projects::trash(&dir) {
                Ok(()) => {
                    self.home.reload();
                    self.say("Moved to Trash.");
                }
                Err(e) => self.say(format!("Cannot move to Trash: {e}")),
            }
        }
    }
}

use eframe::egui::Pos2;

/// App mark: rounded accent square with a play triangle.
pub fn logo(ui: &mut egui::Ui, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, size * 0.28, theme::ACCENT);
    let c = r.center() + Vec2::new(size * 0.04, 0.0);
    let k = size * 0.2;
    p.add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(-k * 0.8, -k), c + Vec2::new(k, 0.0), c + Vec2::new(-k * 0.8, k)],
        Color32::WHITE,
        Stroke::NONE,
    ));
}
