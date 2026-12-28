use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const FPS: f64 = 30.0;
pub const IMAGE_DEFAULT_SECS: f64 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum MediaKind {
    Video,
    Image,
    Audio,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: u64,
    pub path: PathBuf,
    pub kind: MediaKind,
    /// Source length in seconds. Images have no real length.
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    /// Picture area to keep (w, h, x, y), e.g. to drop black bars. width/height are already cropped.
    #[serde(default)]
    pub crop: Option<[u32; 4]>,
}

impl MediaItem {
    /// ffmpeg filter prefix that applies the crop, with a trailing comma, or empty.
    pub fn crop_vf(&self) -> String {
        match self.crop {
            Some([w, h, x, y]) => format!("crop={w}:{h}:{x}:{y},"),
            None => String::new(),
        }
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum TrackKind {
    Video,
    Audio,
}

/// A piece of media on a track. Video tracks use the picture, audio tracks the sound.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Clip {
    pub id: u64,
    pub media: u64,
    /// Start on the timeline.
    pub start: f64,
    pub src_in: f64,
    pub src_out: f64,
    pub speed: f64,
    pub volume: f32,
    pub fade_in: f64,
    pub fade_out: f64,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Center in the frame, 0..1.
    pub x: f32,
    pub y: f32,
    /// Size, where 1 fits the whole frame.
    pub scale: f32,
    /// Clips with the same link move, trim, split and delete together
    /// (a video and its sound).
    pub link: Option<u64>,
    /// How the picture comes in from the clip before it on the track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// How the picture goes out when no clip follows it on the track: it
    /// blends into the tracks below, around its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<Transition>,
}

/// A transition into a clip from the clip before it on the same track, placed
/// around the cut by `align`. Each side runs on past the cut on its media, or
/// holds its last (first) frame where the media ends. With no clip before, it
/// plays over the start of the clip and comes in over the tracks below.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Transition {
    /// ffmpeg xfade name, one of `TRANSITIONS`.
    pub kind: String,
    pub duration: f64,
    #[serde(default)]
    pub align: Align,
}

/// Where a transition sits around the cut.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Align {
    /// All of it before the cut, over the end of the clip before.
    End,
    #[default]
    Center,
    /// All of it after the cut, over the start of the clip.
    Start,
}

impl Align {
    /// Share of the transition before the cut.
    pub fn before(self) -> f64 {
        match self {
            Align::End => 1.0,
            Align::Center => 0.5,
            Align::Start => 0.0,
        }
    }
}

/// Transitions offered: (ffmpeg xfade name, label, group).
pub const TRANSITIONS: &[(&str, &str, &str)] = &[
    ("fade", "Cross Dissolve", "Dissolve"),
    ("dissolve", "Noise Dissolve", "Dissolve"),
    ("fadeblack", "Dip to Black", "Dissolve"),
    ("fadewhite", "Dip to White", "Dissolve"),
    ("fadegrays", "Gray Dissolve", "Dissolve"),
    ("hblur", "Blur Dissolve", "Dissolve"),
    ("fadefast", "Fast Dissolve", "Dissolve"),
    ("fadeslow", "Slow Dissolve", "Dissolve"),
    ("distance", "Distance", "Dissolve"),
    ("pixelize", "Pixelize", "Dissolve"),
    ("circleopen", "Circle Open", "Iris"),
    ("circleclose", "Circle Close", "Iris"),
    ("circlecrop", "Circle Crop", "Iris"),
    ("rectcrop", "Square Crop", "Iris"),
    ("vertopen", "Barn Door Open", "Iris"),
    ("vertclose", "Barn Door Close", "Iris"),
    ("horzopen", "Split Open", "Iris"),
    ("horzclose", "Split Close", "Iris"),
    ("slideleft", "Slide Left", "Motion"),
    ("slideright", "Slide Right", "Motion"),
    ("slideup", "Slide Up", "Motion"),
    ("slidedown", "Slide Down", "Motion"),
    ("coverleft", "Cover Left", "Motion"),
    ("coverright", "Cover Right", "Motion"),
    ("coverup", "Cover Up", "Motion"),
    ("coverdown", "Cover Down", "Motion"),
    ("revealleft", "Reveal Left", "Motion"),
    ("revealright", "Reveal Right", "Motion"),
    ("revealup", "Reveal Up", "Motion"),
    ("revealdown", "Reveal Down", "Motion"),
    ("squeezeh", "Squeeze Horizontal", "Motion"),
    ("squeezev", "Squeeze Vertical", "Motion"),
    ("zoomin", "Zoom In", "Motion"),
    ("wipeleft", "Wipe Left", "Wipe"),
    ("wiperight", "Wipe Right", "Wipe"),
    ("wipeup", "Wipe Up", "Wipe"),
    ("wipedown", "Wipe Down", "Wipe"),
    ("smoothleft", "Soft Wipe Left", "Wipe"),
    ("smoothright", "Soft Wipe Right", "Wipe"),
    ("smoothup", "Soft Wipe Up", "Wipe"),
    ("smoothdown", "Soft Wipe Down", "Wipe"),
    ("wipetl", "Corner Wipe ↖", "Wipe"),
    ("wipetr", "Corner Wipe ↗", "Wipe"),
    ("wipebl", "Corner Wipe ↙", "Wipe"),
    ("wipebr", "Corner Wipe ↘", "Wipe"),
    ("diagtl", "Diagonal ↖", "Wipe"),
    ("diagtr", "Diagonal ↗", "Wipe"),
    ("diagbl", "Diagonal ↙", "Wipe"),
    ("diagbr", "Diagonal ↘", "Wipe"),
    ("radial", "Clock Wipe", "Wipe"),
    ("hlslice", "Slices Left", "Wipe"),
    ("hrslice", "Slices Right", "Wipe"),
    ("vuslice", "Slices Up", "Wipe"),
    ("vdslice", "Slices Down", "Wipe"),
    ("hlwind", "Wind Left", "Wipe"),
    ("hrwind", "Wind Right", "Wipe"),
    ("vuwind", "Wind Up", "Wipe"),
    ("vdwind", "Wind Down", "Wipe"),
];

