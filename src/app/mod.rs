//! The app: a projects home screen, and per project a Record tab and an Edit tab.

mod captions;
mod edit;
mod home;
mod output;
mod record;
pub mod theme;

use crate::export::ExportState;
use crate::media;
use crate::media::{THUMB_H, THUMB_W};
use crate::model::*;
use crate::player::{Playback, Scrubber, VFrame};
use crate::projects;
use crate::recorder::Recording;
use crate::textimg;
use eframe::egui::{self, Color32, ColorImage, Key, TextureHandle, TextureOptions};
use rodio::MixerDeviceSink;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PREVIEW_SHORT: u32 = 360;
/// Width of the track header column on the timeline.
const HEAD_W: f32 = 150.0;
const RULER_H: f32 = 24.0;
const TEXT_H: f32 = 30.0;
const CAP_H: f32 = 32.0;
const VIDEO_H: f32 = 56.0;
const AUDIO_H: f32 = 40.0;
const GAP: f32 = 3.0;
const EDGE: f32 = 7.0;
/// Pixels within which a dragged clip snaps to an edge or the playhead.
const SNAP: f32 = 8.0;

const C_VIDEO: Color32 = Color32::from_rgb(99, 102, 241);
const C_AUDIO: Color32 = Color32::from_rgb(16, 185, 129);
const C_TEXT: Color32 = Color32::from_rgb(217, 70, 239);
const C_CAP: Color32 = Color32::from_rgb(20, 160, 150);
const C_SEL: Color32 = Color32::from_rgb(255, 255, 255);
const C_HEAD: Color32 = Color32::from_rgb(255, 255, 255);

#[derive(Clone, Copy, PartialEq)]
enum Sel {
    None,
    Captions,
    Media(u64),
    Clip(u64),
    Text(u64),
}

/// What Cmd+C copied.
enum Copied {
    None,
    /// Clips with their linked clips, each with its track id.
    Clips(Vec<(u64, Clip)>),
    Text(TextItem),
}

#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Body,
    Left,
    Right,
}

enum Drag {
    None,
    Playhead,
    /// Clip `id` and its linked clips as they were when the drag began.
    Clip { id: u64, x0: f32, zone: Zone, orig: Vec<Clip> },
    Text { idx: usize, x0: f32, zone: Zone, orig: TextItem },
    /// Caption page `first..last`, its times when the drag began, and how far it may go.
    Caption { first: usize, last: usize, x0: f32, zone: Zone, s0: f64, e0: f64, lo: f64, hi: f64 },
    /// Every caption, with Shift held, as they were when the drag began.
    AllCaptions { x0: f32, orig: Vec<Word> },
    /// The timeline scrollbar thumb.
    Scroll { x0: f32, s0: f32 },
    /// A track header, now at this index in the project's tracks.
    Track { cur: usize },
}

#[derive(Clone, Copy)]
enum Hit {
    Clip(u64, Zone),
    Text(usize, Zone),
    /// Index into the caption pages.
    Caption(usize, Zone),
}

/// The picture of one video track in the preview.
struct Layer {
    tex: TextureHandle,
    /// Size and top-left in preview frame pixels.
    w: u32,
    h: u32,
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Project,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Record,
    Edit,
}

