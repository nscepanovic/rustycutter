//! Renders a text item to an RGBA image for export (our ffmpeg has no drawtext).

use crate::model::TextItem;
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use std::sync::OnceLock;

pub const FONT_PATH: &str = "/System/Library/Fonts/Supplemental/Arial Bold.ttf";

pub fn font_bytes() -> Option<Vec<u8>> {
    std::fs::read(FONT_PATH).ok()
}

pub(crate) fn font() -> Option<&'static FontVec> {
    static FONT: OnceLock<Option<FontVec>> = OnceLock::new();
    FONT.get_or_init(|| font_bytes().and_then(|b| FontVec::try_from_vec(b).ok()))
        .as_ref()
}

/// Padding around the text, relative to font size. Shared with the preview.
pub const PAD: f32 = 0.3;
pub const BG_ALPHA: u8 = 150;

/// Returns (width, height, rgba) for the text at `short` px short side.
pub fn render(t: &TextItem, short: u32) -> Option<(u32, u32, Vec<u8>)> {
    let font = font()?;
    let px = (t.size * short as f32 / 1080.0).max(4.0);
    let sf = font.as_scaled(PxScale::from(px));
    let lines: Vec<&str> = t.text.lines().collect();
    let lines = if lines.is_empty() { vec![""] } else { lines };
    let line_h = sf.height() + sf.line_gap();

    let line_width = |line: &str| -> f32 {
        let mut x = 0.0;
        let mut prev = None;
        for c in line.chars() {
            let id = font.glyph_id(c);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            x += sf.h_advance(id);
            prev = Some(id);
        }
        x
    };
    let widths: Vec<f32> = lines.iter().map(|l| line_width(l)).collect();
    let text_w = widths.iter().cloned().fold(1.0, f32::max);
    let pad = px * PAD;
    let w = (text_w + 2.0 * pad).ceil() as u32;
    let h = (line_h * lines.len() as f32 + 2.0 * pad).ceil() as u32;
    let mut img = vec![0u8; (w * h * 4) as usize];
    if t.background {
        for px in img.chunks_mut(4) {
            px[3] = BG_ALPHA;
        }
    }

    let shadow = (px * 0.05).max(1.0);
    let layers: Vec<([u8; 3], f32, f32)> = if t.background {
        vec![(t.color, 0.0, 0.0)]
    } else {
        vec![([0, 0, 0], shadow, shadow), (t.color, 0.0, 0.0)]
    };

    for (color, dx, dy) in layers {
        for (li, line) in lines.iter().enumerate() {
            let mut x = pad + (text_w - widths[li]) / 2.0 + dx;
            let baseline = pad + li as f32 * line_h + sf.ascent() + dy;
            let mut prev = None;
            for c in line.chars() {
                let id = font.glyph_id(c);
                if let Some(p) = prev {
                    x += sf.kern(p, id);
                }
                let g = id.with_scale_and_position(px, point(x, baseline));
                x += sf.h_advance(id);
                prev = Some(id);
                let Some(o) = font.outline_glyph(g) else { continue };
                let b = o.px_bounds();
                o.draw(|gx, gy, cov| {
                    let px_x = b.min.x as i32 + gx as i32;
                    let px_y = b.min.y as i32 + gy as i32;
                    if px_x < 0 || px_y < 0 || px_x >= w as i32 || px_y >= h as i32 {
                        return;
                    }
                    let i = ((px_y as u32 * w + px_x as u32) * 4) as usize;
                    blend(&mut img[i..i + 4], color, cov.min(1.0));
                });
            }
        }
    }
    Some((w, h, img))
}

/// Source-over blend of a solid color with coverage `a` onto straight-alpha RGBA.
pub(crate) fn blend(dst: &mut [u8], c: [u8; 3], a: f32) {
    let da = dst[3] as f32 / 255.0;
    let oa = a + da * (1.0 - a);
    if oa <= 0.0 {
        return;
    }
    for k in 0..3 {
        let v = (c[k] as f32 * a + dst[k] as f32 * da * (1.0 - a)) / oa;
        dst[k] = v.round() as u8;
    }
    dst[3] = (oa * 255.0).round() as u8;
}