pub fn transition_label(kind: &str) -> &'static str {
    TRANSITIONS.iter().find(|t| t.0 == kind).map(|t| t.1).unwrap_or("Transition")
}

impl Clip {
    pub fn new(id: u64, media: u64, start: f64, src_out: f64) -> Self {
        Self {
            id,
            media,
            start,
            src_in: 0.0,
            src_out,
            speed: 1.0,
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            x: 0.5,
            y: 0.5,
            scale: 1.0,
            link: None,
            transition: None,
            out: None,
        }
    }

    /// Length on the timeline.
    pub fn duration(&self) -> f64 {
        (self.src_out - self.src_in) / self.speed
    }


    pub fn end(&self) -> f64 {
        self.start + self.duration()
    }

    pub fn has_color_filter(&self) -> bool {
        self.brightness != 0.0 || self.contrast != 1.0 || self.saturation != 1.0
    }

    /// Size (w, h, both even) and top-left (x, y) in pixels inside a fw x fh frame.
    pub fn place(&self, m: &MediaItem, fw: u32, fh: u32) -> (u32, u32, i32, i32) {
        let ar = if m.width > 0 && m.height > 0 { m.width as f32 / m.height as f32 } else { 16.0 / 9.0 };
        let (fitw, fith) = fit(ar, fw as f32, fh as f32);
        let w = ((fitw * self.scale).round() as u32).max(2) & !1;
        let h = ((fith * self.scale).round() as u32).max(2) & !1;
        let x = (self.x * fw as f32 - w as f32 / 2.0).round() as i32;
        let y = (self.y * fh as f32 - h as f32 / 2.0).round() as i32;
        (w, h, x, y)
    }
}

