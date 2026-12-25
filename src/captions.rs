//! Captions: groups words into pages, finds the word being spoken, renders a page
//! to an RGBA image (same renderer for preview and export) and builds the export track.

use crate::graph::{f, CaptionTrack};
use crate::model::{CaptionStyle, Project, Word};
use crate::textimg;
use ab_glyph::{point, Font, FontVec, PxScale, PxScaleFont, ScaleFont};
use std::path::Path;

/// Words shown together, `first..last` into the word list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub start: f64,
    pub end: f64,
    pub first: usize,
    pub last: usize,
}

/// Longest pause inside one page; a longer one starts a new page.
const MAX_PAUSE: f64 = 1.0;
/// How long a page stays after its last word when nothing follows right away.
const HOLD: f64 = 0.6;

pub fn pages(words: &[Word], n: usize) -> Vec<Page> {
    let n = n.max(1);
    let mut out: Vec<Page> = vec![];
    let mut i = 0;
    while i < words.len() {
        let mut j = i + 1;
        while j < words.len() && j - i < n && !words[j].brk && words[j].start - words[j - 1].end < MAX_PAUSE {
            j += 1;
        }
        out.push(Page { start: words[i].start, end: words[j - 1].end, first: i, last: j });
        i = j;
    }
    for k in 0..out.len() {
        let next = out.get(k + 1).map(|p| p.start).unwrap_or(f64::MAX);
        out[k].end = (out[k].end + HOLD).min(next).max(out[k].start + 0.05);
    }
    out
}

/// What is on screen at `t`: the page and, with highlighting on, the spoken word.
pub fn state_at(pages: &[Page], words: &[Word], style: &CaptionStyle, t: f64) -> Option<(Page, Option<usize>)> {
    let p = *pages.iter().find(|p| p.start <= t && t < p.end)?;
    let active = style
        .highlight
        .then(|| (p.first..p.last).rev().find(|&i| words[i].start <= t).unwrap_or(p.first));
    Some((p, active))
}

/// A rendered page and where its top-left corner goes in the frame.
pub struct Img {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

fn word_width(font: &FontVec, sf: &PxScaleFont<&FontVec>, s: &str) -> f32 {
    let mut x = 0.0;
    let mut prev = None;
    for c in s.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = prev {
            x += sf.kern(p, id);
        }
        x += sf.h_advance(id);
        prev = Some(id);
    }
    x
}

/// Rasterizes `s` with its origin at (x, baseline), calling `put(px, py, coverage)`.
fn draw_word(font: &FontVec, sf: &PxScaleFont<&FontVec>, px: f32, s: &str, x: f32, baseline: f32, put: &mut dyn FnMut(i32, i32, f32)) {
    let mut x = x;
    let mut prev = None;
    for c in s.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = prev {
            x += sf.kern(p, id);
        }
        let g = id.with_scale_and_position(px, point(x, baseline));
        x += sf.h_advance(id);
        prev = Some(id);
        let Some(o) = font.outline_glyph(g) else { continue };
        let b = o.px_bounds();
        o.draw(|gx, gy, cov| put(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, cov));
    }
}

fn blend(dst: &mut [u8], c: [u8; 4], cov: f32) {
    let a = cov.min(1.0) * c[3] as f32 / 255.0;
    if a > 0.0 {
        textimg::blend(dst, [c[0], c[1], c[2]], a);
    }
}