pub struct App {
    screen: Screen,
    tab: Tab,
    /// Folder of the open project.
    dir: Option<PathBuf>,
    /// What is on disk, to know when to autosave.
    saved: Project,
    changed_at: Option<Instant>,
    home: home::Home,
    studio: record::Studio,

    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    gesture: bool,
    history_op: bool,
    sel: Sel,
    /// Clips picked together with ⌘ or ⇧ click; they move and delete as one.
    picked: Vec<u64>,
    /// When to render the transitions ahead for playback (after edits settle).
    prepare_at: Option<Instant>,
    clipboard: Copied,
    playhead: f64,
    zoom: f32,
    thumbs: HashMap<u64, TextureHandle>,
    /// Filmstrip frames per media id, for the timeline.
    strips: HashMap<u64, StripTex>,
    /// Filmstrips decoded in the background, waiting to become textures.
    strip_new: Arc<Mutex<Vec<(u64, PathBuf, media::Strip)>>>,
    /// One per video track, bottom layer first.
    layers: Vec<Option<Layer>>,
    preview_dims: (u32, u32),
    /// Timeline scrolled this far, in pixels.
    tl_scroll: f32,
    playback: Option<Playback>,
    scrub: Scrubber,
    scrub_dirty: bool,
    drag: Drag,
    export_open: bool,
    export_short: u32,
    export: Option<Arc<Mutex<ExportState>>>,
    status: String,
    status_at: Option<Instant>,
    /// ffmpeg or ffprobe is not installed: nothing can be imported or exported.
    no_ffmpeg: bool,
    audio_out: Option<MixerDeviceSink>,
    /// Output picked by the user; None follows the system default.
    audio_choice: Option<String>,
    /// Device the sink actually plays on.
    audio_dev: String,
    /// When the output device was last checked during playback.
    out_checked: Instant,
    /// Dragging a corner of the selected clip in the preview resizes it.
    clip_resize: bool,
    rec: Option<Recording>,
    speech: Option<captions::SpeechTask>,
    speech_model: crate::transcribe::SpeechModel,
    /// Index into transcribe::LANGUAGES.
    speech_lang: usize,
    cap_tex: Option<captions::CaptionTex>,
    cap_edit: Option<captions::PageEdit>,
    cap_tab: captions::CapTab,
    /// Caption row last scrolled into view.
    cap_row: Option<usize>,
}

/// A video's filmstrip as textures.
pub struct StripTex {
    /// Seconds of source between frames.
    pub step: f64,
    /// Frame width over height.
    pub aspect: f32,
    pub frames: Vec<TextureHandle>,
}

/// Files the app can import.
pub(super) const MEDIA_EXT: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "mp3", "wav", "m4a", "aac", "flac", "ogg", "png", "jpg", "jpeg", "webp", "bmp", "heic", "gif",
];