/// Largest w x h of aspect `ar` inside fw x fh.
pub fn fit(ar: f32, fw: f32, fh: f32) -> (f32, f32) {
    if ar > fw / fh {
        (fw, fw / ar)
    } else {
        (fh * ar, fh)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Track {
    pub id: u64,
    pub kind: TrackKind,
    /// Locked tracks are not moved, trimmed, split or deleted.
    #[serde(default)]
    pub locked: bool,
    /// Hidden (video) or muted (audio).
    #[serde(default)]
    pub off: bool,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn new(id: u64, kind: TrackKind) -> Self {
        Self { id, kind, locked: false, off: false, clips: vec![] }
    }

    /// True when nothing on this track overlaps `start..end`, ignoring clip `skip`.
    pub fn free(&self, start: f64, end: f64, skip: Option<u64>) -> bool {
        self.clips
            .iter()
            .filter(|c| Some(c.id) != skip)
            .all(|c| c.end() <= start + 1e-6 || c.start >= end - 1e-6)
    }

    pub fn end(&self) -> f64 {
        self.clips.iter().map(|c| c.end()).fold(0.0, f64::max)
    }

    /// The clip showing at `t`, the later one if two overlap.
    pub fn clip_at(&self, t: f64) -> Option<&Clip> {
        self.clips.iter().rev().find(|c| t >= c.start && t < c.end())
    }

    /// The clip that ends where clip `c` starts (within a frame), if any.
    pub fn clip_before(&self, c: &Clip) -> Option<&Clip> {
        self.clips.iter().find(|x| x.id != c.id && x.start < c.start && (x.end() - c.start).abs() < 1.0 / FPS)
    }

    /// The clip that starts where clip `c` ends (within a frame), if any.
    pub fn clip_after(&self, c: &Clip) -> Option<&Clip> {
        self.clips.iter().find(|x| x.id != c.id && x.start > c.start && (x.start - c.end()).abs() < 1.0 / FPS)
    }

    /// Seconds of clip `c`'s transition before and after its start, each kept
    /// inside the clip it covers, or in the empty space before `c` when no
    /// clip touches it (there it plays over the tracks below). (0, 0) without one.
    pub fn transition_span(&self, c: &Clip) -> (f64, f64) {
        let Some(t) = &c.transition else { return (0.0, 0.0) };
        let d = t.duration.max(0.0);
        let room = match self.clip_before(c) {
            Some(a) => a.duration(),
            None => c.start - self.clips.iter().filter(|x| x.id != c.id && x.end() <= c.start + 1e-9).map(|x| x.end()).fold(0.0, f64::max),
        };
        let share = t.align.before();
        let before = (d * share).min(room);
        // Against another clip each side keeps its share; over empty space
        // what does not fit before goes after.
        let after = if self.clip_before(c).is_some() { d - d * share } else { d - before };
        (before, after.min(c.duration()))
    }

    /// Part of clip `c` (offsets from its start) shown on its own, outside
    /// the transitions into it and out of it.
    pub fn solo_part(&self, c: &Clip) -> (f64, f64) {
        let from = self.transition_span(c).1;
        let cut = self.clip_after(c).map(|n| self.transition_span(n).0).unwrap_or(self.out_span(c).0);
        (from, c.duration() - cut)
    }

    /// Seconds of clip `c`'s way out before and after its end: the part
    /// before stays inside `c`, the part after in the empty space behind it.
    /// (0, 0) without one or when a clip follows it.
    pub fn out_span(&self, c: &Clip) -> (f64, f64) {
        let Some(t) = &c.out else { return (0.0, 0.0) };
        if self.clip_after(c).is_some() {
            return (0.0, 0.0);
        }
        let d = t.duration.max(0.0);
        let share = t.align.before();
        let inside = (c.duration() - self.transition_span(c).1).max(0.0);
        let behind = self
            .clips
            .iter()
            .filter(|x| x.id != c.id && x.start >= c.end() - 1e-9)
            .map(|x| x.start - self.transition_span(x).0)
            .fold(f64::INFINITY, f64::min)
            - c.end();
        let after = (d - d * share).min(behind.max(0.0));
        ((d - after).min(inside), after)
    }

    /// The clip whose way out is playing at `t`.
    pub fn out_at(&self, t: f64) -> Option<&Clip> {
        self.clips.iter().find(|c| {
            let (b, a) = self.out_span(c);
            a + b > 0.0 && t >= c.end() - b && t < c.end() + a
        })
    }

    /// The clip whose transition is playing at `t`.
    pub fn transition_at(&self, t: f64) -> Option<&Clip> {
        self.clips.iter().find(|c| {
            let (b, a) = self.transition_span(c);
            a + b > 0.0 && t >= c.start - b && t < c.start + a
        })
    }
}

/// Old project files: one sequential video track, overlays and audio clips.
pub mod legacy {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    pub struct VideoClip {
        pub id: u64,
        pub media: u64,
        pub src_in: f64,
        pub src_out: f64,
        pub speed: f64,
        pub volume: f32,
        pub fade_in: f64,
        pub fade_out: f64,
        pub brightness: f32,
        pub contrast: f32,
        pub saturation: f32,
    }

    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    pub struct AudioClip {
        pub id: u64,
        pub media: u64,
        pub start: f64,
        pub src_in: f64,
        pub src_out: f64,
        pub volume: f32,
        pub fade_in: f64,
        pub fade_out: f64,
    }

    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    pub struct OverlayClip {
        pub id: u64,
        pub media: u64,
        pub start: f64,
        pub src_in: f64,
        pub src_out: f64,
        pub volume: f32,
        pub x: f32,
        pub y: f32,
        /// Width as a fraction of the frame width.
        pub scale: f32,
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TextItem {
    pub id: u64,
    pub text: String,
    pub start: f64,
    pub duration: f64,
    /// Font size in pixels at 1080p short side.
    pub size: f32,
    pub color: [u8; 3],
    pub background: bool,
    /// Center position, 0..1 of the frame.
    pub x: f32,
    pub y: f32,
}

impl TextItem {
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }
    pub fn visible_at(&self, t: f64) -> bool {
        t >= self.start && t < self.end()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Aspect {
    Wide,
    Vertical,
    Square,
    Classic,
    /// Same shape as a video (e.g. a 3440x1440 screen), so it fills the frame.
    Source(u32, u32),
}

impl Aspect {
    pub const ALL: [Aspect; 4] = [Aspect::Wide, Aspect::Vertical, Aspect::Square, Aspect::Classic];

    /// Matches a w x h video.
    pub fn of(w: u32, h: u32) -> Aspect {
        let r = w as f32 / h.max(1) as f32;
        Aspect::ALL
            .into_iter()
            .find(|a| (a.ratio() - r).abs() < 0.01)
            .unwrap_or(Aspect::Source(w, h))
    }

    pub fn label(self) -> String {
        match self {
            Aspect::Wide => "16:9".into(),
            Aspect::Vertical => "9:16".into(),
            Aspect::Square => "1:1".into(),
            Aspect::Classic => "4:3".into(),
            Aspect::Source(w, h) => format!("{w}x{h}"),
        }
    }

    pub fn ratio(self) -> f32 {
        match self {
            Aspect::Wide => 16.0 / 9.0,
            Aspect::Vertical => 9.0 / 16.0,
            Aspect::Square => 1.0,
            Aspect::Classic => 4.0 / 3.0,
            Aspect::Source(w, h) => w.max(1) as f32 / h.max(1) as f32,
        }
    }

    /// Frame size where the short side is `short` pixels. Both sides even.
    pub fn size(self, short: u32) -> (u32, u32) {
        let r = self.ratio();
        let (w, h) = if r >= 1.0 {
            ((short as f32 * r).round() as u32, short)
        } else {
            (short, (short as f32 / r).round() as u32)
        };
        (w & !1, h & !1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum RecKind {
    #[default]
    Screen,
    Window,
    Camera,
}

/// What a project records, saved with it so the next take uses the same setup.
/// Devices are kept by name: ids change between runs, names do not.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecSetup {
    pub kind: RecKind,
    /// Display index, 0 is the main one.
    pub display: usize,
    /// Window label "App - Title"; matched by app name if the title changed.
    pub window: String,
    pub camera: Option<String>,
    pub mic: Option<String>,
    pub system_audio: bool,
    pub cursor: bool,
    /// Camera overlay position (center, 0..1) and width (fraction of frame width).
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_scale: f32,
}

impl Default for RecSetup {
    fn default() -> Self {
        Self {
            kind: RecKind::Screen,
            display: 0,
            window: String::new(),
            camera: None,
            mic: None,
            system_audio: false,
            cursor: true,
            cam_x: 0.84,
            cam_y: 0.78,
            cam_scale: 0.26,
        }
    }
}

/// One spoken word, times in seconds on the timeline.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Word {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// A caption always starts here (manual captions, SRT cues).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub brk: bool,
}

/// Look of the captions. Colors are RGBA, alpha 0 hides that part.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionStyle {
    /// Words on screen at once.
    pub words: usize,
    /// Color the word being spoken.
    pub highlight: bool,
    /// Font size in px for a 1080 px short side.
    pub size: f32,
    /// Vertical center, 0..1 of the frame.
    pub y: f32,
    pub color: [u8; 4],
    pub active: [u8; 4],
    pub outline: [u8; 4],
    /// Outline width relative to font size.
    pub outline_w: f32,
    pub background: [u8; 4],
    pub uppercase: bool,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            words: 6,
            highlight: true,
            size: 64.0,
            y: 0.82,
            color: [255, 255, 255, 255],
            active: [255, 214, 0, 255],
            outline: [0, 0, 0, 255],
            outline_w: 0.08,
            background: [0, 0, 0, 0],
            uppercase: false,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub media: Vec<MediaItem>,
    /// Video tracks bottom layer first, and audio tracks, in display order per kind.
    #[serde(default)]
    pub tracks: Vec<Track>,
    pub texts: Vec<TextItem>,
    /// The Text track shows even when empty (added from + Track).
    #[serde(default)]
    pub text_track: bool,
    /// The Captions track shows even when empty.
    #[serde(default)]
    pub caption_track: bool,
    #[serde(default)]
    pub texts_locked: bool,
    #[serde(default)]
    pub texts_hidden: bool,
    pub aspect: Aspect,
    pub next_id: u64,
    #[serde(default)]
    pub rec: RecSetup,
    /// Spoken words on timeline time, from speech recognition, editable.
    #[serde(default)]
    pub captions: Vec<Word>,
    #[serde(default)]
    pub caption_style: CaptionStyle,
    #[serde(default)]
    pub captions_locked: bool,
    #[serde(default)]
    pub captions_hidden: bool,
    #[serde(default, skip_serializing)]
    video: Vec<legacy::VideoClip>,
    #[serde(default, skip_serializing)]
    audio: Vec<legacy::AudioClip>,
    #[serde(default, skip_serializing)]
    overlays: Vec<legacy::OverlayClip>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            media: vec![],
            tracks: vec![],
            texts: vec![],
            text_track: false,
            caption_track: false,
            texts_locked: false,
            texts_hidden: false,
            aspect: Aspect::Wide,
            next_id: 1,
            rec: RecSetup::default(),
            captions: vec![],
            caption_style: CaptionStyle::default(),
            captions_locked: false,
            captions_hidden: false,
            video: vec![],
            audio: vec![],
            overlays: vec![],
        }
    }
}

impl Project {
    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn media(&self, id: u64) -> Option<&MediaItem> {
        self.media.iter().find(|m| m.id == id)
    }

    pub fn duration(&self) -> f64 {
        let c = self.tracks.iter().map(|t| t.end()).fold(0.0, f64::max);
        let t = self.texts.iter().map(|c| c.end()).fold(0.0, f64::max);
        let w = self.captions.last().map(|w| w.end).unwrap_or(0.0);
        c.max(t).max(w)
    }

    pub fn shows_texts(&self) -> bool {
        self.text_track || !self.texts.is_empty()
    }

    pub fn shows_captions(&self) -> bool {
        self.caption_track || !self.captions.is_empty()
    }

    pub fn has_clips(&self) -> bool {
        self.tracks.iter().any(|t| !t.clips.is_empty())
    }

    pub fn clip(&self, id: u64) -> Option<&Clip> {
        self.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id)
    }

    pub fn clip_mut(&mut self, id: u64) -> Option<&mut Clip> {
        self.tracks.iter_mut().flat_map(|t| &mut t.clips).find(|c| c.id == id)
    }

    /// Index of the track holding clip `id`.
    pub fn track_of(&self, id: u64) -> Option<usize> {
        self.tracks.iter().position(|t| t.clips.iter().any(|c| c.id == id))
    }

    /// Clip `id` and the clips linked to it.
    pub fn linked(&self, id: u64) -> Vec<u64> {
        let Some(c) = self.clip(id) else { return vec![] };
        match c.link {
            None => vec![id],
            Some(l) => self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.link == Some(l)).map(|c| c.id).collect(),
        }
    }

    /// Index of a new track of `kind`, added on top of the others of that kind.
    pub fn add_track(&mut self, kind: TrackKind) -> usize {
        let id = self.new_id();
        let at = self.tracks.iter().rposition(|t| t.kind == kind).map(|i| i + 1).unwrap_or(self.tracks.len());
        self.tracks.insert(at, Track::new(id, kind));
        at
    }

    /// First unlocked track of `kind` with room for `start..end`, at or above
    /// track `from`; a new one when none has room.
    pub fn free_track(&mut self, kind: TrackKind, from: usize, start: f64, end: f64) -> usize {
        let found = self
            .tracks
            .iter()
            .enumerate()
            .skip(from)
            .find(|(_, t)| t.kind == kind && !t.locked && t.free(start, end, None))
            .map(|(i, _)| i);
        found.unwrap_or_else(|| self.add_track(kind))
    }

    /// Moves track `from` to where track `to` is, shifting the ones between.
    pub fn move_track(&mut self, from: usize, to: usize) {
        if from == to || from >= self.tracks.len() || to >= self.tracks.len() {
            return;
        }
        let t = self.tracks.remove(from);
        self.tracks.insert(to, t);
    }

    /// The next track of the same kind one step up (`up`) or down on the
    /// timeline. Video tracks show top layer first, audio tracks in order.
    pub fn track_neighbor(&self, i: usize, up: bool) -> Option<usize> {
        let kind = self.tracks[i].kind;
        let higher_index = (kind == TrackKind::Video) == up;
        if higher_index {
            (i + 1..self.tracks.len()).find(|&j| self.tracks[j].kind == kind)
        } else {
            (0..i).rev().find(|&j| self.tracks[j].kind == kind)
        }
    }

    /// Short track label like V1 or A2.
    pub fn track_label(&self, i: usize) -> String {
        let t = &self.tracks[i];
        let n = self.tracks[..=i].iter().filter(|x| x.kind == t.kind).count();
        match t.kind {
            TrackKind::Video => format!("V{n}"),
            TrackKind::Audio => format!("A{n}"),
        }
    }

    /// First video on the timeline, the one the format follows.
    pub fn first_video(&self) -> Option<&MediaItem> {
        self.tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video)
            .flat_map(|t| &t.clips)
            .filter_map(|c| self.media(c.media))
            .find(|m| m.kind == MediaKind::Video && m.width > 0 && m.height > 0)
    }

    /// Puts media one after another: pictures at the end of the first video
    /// track, sound files from the start on a track of their own (music under
    /// the videos). Returns the clip ids.
    pub fn append_media(&mut self, ids: &[u64]) -> Vec<u64> {
        let mut out = vec![];
        let mut music: Option<usize> = None;
        for &id in ids {
            let Some(audio) = self.media(id).map(|m| m.kind == MediaKind::Audio) else { continue };
            let (start, ti) = if audio {
                (music.map(|i| self.tracks[i].end()).unwrap_or(0.0), music)
            } else {
                let ti = self.tracks.iter().position(|t| t.kind == TrackKind::Video);
                (ti.map(|i| self.tracks[i].end()).unwrap_or(0.0), ti)
            };
            let Some(c) = self.place_media(id, start, ti) else { continue };
            if audio {
                music = self.track_of(c);
            }
            out.push(c);
        }
        out
    }

    /// Puts media on the timeline at `start`, on track `ti` when it has room,
    /// else on the next free track of that kind. A video with sound gets its
    /// sound linked on an audio track. Returns the clip id.
    pub fn place_media(&mut self, media_id: u64, start: f64, ti: Option<usize>) -> Option<u64> {
        let m = self.media(media_id).cloned()?;
        // The first video sets the format, so a wide screen gets no black bars.
        if self.first_video().is_none() && m.kind == MediaKind::Video && m.width > 0 && m.height > 0 {
            self.aspect = Aspect::of(m.width, m.height);
        }
        let kind = if m.kind == MediaKind::Audio { TrackKind::Audio } else { TrackKind::Video };
        let p = self;
        let ti = ti.filter(|&i| p.tracks.get(i).map(|t| t.kind == kind).unwrap_or(false));
        let from = ti.or_else(|| p.tracks.iter().position(|t| t.kind == kind)).unwrap_or(0);
        let id = p.new_id();
        let clip = Clip::new(id, m.id, start.max(0.0), m.duration);
        let end = clip.end();
        let k = p.free_track(kind, from, clip.start, end);
        // Which video track it went to, to put its sound on the matching audio track.
        let nth = p.tracks[..k].iter().filter(|t| t.kind == kind).count();
        p.tracks[k].clips.push(clip);
        if kind == TrackKind::Video && m.has_audio {
            let link = p.new_id();
            let aid = p.new_id();
            let from = p.tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Audio).nth(nth).map(|(i, _)| i);
            let from = from.or_else(|| p.tracks.iter().position(|t| t.kind == TrackKind::Audio)).unwrap_or(p.tracks.len());
            let mut a = p.tracks[k].clips.last().unwrap().clone();
            a.id = aid;
            a.link = Some(link);
            let at = p.free_track(TrackKind::Audio, from, a.start, end);
            p.tracks[at].clips.push(a);
            if let Some(c) = p.clip_mut(id) {
                c.link = Some(link);
            }
        }
        Some(id)
    }

    /// True when clip `id` sits on a locked track, or does not exist.
    pub fn clip_locked(&self, id: u64) -> bool {
        self.track_of(id).map(|i| self.tracks[i].locked).unwrap_or(true)
    }

    /// Clip `id` and its linked clips, each with the id of its track, to paste later.
    pub fn copy_clip(&self, id: u64) -> Vec<(u64, Clip)> {
        self.linked(id)
            .into_iter()
            .filter_map(|c| Some((self.tracks[self.track_of(c)?].id, self.clip(c)?.clone())))
            .collect()
    }

    /// Puts copies of `clips` on the timeline, the earliest at `t` and the rest
    /// as far from it as they were. Each goes on its own track when there is
    /// room, else on the next one of its kind with room, else on a new track.
    /// Copies stay linked to each other. Returns the new ids, in order.
    pub fn paste_clips(&mut self, clips: &[(u64, Clip)], t: f64) -> Vec<u64> {
        let clips: Vec<(u64, Clip)> = clips.iter().filter(|(_, c)| self.media(c.media).is_some()).cloned().collect();
        let Some(s0) = clips.iter().map(|(_, c)| c.start).reduce(f64::min) else { return vec![] };
        let link = clips.iter().any(|(_, c)| c.link.is_some()).then(|| self.new_id());
        let mut ids = vec![];
        for (tid, mut c) in clips {
            c.id = self.new_id();
            c.start = c.start - s0 + t.max(0.0);
            c.link = c.link.and(link);
            let from = self.tracks.iter().position(|x| x.id == tid);
            let kind = match from {
                Some(i) => self.tracks[i].kind,
                None if self.media(c.media).is_some_and(|m| m.kind == MediaKind::Audio) => TrackKind::Audio,
                None => TrackKind::Video,
            };
            let ti = self.free_track(kind, from.unwrap_or(0), c.start, c.end());
            ids.push(c.id);
            let track = &mut self.tracks[ti];
            track.clips.push(c);
            track.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        }
        ids
    }

    /// Clips on one track never cover each other. After `ids` (clips with their
    /// linked clips) were moved: where the earliest lands inside another clip,
    /// they go before it (its first half) or after it (its second half), and
    /// the clips behind move back to make room.
    pub fn fit_clips(&mut self, ids: &[u64]) {
        let ids: Vec<u64> = ids.iter().copied().filter(|&i| !self.clip_locked(i)).collect();
        // The earliest, a picture before its sound.
        let key = |p: &Self, i: u64| {
            let video = p.track_of(i).map(|t| p.tracks[t].kind == TrackKind::Video).unwrap_or(false);
            (p.clip(i).map(|c| c.start).unwrap_or(f64::MAX), !video)
        };
        let Some(first) = ids.iter().copied().min_by(|&a, &b| {
            let (ka, kb) = (key(self, a), key(self, b));
            ka.0.total_cmp(&kb.0).then(ka.1.cmp(&kb.1))
        }) else {
            return;
        };
        let (Some(ti), Some(c)) = (self.track_of(first), self.clip(first).cloned()) else { return };
        let inside = self.tracks[ti]
            .clips
            .iter()
            .find(|x| !ids.contains(&x.id) && x.start <= c.start + 1e-6 && c.start < x.end() - 1e-6);
        if let Some(x) = inside {
            let to = if c.start < (x.start + x.end()) / 2.0 { x.start } else { x.end() };
            let d = to - c.start;
            for &i in &ids {
                if let Some(c) = self.clip_mut(i) {
                    c.start += d;
                }
            }
        }
        let mut order = ids.clone();
        order.sort_by(|&a, &b| key(self, a).0.total_cmp(&key(self, b).0));
        for i in order {
            self.push_behind(i, 0);
        }
    }

    /// Moves the clips that start at or after clip `id` on its track back just
    /// enough not to be covered, taking their linked clips along.
    pub fn push_behind(&mut self, id: u64, depth: usize) {
        let Some(ti) = self.track_of(id) else { return };
        if depth > 32 || self.tracks[ti].locked {
            return;
        }
        let me = self.clip(id).unwrap().clone();
        let mut order: Vec<(f64, u64)> =
            self.tracks[ti].clips.iter().filter(|c| c.id != id && c.start >= me.start - 1e-6).map(|c| (c.start, c.id)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut end = me.end();
        let mut moved = vec![];
        for (_, cid) in order {
            let c = self.clip_mut(cid).unwrap();
            if c.start < end - 1e-6 {
                let d = end - c.start;
                c.start += d;
                moved.push((cid, d));
            }
            end = end.max(c.end());
        }
        // Their linked clips follow, all of them first, then make room on their tracks.
        let mut follow = vec![];
        for (cid, d) in moved {
            for l in self.linked(cid) {
                if l != cid && !self.clip_locked(l) && self.track_of(l) != Some(ti) {
                    self.clip_mut(l).unwrap().start += d;
                    follow.push(l);
                }
            }
        }
        for l in follow {
            self.push_behind(l, depth + 1);
        }
    }

    /// Where a clip on track `ti` may start at the earliest, so it does not
    /// cover the clip before `id`.
    pub fn earliest_start(&self, ti: usize, id: u64, start: f64) -> f64 {
        self.tracks[ti].clips.iter().filter(|c| c.id != id && c.end() <= start + 1e-6).map(|c| c.end()).fold(0.0, f64::max)
    }

    /// Moves `ids` (with their linked clips) so the earliest starts at `t`,
    /// then fits them in.
    pub fn move_clips_to(&mut self, ids: &[u64], t: f64) {
        let mut all: Vec<u64> = vec![];
        for &i in ids {
            for l in self.linked(i) {
                if !all.contains(&l) && !self.clip_locked(l) {
                    all.push(l);
                }
            }
        }
        let Some(s0) = all.iter().filter_map(|&i| self.clip(i)).map(|c| c.start).reduce(f64::min) else { return };
        let d = t.max(0.0) - s0;
        for &i in &all {
            self.clip_mut(i).unwrap().start += d;
        }
        self.fit_clips(&all);
    }

    /// Deletes clip `id` with its linked clips, except those on locked tracks.
    pub fn delete_clip(&mut self, id: u64) {
        let ids: Vec<u64> = self.linked(id).into_iter().filter(|&c| !self.clip_locked(c)).collect();
        for t in &mut self.tracks {
            t.clips.retain(|c| !ids.contains(&c.id));
        }
    }

    /// Cuts clip `id` at `t`. The right half gets `link` as its link. Returns the new clip id.
    pub fn split_clip(&mut self, id: u64, t: f64, link: Option<u64>) -> Option<u64> {
        let ti = self.track_of(id)?;
        let i = self.tracks[ti].clips.iter().position(|c| c.id == id)?;
        let c = self.tracks[ti].clips[i].clone();
        if t <= c.start + 0.05 || t >= c.end() - 0.05 {
            return None;
        }
        let sp = c.src_in + (t - c.start) * c.speed;
        let mut b = c.clone();
        b.id = self.new_id();
        b.src_in = sp;
        b.start = t;
        b.fade_in = 0.0;
        b.transition = None;
        b.link = link;
        let a = &mut self.tracks[ti].clips[i];
        a.src_out = sp;
        a.fade_out = 0.0;
        a.out = None;
        let id = b.id;
        self.tracks[ti].clips.insert(i + 1, b);
        Some(id)
    }

    /// Cuts clip `id` and its linked clips at `t`, skipping locked tracks.
    pub fn split_linked(&mut self, id: u64, t: f64) {
        let link = self.clip(id).and_then(|c| c.link).map(|_| self.new_id());
        for c in self.linked(id) {
            if !self.clip_locked(c) {
                self.split_clip(c, t, link);
            }
        }
    }

    /// Puts a copy of text `c` at `t` on the Text track. None when it is locked.
    pub fn paste_text(&mut self, c: &TextItem, t: f64) -> Option<u64> {
        if self.texts_locked {
            return None;
        }
        let mut b = c.clone();
        b.id = self.new_id();
        b.start = t.max(0.0);
        self.text_track = true;
        self.texts.push(b);
        Some(self.texts.last()?.id)
    }

    pub fn split_text(&mut self, i: usize, t: f64) {
        let c = self.texts[i].clone();
        if t <= c.start + 0.05 || t >= c.end() - 0.05 {
            return;
        }
        let mut b = c.clone();
        b.id = self.new_id();
        b.start = t;
        b.duration = c.end() - t;
        self.texts[i].duration = t - c.start;
        self.texts.insert(i + 1, b);
    }

    /// Starts a new caption at the first word from `t`, if that is inside one.
    pub fn split_captions(&mut self, t: f64) {
        let w = &mut self.captions;
        if let Some(i) = w.iter().position(|w| w.start >= t - 1e-6) {
            if i > 0 {
                w[i].brk = true;
            }
        }
    }

    /// Cuts everything under `t` on unlocked tracks: clips, texts, captions.
    pub fn split_all(&mut self, t: f64) {
        let ids: Vec<(u64, Option<u64>)> = self
            .tracks
            .iter()
            .filter(|tr| !tr.locked)
            .flat_map(|tr| &tr.clips)
            .filter(|c| t > c.start && t < c.end())
            .map(|c| (c.id, c.link))
            .collect();
        // Halves on the right keep being linked to each other.
        let mut links: std::collections::HashMap<u64, u64> = Default::default();
        for (id, link) in ids {
            let new = link.map(|l| *links.entry(l).or_insert_with(|| self.new_id()));
            self.split_clip(id, t, new);
        }
        if !self.texts_locked {
            for i in (0..self.texts.len()).rev() {
                self.split_text(i, t);
            }
        }
        if !self.captions_locked {
            self.split_captions(t);
        }
    }

    /// Drop clips whose media is gone.
    pub fn remove_media(&mut self, id: u64) {
        self.media.retain(|m| m.id != id);
        for t in &mut self.tracks {
            t.clips.retain(|c| c.media != id);
        }
    }

    /// Moves an old project (main track, overlays, audio clips) onto tracks.
    pub fn migrate(&mut self) {
        if !self.tracks.is_empty() || (self.video.is_empty() && self.overlays.is_empty() && self.audio.is_empty()) {
            return;
        }
        let ratio = self.aspect.ratio();
        let video = std::mem::take(&mut self.video);
        let overlays = std::mem::take(&mut self.overlays);
        let audio = std::mem::take(&mut self.audio);
        let mut v1 = Track::new(self.new_id(), TrackKind::Video);
        let mut a1 = Track::new(self.new_id(), TrackKind::Audio);
        let mut v2 = Track::new(self.new_id(), TrackKind::Video);
        let mut a2 = Track::new(self.new_id(), TrackKind::Audio);
        let mut a3 = Track::new(self.new_id(), TrackKind::Audio);
        let mut t = 0.0;
        for c in video {
            let has_audio = self.media(c.media).map(|m| m.has_audio).unwrap_or(false);
            let mut n = Clip::new(c.id, c.media, t, c.src_out);
            n.src_in = c.src_in;
            n.speed = c.speed;
            n.fade_in = c.fade_in;
            n.fade_out = c.fade_out;
            n.brightness = c.brightness;
            n.contrast = c.contrast;
            n.saturation = c.saturation;
            t += n.duration();
            if has_audio {
                let link = self.new_id();
                n.link = Some(link);
                let mut a = n.clone();
                a.id = self.new_id();
                a.volume = c.volume;
                a1.clips.push(a);
            }
            v1.clips.push(n);
        }
        for c in overlays {
            let Some(m) = self.media(c.media).cloned() else { continue };
            let ar = if m.width > 0 && m.height > 0 { m.width as f32 / m.height as f32 } else { 16.0 / 9.0 };
            let (fitw, _) = fit(ar, ratio, 1.0);
            let mut n = Clip::new(c.id, c.media, c.start, c.src_out);
            n.src_in = c.src_in;
            n.x = c.x;
            n.y = c.y;
            n.scale = c.scale * ratio / fitw;
            if m.has_audio && c.volume > 0.0 {
                let link = self.new_id();
                n.link = Some(link);
                let mut a = n.clone();
                a.id = self.new_id();
                a.volume = c.volume;
                a2.clips.push(a);
            }
            v2.clips.push(n);
        }
        for c in audio {
            let mut n = Clip::new(c.id, c.media, c.start, c.src_out);
            n.src_in = c.src_in;
            n.volume = c.volume;
            n.fade_in = c.fade_in;
            n.fade_out = c.fade_out;
            a3.clips.push(n);
        }
        self.tracks = vec![v1];
        if !v2.clips.is_empty() {
            self.tracks.push(v2);
        }
        for a in [a1, a2, a3] {
            if !a.clips.is_empty() {
                self.tracks.push(a);
            }
        }
    }
}