/// Renders one page for a `fw` x `fh` frame.
pub fn render(words: &[Word], style: &CaptionStyle, page: Page, active: Option<usize>, fw: u32, fh: u32) -> Option<Img> {
    let font = textimg::font()?;
    let short = fw.min(fh) as f32;
    let px = (style.size * short / 1080.0).max(4.0);
    let sf = font.as_scaled(PxScale::from(px));
    let texts: Vec<(usize, String)> = (page.first..page.last)
        .map(|i| {
            let t = words[i].text.trim();
            (i, if style.uppercase { t.to_uppercase() } else { t.to_string() })
        })
        .filter(|(_, t)| !t.is_empty())
        .collect();
    if texts.is_empty() {
        return None;
    }
    let space = sf.h_advance(font.glyph_id(' '));
    let widths: Vec<f32> = texts.iter().map(|(_, t)| word_width(font, &sf, t)).collect();

    // Greedy line breaks inside 90% of the frame width.
    let max_w = fw as f32 * 0.9;
    let mut lines: Vec<Vec<usize>> = vec![vec![]];
    let mut line_w = 0.0;
    for (k, w) in widths.iter().enumerate() {
        let cur = lines.last_mut().unwrap();
        let add = if cur.is_empty() { *w } else { space + w };
        if !cur.is_empty() && line_w + add > max_w {
            lines.push(vec![k]);
            line_w = *w;
        } else {
            cur.push(k);
            line_w += add;
        }
    }
    let line_ws: Vec<f32> = lines
        .iter()
        .map(|l| l.iter().map(|&k| widths[k]).sum::<f32>() + space * (l.len().saturating_sub(1)) as f32)
        .collect();
    let text_w = line_ws.iter().cloned().fold(1.0, f32::max);
    let line_h = sf.height() + sf.line_gap();

    let r = if style.outline[3] > 0 { (style.outline_w * px).max(0.0) } else { 0.0 };
    let has_bg = style.background[3] > 0;
    let pad = if has_bg { px * 0.35 } else { 0.0 } + r + 2.0;
    let w = (text_w + 2.0 * pad).ceil() as u32;
    let h = (line_h * lines.len() as f32 + 2.0 * pad).ceil() as u32;
    let mut img = vec![0u8; (w * h * 4) as usize];

    if has_bg {
        let rad = px * 0.3;
        for y in 0..h {
            for x in 0..w {
                // Rounded corners: distance to the inner rectangle.
                let dx = (rad - x as f32 - 0.5).max(x as f32 + 0.5 - (w as f32 - rad)).max(0.0);
                let dy = (rad - y as f32 - 0.5).max(y as f32 + 0.5 - (h as f32 - rad)).max(0.0);
                let cov = (rad - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                let i = ((y * w + x) * 4) as usize;
                blend(&mut img[i..i + 4], style.background, cov);
            }
        }
    }

    // Word positions.
    let mut placed: Vec<(usize, f32, f32)> = vec![]; // (text index, x, baseline)
    for (li, l) in lines.iter().enumerate() {
        let mut x = pad + (text_w - line_ws[li]) / 2.0;
        let baseline = pad + li as f32 * line_h + sf.ascent();
        for &k in l {
            placed.push((k, x, baseline));
            x += widths[k] + space;
        }
    }

    let (wi, hi) = (w as i32, h as i32);
    if r > 0.0 {
        // Outline: the text stamped around a circle, kept as one coverage mask.
        let mut mask = vec![0f32; (w * h) as usize];
        let mut offsets = vec![(0.0, 0.0)];
        for ring in [r, r * 0.5] {
            let n = if ring == r { 16 } else { 8 };
            for k in 0..n {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                offsets.push((ring * a.cos(), ring * a.sin()));
            }
        }
        for &(k, x, b) in &placed {
            for &(ox, oy) in &offsets {
                draw_word(font, &sf, px, &texts[k].1, x + ox, b + oy, &mut |gx, gy, cov| {
                    if gx >= 0 && gy >= 0 && gx < wi && gy < hi {
                        let m = &mut mask[(gy * wi + gx) as usize];
                        *m = m.max(cov);
                    }
                });
            }
        }
        for (i, m) in mask.iter().enumerate() {
            if *m > 0.0 {
                blend(&mut img[i * 4..i * 4 + 4], style.outline, *m);
            }
        }
    }

    for &(k, x, b) in &placed {
        let color = if Some(texts[k].0) == active { style.active } else { style.color };
        draw_word(font, &sf, px, &texts[k].1, x, b, &mut |gx, gy, cov| {
            if gx >= 0 && gy >= 0 && gx < wi && gy < hi {
                let i = ((gy * wi + gx) * 4) as usize;
                blend(&mut img[i..i + 4], color, cov);
            }
        });
    }

    let x = (fw as i32 - w as i32) / 2;
    let y = ((style.y * fh as f32 - h as f32 / 2.0).round() as i32).clamp(0, (fh as i32 - h as i32).max(0));
    Some(Img { x, y, w, h, rgba: img })
}

/// Everything shown over time: (start, end, page, active word).
fn schedule(words: &[Word], style: &CaptionStyle) -> Vec<(f64, f64, Page, Option<usize>)> {
    let mut out = vec![];
    for p in pages(words, style.words) {
        if !style.highlight {
            out.push((p.start, p.end, p, None));
            continue;
        }
        for i in p.first..p.last {
            let s = if i == p.first { p.start } else { words[i].start.max(p.start) };
            let e = if i + 1 < p.last { words[i + 1].start } else { p.end };
            if e > s {
                out.push((s, e, p, Some(i)));
            }
        }
    }
    out
}

/// Renders all caption states for export into `dir` as one image sequence
/// (an ffconcat list over a band of the frame), so ffmpeg needs a single input.
pub fn export_track(p: &Project, fw: u32, fh: u32, dir: &Path) -> Result<Option<CaptionTrack>, String> {
    if p.captions.is_empty() || p.captions_hidden {
        return Ok(None);
    }
    let style = &p.caption_style;
    let mut shots = vec![];
    for (s, e, page, active) in schedule(&p.captions, style) {
        if let Some(img) = render(&p.captions, style, page, active, fw, fh) {
            shots.push((s, e, img));
        }
    }
    if shots.is_empty() {
        return Ok(None);
    }
    let top = shots.iter().map(|s| s.2.y).min().unwrap().max(0);
    let bottom = shots.iter().map(|s| s.2.y + s.2.h as i32).max().unwrap().min(fh as i32);
    let band_h = (((bottom - top).max(2) as u32) + 1) & !1;
    let band_w = fw;

    let save = |name: &str, rgba: &[u8]| -> Result<String, String> {
        let path = dir.join(name);
        image::save_buffer(&path, rgba, band_w, band_h, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
        Ok(path.to_string_lossy().replace('\'', "'\\''"))
    };
    let blank = save("cap_blank.png", &vec![0u8; (band_w * band_h * 4) as usize])?;

    let mut list = String::from("ffconcat version 1.0\n");
    let mut t = 0.0;
    let mut last = blank.clone();
    for (k, (s, e, img)) in shots.iter().enumerate() {
        if *s > t + 0.001 {
            list += &format!("file '{blank}'\nduration {}\n", f(s - t));
        }
        let mut band = vec![0u8; (band_w * band_h * 4) as usize];
        let oy = img.y - top;
        for y in 0..img.h as i32 {
            let by = y + oy;
            if by < 0 || by >= band_h as i32 {
                continue;
            }
            for x in 0..img.w as i32 {
                let bx = x + img.x;
                if bx < 0 || bx >= band_w as i32 {
                    continue;
                }
                let si = ((y * img.w as i32 + x) * 4) as usize;
                let di = ((by * band_w as i32 + bx) * 4) as usize;
                band[di..di + 4].copy_from_slice(&img.rgba[si..si + 4]);
            }
        }
        let file = save(&format!("cap{k}.png"), &band)?;
        list += &format!("file '{file}'\nduration {}\n", f(e - s.max(t)));
        t = *e;
        last = file;
    }
    let total = p.duration();
    if total > t + 0.001 {
        list += &format!("file '{blank}'\nduration {}\n", f(total - t));
        last = blank;
    }
    // The concat demuxer drops the last duration unless the last file repeats.
    list += &format!("file '{last}'\n");
    let path = dir.join("captions.ffconcat");
    std::fs::write(&path, list).map_err(|e| e.to_string())?;
    Ok(Some(CaptionTrack { list: path, y: top }))
}

/// Rough text of a page, for the editor.
pub fn page_text(words: &[Word], p: Page) -> String {
    words[p.first..p.last].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ")
}

/// Replaces the words of a page with the edited `text`. Times are kept when the
/// word count is the same, otherwise spread evenly over the page.
pub fn set_page_text(words: &mut Vec<Word>, p: Page, text: &str) {
    let new: Vec<&str> = text.split_whitespace().collect();
    let old = &words[p.first..p.last];
    let repl: Vec<Word> = if new.len() == old.len() {
        old.iter().zip(&new).map(|(w, t)| Word { text: t.to_string(), ..w.clone() }).collect()
    } else {
        let (s, e, brk) = (old[0].start, old[old.len() - 1].end, old[0].brk);
        let step = (e - s) / new.len().max(1) as f64;
        new.iter()
            .enumerate()
            .map(|(i, t)| Word { start: s + step * i as f64, end: s + step * (i + 1) as f64, text: t.to_string(), brk: brk && i == 0 })
            .collect()
    };
    words.splice(p.first..p.last, repl);
}

/// All of `words` moved by `d` seconds, never before 0.
pub fn shift_all(words: &[Word], d: f64) -> Vec<Word> {
    let d = d.max(-words.first().map(|w| w.start).unwrap_or(0.0));
    words.iter().map(|w| Word { start: w.start + d, end: w.end + d, ..w.clone() }).collect()
}

/// Moves a page to `start..end` (first word start to last word end), stretching
/// its words to fit.
pub fn retime_page(words: &mut [Word], p: Page, start: f64, end: f64) {
    let (s0, e0) = (words[p.first].start, words[p.last - 1].end);
    let k = if e0 > s0 { (end - start) / (e0 - s0) } else { 1.0 };
    for w in &mut words[p.first..p.last] {
        w.start = start + (w.start - s0) * k;
        w.end = start + (w.end - s0) * k;
    }
}

/// Adds `text` as new words spread over `start..end`, keeping the list in time
/// order. Returns the index of its first word.
pub fn insert_text(words: &mut Vec<Word>, start: f64, end: f64, text: &str) -> usize {
    let new: Vec<&str> = text.split_whitespace().collect();
    let at = words.iter().position(|w| w.start > start).unwrap_or(words.len());
    let step = (end - start) / new.len().max(1) as f64;
    let ins = new
        .iter()
        .enumerate()
        .map(|(i, t)| Word { start: start + step * i as f64, end: start + step * (i + 1) as f64, text: t.to_string(), brk: i == 0 });
    words.splice(at..at, ins);
    // The caption after it starts on its own too.
    if let Some(w) = words.get_mut(at + new.len()) {
        w.brk = true;
    }
    at
}

/// Reads an .srt file into words, each cue spread evenly over its time and
/// starting its own caption. Also returns the most words in one cue.
pub fn parse_srt(src: &str) -> Result<(Vec<Word>, usize), String> {
    let src = src.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let ts = |s: &str| -> Option<f64> {
        let s = s.trim().replace(',', ".");
        let mut it = s.split(':');
        let (h, m, sec) = (it.next()?.parse::<f64>().ok()?, it.next()?.parse::<f64>().ok()?, it.next()?.parse::<f64>().ok()?);
        Some(h * 3600.0 + m * 60.0 + sec)
    };
    let mut words: Vec<Word> = vec![];
    let mut most = 0;
    for block in src.split("\n\n") {
        let mut lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
        let Some(mut line) = lines.next() else { continue };
        if !line.contains("-->") {
            let Some(l) = lines.next() else { continue };
            line = l;
        }
        let Some((a, b)) = line.split_once("-->") else { continue };
        // Times may be followed by position settings.
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(s), Some(e)) = (ts(a), ts(b)) else { continue };
        let text: String = lines.collect::<Vec<_>>().join(" ");
        let mut clean = String::new();
        let mut tag = false;
        for c in text.chars() {
            match c {
                '<' | '{' => tag = true,
                '>' | '}' => tag = false,
                _ if !tag => clean.push(c),
                _ => {}
            }
        }
        let n = clean.split_whitespace().count();
        if n == 0 || e <= s {
            continue;
        }
        most = most.max(n);
        let step = (e - s) / n as f64;
        words.extend(clean.split_whitespace().enumerate().map(|(i, t)| Word {
            start: s + step * i as f64,
            end: s + step * (i + 1) as f64,
            text: t.to_string(),
            brk: i == 0,
        }));
    }
    if words.is_empty() {
        return Err("No captions found in this file.".into());
    }
    words.sort_by(|a, b| a.start.total_cmp(&b.start));
    Ok((words, most))
}