/// Asks for media files to import. None when cancelled.
pub(super) fn pick_media() -> Option<Vec<PathBuf>> {
    rfd::FileDialog::new().add_filter("Media", MEDIA_EXT).pick_files().filter(|f| !f.is_empty())
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        theme::apply(&cc.egui_ctx, textimg::font_bytes());
        crate::camera::watch_devices();
        let audio_choice = output::load_choice();
        let (audio_out, audio_dev) = match output::open(audio_choice.as_deref()) {
            Some((s, n)) => (Some(s), n),
            None => (None, String::new()),
        };
        let mut app = Self {
            screen: Screen::Home,
            tab: Tab::Record,
            dir: None,
            saved: Project::default(),
            changed_at: None,
            home: home::Home::default(),
            studio: record::Studio::default(),
            project: Project::default(),
            undo: vec![],
            redo: vec![],
            gesture: false,
            history_op: false,
            sel: Sel::None,
            picked: vec![],
            prepare_at: None,
            clipboard: Copied::None,
            playhead: 0.0,
            zoom: 60.0,
            thumbs: HashMap::new(),
            strips: HashMap::new(),
            strip_new: Default::default(),
            layers: vec![],
            preview_dims: (0, 0),
            tl_scroll: 0.0,
            playback: None,
            scrub: Scrubber::new(),
            scrub_dirty: true,
            drag: Drag::None,
            export_open: false,
            export_short: 1080,
            export: None,
            status: String::new(),
            status_at: None,
            no_ffmpeg: ["ffmpeg", "ffprobe"].iter().any(|b| {
                std::process::Command::new(b).arg("-version").output().map(|o| !o.status.success()).unwrap_or(true)
            }),
            audio_out,
            audio_choice,
            audio_dev,
            out_checked: Instant::now(),
            clip_resize: false,
            rec: None,
            speech: None,
            // The best model already on this Mac, else the small one.
            speech_model: crate::transcribe::SpeechModel::ALL
                .into_iter()
                .rev()
                .find(|m| m.installed())
                .unwrap_or(crate::transcribe::SpeechModel::Base),
            speech_lang: 0,
            cap_tex: None,
            cap_edit: None,
            cap_tab: Default::default(),
            cap_row: None,
        };
        // `rustycutter <project folder>` opens that project.
        if let Some(dir) = std::env::args().nth(1) {
            app.open_project(&cc.egui_ctx, PathBuf::from(dir));
        }
        app
    }

    /// Short message shown as a toast.
    fn say(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_at = Some(Instant::now());
    }

    // ---------- project actions ----------

    /// Adds files to the media library. Returns the new media ids.
    fn import(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) -> Vec<u64> {
        let mut ids = vec![];
        for p in paths {
            let id = self.project.next_id;
            match media::probe(&p, id) {
                Ok(m) => {
                    self.project.next_id += 1;
                    self.load_thumb(ctx, &m);
                    self.project.media.push(m);
                    ids.push(id);
                }
                Err(e) => self.say(e),
            }
        }
        if !ids.is_empty() {
            self.say(format!("Imported {} file(s).", ids.len()));
        }
        ids
    }

    /// A new project made from files, without recording: they go on the
    /// timeline one after another and the editor opens.
    fn new_project_from(&mut self, ctx: &egui::Context, name: &str, files: Vec<PathBuf>) {
        let dir = match projects::create(name, &Project::default()) {
            Ok(dir) => dir,
            Err(e) => return self.say(format!("Cannot create project: {e}")),
        };
        self.home.reload();
        self.open_project(ctx, dir);
        let ids = self.import(ctx, files);
        self.project.append_media(&ids);
        self.tab = Tab::Edit;
        self.save_now();
    }

    fn load_thumb(&mut self, ctx: &egui::Context, m: &MediaItem) {
        if let Some(rgba) = media::thumbnail(m) {
            let img = ColorImage::from_rgba_unmultiplied([THUMB_W as usize, THUMB_H as usize], &rgba);
            let tex = ctx.load_texture(format!("thumb{}", m.id), img, TextureOptions::LINEAR);
            self.thumbs.insert(m.id, tex);
        }
        if m.kind == MediaKind::Video && !self.strips.contains_key(&m.id) {
            let (m, out, ctx) = (m.clone(), self.strip_new.clone(), ctx.clone());
            std::thread::spawn(move || {
                if let Some(s) = media::filmstrip(&m) {
                    out.lock().unwrap().push((m.id, m.path.clone(), s));
                    ctx.request_repaint();
                }
            });
        }
    }

    /// Turns finished filmstrips into textures, if their media is still here.
    fn poll_strips(&mut self, ctx: &egui::Context) {
        let done: Vec<_> = std::mem::take(&mut *self.strip_new.lock().unwrap());
        for (id, path, s) in done {
            if self.project.media(id).map(|m| m.path != path).unwrap_or(true) {
                continue;
            }
            let frames = s
                .frames
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let img = ColorImage::from_rgba_unmultiplied([s.w as usize, s.h as usize], f);
                    ctx.load_texture(format!("strip{id}_{i}"), img, TextureOptions::LINEAR)
                })
                .collect();
            self.strips.insert(id, StripTex { step: s.step, aspect: s.w as f32 / s.h as f32, frames });
        }
    }

    /// Unlinks the selected clip from its picture or sound, so each moves on its own.
    fn unlink(&mut self) {
        let Sel::Clip(id) = self.sel else { return };
        for c in self.project.linked(id) {
            if let Some(c) = self.project.clip_mut(c) {
                c.link = None;
            }
        }
        self.say("Unlinked. Picture and sound now move on their own.");
    }

    fn first_video(&self) -> Option<&MediaItem> {
        self.project.first_video()
    }

    /// Puts media on the timeline, see `Project::place_media`, and selects it.
    fn place_media(&mut self, media_id: u64, start: f64, ti: Option<usize>) -> Option<u64> {
        let id = self.project.place_media(media_id, start, ti)?;
        self.sel = Sel::Clip(id);
        Some(id)
    }

    /// Adds media at `at`, or a video after the last clip on V1 and audio at the playhead.
    fn add_to_timeline(&mut self, media_id: u64, at: Option<f64>) -> Option<u64> {
        let audio = self.project.media(media_id).map(|m| m.kind == MediaKind::Audio).unwrap_or(false);
        let v1 = self.project.tracks.iter().position(|t| t.kind == TrackKind::Video);
        let start = at.unwrap_or_else(|| match (audio, v1) {
            (false, Some(i)) => self.project.tracks[i].end(),
            _ => self.playhead,
        });
        self.place_media(media_id, start, None)
    }

    fn add_text(&mut self) {
        self.project.text_track = true;
        let id = self.project.new_id();
        self.project.texts.push(TextItem {
            id,
            text: "Your text".into(),
            start: self.playhead,
            duration: 3.0,
            size: 96.0,
            color: [255, 255, 255],
            background: false,
            x: 0.5,
            y: 0.8,
        });
        self.sel = Sel::Text(id);
    }

    fn clip_locked(&self, id: u64) -> bool {
        self.project.clip_locked(id)
    }

    /// The selected clip, or every picked clip when it is one of them.
    fn selected_clips(&self) -> Vec<u64> {
        match self.sel {
            Sel::Clip(id) if self.picked.contains(&id) => self.picked.clone(),
            Sel::Clip(id) => vec![id],
            _ => vec![],
        }
    }

    /// ⌘ or ⇧ click: adds a clip to the picked ones, or takes it out.
    fn pick(&mut self, id: u64) {
        if self.picked.is_empty() {
            if let Sel::Clip(cur) = self.sel {
                self.picked.push(cur);
            }
        }
        if let Some(i) = self.picked.iter().position(|&c| c == id) {
            self.picked.remove(i);
            self.sel = self.picked.last().map(|&c| Sel::Clip(c)).unwrap_or(Sel::None);
        } else {
            self.picked.push(id);
            self.sel = Sel::Clip(id);
        }
    }

    /// Moves the selected clips so the first starts at the playhead.
    fn move_to_playhead(&mut self) {
        let ids = self.selected_clips();
        self.project.move_clips_to(&ids, self.playhead);
        self.scrub_dirty = true;
    }

    /// Puts a video, picture or GIF over what plays at the playhead, small in
    /// a corner, like the camera when recording.
    fn add_on_top(&mut self, media_id: u64) {
        let t = self.playhead;
        let p = &self.project;
        let vt = crate::player::video_tracks(p);
        let top = vt.iter().rposition(|&i| p.tracks[i].clips.iter().any(|c| c.start <= t + 1e-6 && t < c.end() - 1e-6));
        let ti = match top {
            Some(k) => Some(vt.get(k + 1).copied().unwrap_or_else(|| self.project.add_track(TrackKind::Video))),
            None => None,
        };
        let Some(id) = self.place_media(media_id, t, ti) else { return };
        if top.is_some() {
            if let Some(c) = self.project.clip_mut(id) {
                c.scale = 0.35;
                c.x = 0.82;
                c.y = 0.76;
            }
            self.say("Added over the video. Drag it in the preview, pull a corner to resize.");
        }
        self.picked.clear();
        self.scrub_dirty = true;
    }

    fn delete_selected(&mut self) {
        match self.sel {
            Sel::Clip(_) => {
                for id in self.selected_clips() {
                    self.project.delete_clip(id);
                }
                self.picked.clear();
            }
            Sel::Text(id) if !self.project.texts_locked => self.project.texts.retain(|c| c.id != id),
            Sel::Media(id) => {
                self.project.remove_media(id);
                self.thumbs.remove(&id);
                self.strips.remove(&id);
            }
            _ => return,
        }
        self.sel = Sel::None;
    }

    fn copy_selected(&mut self) {
        self.clipboard = match self.sel {
            Sel::Clip(id) => Copied::Clips(self.project.copy_clip(id)),
            Sel::Text(id) => match self.project.texts.iter().find(|c| c.id == id) {
                Some(c) => Copied::Text(c.clone()),
                None => return,
            },
            _ => return self.say("Select a clip or a text to copy."),
        };
        self.say("Copied. Cmd+V puts it at the playhead.");
    }

    fn paste(&mut self) {
        match &self.clipboard {
            Copied::None => return,
            Copied::Clips(clips) => {
                let ids = self.project.paste_clips(clips, self.playhead);
                let pick = match self.sel {
                    Sel::Clip(id) => clips.iter().position(|(_, c)| c.id == id),
                    _ => None,
                };
                if let Some(&id) = ids.get(pick.unwrap_or(0)) {
                    self.sel = Sel::Clip(id);
                }
            }
            Copied::Text(c) => match self.project.paste_text(c, self.playhead) {
                Some(id) => self.sel = Sel::Text(id),
                None => self.say("The Text track is locked."),
            },
        }
        self.scrub_dirty = true;
    }

    /// Cuts the selected clip (with its linked clips), text or caption at the playhead.
    fn split(&mut self) {
        let t = self.playhead;
        match self.sel {
            Sel::Clip(id) => self.project.split_linked(id, t),
            Sel::Text(id) if !self.project.texts_locked => {
                if let Some(i) = self.project.texts.iter().position(|c| c.id == id) {
                    self.project.split_text(i, t);
                }
            }
            Sel::Captions if !self.project.captions_locked => self.project.split_captions(t),
            _ => self.say("Select a clip to split, or use Split all."),
        }
    }

    fn split_all(&mut self) {
        self.project.split_all(self.playhead);
    }

    fn do_undo(&mut self) {
        if let Some(p) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.project, p));
            self.history_op = true;
            self.scrub_dirty = true;
        }
    }

    fn do_redo(&mut self) {
        if let Some(p) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.project, p));
            self.history_op = true;
            self.scrub_dirty = true;
        }
    }

    /// Opens a project folder, closing the current one.
    /// An empty project opens on Record, one with clips on Edit.
    fn open_project(&mut self, ctx: &egui::Context, dir: PathBuf) {
        let p = match projects::load(&dir) {
            Ok(p) => p,
            Err(e) => {
                self.say(format!("Cannot open project: {e}"));
                return;
            }
        };
        self.close_project();
        for m in p.media.clone() {
            self.load_thumb(ctx, &m);
        }
        self.saved = p.clone();
        self.project = p;
        self.dir = Some(dir);
        self.screen = Screen::Project;
        self.prepare_at = Some(Instant::now());
        self.tab = if self.project.media.is_empty() { Tab::Record } else { Tab::Edit };
    }

    fn close_project(&mut self) {
        self.save_now();
        self.stop();
        self.studio.close();
        self.project = Project::default();
        self.saved = Project::default();
        self.dir = None;
        self.undo.clear();
        self.clipboard = Copied::None;
        self.redo.clear();
        self.thumbs.clear();
        self.strips.clear();
        self.sel = Sel::None;
        self.playhead = 0.0;
        self.scrub_dirty = true;
        self.layers.clear();
        self.tl_scroll = 0.0;
        self.export_open = false;
    }

    fn project_name(&self) -> String {
        self.dir
            .as_ref()
            .and_then(|d| d.file_name())
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    fn save_now(&mut self) {
        let Some(dir) = &self.dir else { return };
        if self.project == self.saved {
            return;
        }
        match projects::save(dir, &self.project) {
            Ok(()) => self.saved = self.project.clone(),
            Err(e) => self.say(format!("Save failed: {e}")),
        }
        self.changed_at = None;
    }

    /// Saves a moment after the last change, when no gesture is going on.
    fn autosave(&mut self, ctx: &egui::Context) {
        if self.dir.is_none() || self.project == self.saved {
            self.changed_at = None;
            return;
        }
        let t = *self.changed_at.get_or_insert_with(Instant::now);
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input();
        if t.elapsed() > Duration::from_millis(800) && !busy {
            self.save_now();
        } else {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }

    // ---------- playback ----------

    fn preview_size(&self) -> (u32, u32) {
        self.project.aspect.size(PREVIEW_SHORT)
    }

    fn toggle_play(&mut self) {
        if self.playback.is_some() {
            self.stop();
        } else {
            if self.playhead >= self.project.duration() - 0.05 {
                self.playhead = 0.0;
            }
            let (w, h) = self.preview_size();
            self.preview_dims = (w, h);
            self.ensure_output();
            let mixer = self.audio_out.as_ref().map(|s| s.mixer());
            self.playback = Some(Playback::start(self.project.clone(), self.playhead, w, h, mixer));
        }
    }

    /// Reopens the sound output if the wanted device changed (e.g. headset plugged in
    /// or a new system default).
    fn ensure_output(&mut self) {
        let want = self.wanted_output();
        if self.audio_out.is_none() || want.as_deref() != Some(self.audio_dev.as_str()) {
            self.audio_out = None;
            if let Some((s, n)) = output::open(want.as_deref()) {
                self.audio_out = Some(s);
                self.audio_dev = n;
            }
        }
    }

    /// The chosen device when it is connected, else the system default.
    fn wanted_output(&self) -> Option<String> {
        match &self.audio_choice {
            Some(n) if output::names().contains(n) => Some(n.clone()),
            _ => output::default_name(),
        }
    }

    /// During playback, moves the sound to the wanted device once a second
    /// if it changed (headphones connected or a new system default).
    fn follow_output(&mut self) {
        if self.playback.is_none() || self.out_checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.out_checked = Instant::now();
        if self.wanted_output().as_deref() != Some(self.audio_dev.as_str()) {
            self.stop();
            self.toggle_play();
        }
    }

    fn set_output(&mut self, choice: Option<String>) {
        output::save_choice(choice.as_deref());
        self.audio_choice = choice;
        self.stop();
        self.ensure_output();
    }

    fn stop(&mut self) {
        self.playback = None;
        self.scrub_dirty = true;
    }

    /// Shows `fr` as video layer `i`; None or an empty frame hides it.
    fn set_layer(&mut self, ctx: &egui::Context, i: usize, fr: Option<VFrame>) {
        if self.layers.len() <= i {
            self.layers.resize_with(i + 1, || None);
        }
        let Some(fr) = fr.filter(|f| !f.rgba.is_empty() && f.rgba.len() == (f.w * f.h * 4) as usize) else {
            self.layers[i] = None;
            return;
        };
        let img = ColorImage::from_rgba_unmultiplied([fr.w as usize, fr.h as usize], &fr.rgba);
        match &mut self.layers[i] {
            Some(l) => {
                l.tex.set(img, TextureOptions::LINEAR);
                (l.w, l.h, l.x, l.y) = (fr.w, fr.h, fr.x, fr.y);
            }
            None => {
                let tex = ctx.load_texture(format!("layer{i}"), img, TextureOptions::LINEAR);
                self.layers[i] = Some(Layer { tex, w: fr.w, h: fr.h, x: fr.x, y: fr.y });
            }
        }
    }

    fn tick_preview(&mut self, ctx: &egui::Context) {
        let n = crate::player::video_tracks(&self.project).len();
        self.layers.truncate(n);
        self.follow_output();
        if let Some(pb) = &mut self.playback {
            let now = pb.now();
            let frames = pb.poll();
            self.playhead = now;
            for (i, fr) in frames.into_iter().enumerate() {
                if let Some(fr) = fr {
                    self.set_layer(ctx, i, Some(fr));
                }
            }
            if now >= self.project.duration() {
                self.playhead = self.project.duration();
                self.stop();
            }
            ctx.request_repaint();
            return;
        }
        if let Some(s) = self.scrub.poll() {
            for (i, fr) in s.layers.into_iter().enumerate() {
                self.set_layer(ctx, i, fr);
            }
            // The preview was already drawn this frame; show the new picture.
            ctx.request_repaint();
        }
        if self.scrub_dirty {
            self.scrub_dirty = false;
            let (w, h) = self.preview_size();
            self.preview_dims = (w, h);
            self.scrub.request(self.project.clone(), self.playhead, w, h);
        }
        if self.scrub.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    // ---------- UI ----------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (copy, paste) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            // On macOS egui turns Cmd+C and Cmd+V into copy and paste events.
            (
                i.events.iter().any(|e| matches!(e, egui::Event::Copy)) || (cmd && i.key_pressed(Key::C)),
                i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))) || (cmd && i.key_pressed(Key::V)),
            )
        });
        if copy {
            self.copy_selected();
        }
        if paste {
            self.paste();
        }
        let (space, del, s, z, shz, y, home, left, right, shift, save, split_all) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::S) && !cmd && !i.modifiers.shift,
                i.key_pressed(Key::Z) && cmd && !i.modifiers.shift,
                i.key_pressed(Key::Z) && cmd && i.modifiers.shift,
                i.key_pressed(Key::Y) && cmd,
                i.key_pressed(Key::Home),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.modifiers.shift,
                i.key_pressed(Key::S) && cmd,
                i.key_pressed(Key::S) && !cmd && i.modifiers.shift,
            )
        });
        if space {
            self.toggle_play();
        }
        if del {
            self.delete_selected();
        }
        if s {
            self.split();
        }
        if split_all {
            self.split_all();
        }
        if z {
            self.do_undo();
        }
        if shz || y {
            self.do_redo();
        }
        if save {
            self.save_now();
            self.say("Saved.");
        }
        let step = if shift { 1.0 } else { 1.0 / FPS };
        if home || left || right {
            self.stop();
            if home {
                self.playhead = 0.0;
            }
            if left {
                self.playhead = (self.playhead - step).max(0.0);
            }
            if right {
                self.playhead += step;
            }
            self.scrub_dirty = true;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.screen == Screen::Home {
            self.home_screen(ctx);
            self.toast(ctx);
            return;
        }

        // Undo bookkeeping: one snapshot per gesture (drag, typing, click).
        self.history_op = false;
        let before = self.project.clone();

        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.import(ctx, dropped);
            self.tab = Tab::Edit;
        }

        self.project_bar(ctx);
        match self.tab {
            Tab::Record => self.record_tab(ctx),
            Tab::Edit => {
                self.shortcuts(ctx);
                self.edit_tab(ctx);
            }
        }
        self.sync_studio(ctx);
        self.poll_recording(ctx);
        self.poll_speech(ctx);
        self.poll_strips(ctx);
        self.toast(ctx);
        if self.screen == Screen::Home {
            return;
        }

        if self.project != before && !self.history_op {
            if !self.gesture {
                self.undo.push(before);
                if self.undo.len() > 200 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.gesture = true;
            }
            if self.playback.is_some() {
                self.stop();
            }
            self.scrub_dirty = true;
            self.prepare_at = Some(Instant::now() + Duration::from_millis(800));
        }
        if self.prepare_at.is_some_and(|t| Instant::now() >= t) && !self.gesture {
            self.prepare_at = None;
            let (w, h) = self.preview_size();
            crate::player::prepare(&self.project, w, h);
        }
        if let Some(t) = self.prepare_at {
            ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
        }
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        if !pointer_down && !ctx.wants_keyboard_input() {
            self.gesture = false;
        }

        if self.tab == Tab::Edit {
            self.tick_preview(ctx);
        }
        self.autosave(ctx);
    }
}

