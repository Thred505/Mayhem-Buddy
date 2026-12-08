//! A small software rasterizer for egui's output: it applies the font texture, tessellates the
//! frame's shapes, and fills each triangle with its interpolated color and texture, blending in
//! gamma space with premultiplied alpha, as egui's own painters do.

use egui::epaint::{ClippedPrimitive, Primitive, TextureId};
use egui::{Color32, ColorImage, Context, Pos2, RawInput, Rect, Ui, ViewportId, vec2};
use image::RgbaImage;
use std::cell::Cell;
use std::collections::HashMap;

/// Render `draw` as a window `width` points wide, `scale` pixels per point, on `bg` (which may be
/// transparent). The height is the content's own.
pub fn render_window(
    width: f32,
    scale: f32,
    bg: Color32,
    faces: augur_ui::fonts::UiFaces,
    draw: impl FnMut(&mut Ui),
) -> RgbaImage {
    render(width, 1200.0, scale, None, bg, faces, draw)
}

/// Render `draw` on a whole screen `w` × `h` pixels, one pixel per point, on `bg`: the overlay
/// window over a game's client area.
pub fn render_screen(
    w: u32,
    h: u32,
    bg: Color32,
    faces: augur_ui::fonts::UiFaces,
    draw: impl FnMut(&mut Ui),
) -> RgbaImage {
    render(w as f32, h as f32, 1.0, Some(h as f32), bg, faces, draw)
}

/// Render `draw` on a whole screen `w` × `h` pixels at `ppp` pixels per point, on `bg`: the overlay
/// window over a game's client area at a Windows scale of `ppp`.
pub fn render_screen_at(
    w: u32,
    h: u32,
    ppp: f32,
    bg: Color32,
    faces: augur_ui::fonts::UiFaces,
    draw: impl FnMut(&mut Ui),
) -> RgbaImage {
    render(w as f32 / ppp, h as f32 / ppp, ppp, Some(h as f32 / ppp), bg, faces, draw)
}

fn render(
    width: f32,
    tall: f32,
    scale: f32,
    height: Option<f32>,
    bg: Color32,
    faces: augur_ui::fonts::UiFaces,
    mut draw: impl FnMut(&mut Ui),
) -> RgbaImage {
    let ctx = Context::default();
    augur_ui::fonts::install(&ctx, faces);
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, tall))),
        ..Default::default()
    };
    input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
    let mut textures: HashMap<TextureId, ColorImage> = HashMap::new();
    let bottom = Cell::new(0.0f32);
    let mut last = None;
    for _ in 0..3 {
        let mut out = ctx.run_ui(input.clone(), |ui| {
            draw(ui);
            bottom.set(ui.min_rect().max.y);
        });
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                let egui::ImageData::Color(img) = &delta.image;
                match delta.pos {
                    None => {
                        textures.insert(*id, (**img).clone());
                    }
                    Some([x0, y0]) => {
                        let tex = textures
                            .entry(*id)
                            .or_insert_with(|| ColorImage::filled(img.resolution(), Color32::TRANSPARENT));
                        let tw = tex.width();
                        let (iw, ih) = (img.width(), img.height());
                        for y in 0..ih {
                            for x in 0..iw {
                                tex.pixels_mut()[(y0 + y) * tw + x0 + x] = img.pixels()[y * iw + x];
                            }
                        }
                    }
                }
            }
        }
        out.textures_delta.clear();
        last = Some(out);
    }
    let out = last.expect("one pass ran");
    let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
    let height = height.unwrap_or(bottom.get());
    let (w, h) = ((width * scale).round() as u32, (height * scale).ceil().max(1.0) as u32);
    let mut px = vec![bg.to_array().map(f32::from); (w * h) as usize];
    for ClippedPrimitive { clip_rect, primitive } in &prims {
        let Primitive::Mesh(mesh) = primitive else { continue };
        let tex = textures.get(&mesh.texture_id);
        let clip = [
            clip_rect.min.x * scale,
            clip_rect.min.y * scale,
            clip_rect.max.x * scale,
            clip_rect.max.y * scale,
        ];
        for tri in mesh.indices.chunks_exact(3) {
            let v = [
                &mesh.vertices[tri[0] as usize],
                &mesh.vertices[tri[1] as usize],
                &mesh.vertices[tri[2] as usize],
            ];
            fill(&mut px, w, h, clip, scale, v, tex);
        }
    }
    // Premultiplied to straight alpha, as PNG wants.
    let mut img = RgbaImage::new(w, h);
    for (i, p) in px.iter().enumerate() {
        let a = p[3].clamp(0.0, 255.0);
        let straight = |c: f32| if a > 0.0 { (c * 255.0 / a).round().clamp(0.0, 255.0) as u8 } else { 0 };
        img.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&[
            straight(p[0]),
            straight(p[1]),
            straight(p[2]),
            a.round() as u8,
        ]);
    }
    img
}

fn fill(
    px: &mut [[f32; 4]],
    w: u32,
    h: u32,
    clip: [f32; 4],
    scale: f32,
    v: [&egui::epaint::Vertex; 3],
    tex: Option<&ColorImage>,
) {
    let p: Vec<(f32, f32)> = v.iter().map(|v| (v.pos.x * scale, v.pos.y * scale)).collect();
    let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
    if area.abs() < 1e-6 {
        return;
    }
    let x0 = p.iter().map(|q| q.0).fold(f32::MAX, f32::min).max(clip[0]).max(0.0).floor() as i64;
    let x1 = p.iter().map(|q| q.0).fold(f32::MIN, f32::max).min(clip[2]).min(w as f32).ceil() as i64;
    let y0 = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).max(clip[1]).max(0.0).floor() as i64;
    let y1 = p.iter().map(|q| q.1).fold(f32::MIN, f32::max).min(clip[3]).min(h as f32).ceil() as i64;
    for y in y0..y1 {
        for x in x0..x1 {
            // Just off the pixel's center, so a pixel on an edge two triangles share counts once.
            let (cx, cy) = (x as f32 + 0.5 + 1.0 / 4096.0, y as f32 + 0.5 + 1.0 / 8192.0);
            let edge = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0) * (cy - a.1) - (b.1 - a.1) * (cx - a.0);
            let w0 = edge(p[1], p[2]) / area;
            let w1 = edge(p[2], p[0]) / area;
            let w2 = edge(p[0], p[1]) / area;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let mut c = [0f32; 4];
            for (k, vert) in v.iter().enumerate() {
                let wk = [w0, w1, w2][k];
                let col = vert.color.to_array();
                for i in 0..4 {
                    c[i] += wk * col[i] as f32;
                }
            }
            if let Some(t) = tex {
                let u = w0 * v[0].uv.x + w1 * v[1].uv.x + w2 * v[2].uv.x;
                let vv = w0 * v[0].uv.y + w1 * v[1].uv.y + w2 * v[2].uv.y;
                let tx = ((u * t.width() as f32) as usize).min(t.width() - 1);
                let ty = ((vv * t.height() as f32) as usize).min(t.height() - 1);
                let texel = t.pixels()[ty * t.width() + tx].to_array();
                for i in 0..4 {
                    c[i] *= texel[i] as f32 / 255.0;
                }
            }
            let dst = &mut px[(y as u32 * w + x as u32) as usize];
            let a = c[3] / 255.0;
            for i in 0..4 {
                dst[i] = c[i] + dst[i] * (1.0 - a);
            }
        }
    }
}