impl App {
    /// Top bar inside a project: back, name, Record/Edit tabs, export.
    fn project_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("project_bar")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(14, 10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let recording = self.rec.is_some();
                    if ui
                        .add_enabled(!recording, egui::Button::new("‹  Projects").fill(Color32::TRANSPARENT))
                        .clicked()
                    {
                        self.close_project();
                        self.screen = Screen::Home;
                        self.home.reload();
                        return;
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(self.project_name()).size(16.0).strong());

                    let mut tab = self.tab;
                    let w = 220.0;
                    let x = ui.max_rect().center().x - w / 2.0;
                    let r = egui::Rect::from_min_size(egui::pos2(x, ui.min_rect().top() - 2.0), egui::vec2(w, 40.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                        ui.add_enabled_ui(!recording, |ui| {
                            theme::segmented(ui, &mut tab, &[(Tab::Record, "⏺  Record"), (Tab::Edit, "✂  Edit")]);
                        });
                    });
                    if tab != self.tab {
                        self.tab = tab;
                        self.stop();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.tab == Tab::Edit {
                            let ok = self.project.has_clips() || !self.project.texts.is_empty();
                            if ui.add_enabled_ui(ok, |ui| theme::primary(ui, "⬆  Export")).inner.clicked() {
                                self.export_open = true;
                            }
                        }
                        if let Some(dir) = &self.dir {
                            if theme::ghost(ui, "📁  Folder").on_hover_text("Show the project folder in Finder").clicked() {
                                let _ = std::process::Command::new("open").arg(dir).spawn();
                            }
                        }
                    });
                });
            });
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let Some(t) = self.status_at else { return };
        let age = t.elapsed().as_secs_f32();
        if age > 4.0 || self.status.is_empty() {
            self.status_at = None;
            return;
        }
        let alpha = (4.0 - age).clamp(0.0, 1.0);
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::SURFACE2.gamma_multiply(alpha))
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER.gamma_multiply(alpha)))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(&self.status).color(theme::TEXT.gamma_multiply(alpha)));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

pub fn fmt_time(t: f64) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor() as u64;
    let s = t - m as f64 * 60.0;
    format!("{m}:{s:04.1}")
}
