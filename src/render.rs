//! Anotações do editor e sua rasterização final (tiny-skia + ab_glyph).

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use eframe::egui::{Color32, Pos2, Rect, TextureHandle};
use image::RgbaImage;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Clone)]
pub enum Shape {
    Pen(Vec<Pos2>),
    Line(Pos2, Pos2),
    Arrow(Pos2, Pos2),
    Rect(Rect),
    Ellipse(Rect),
    Highlight(Rect),
    Text(Pos2, String),
    Step(Pos2, u32),
    Pixelate(Rect),
    Blur(Rect),
}

/// Uma anotação em coordenadas de pixel da imagem.
#[derive(Clone)]
pub struct Ann {
    pub shape: Shape,
    pub color: Color32,
    pub width: f32,
    /// Tamanho do texto / raio da etapa / bloco do pixelado / intensidade do desfoque.
    pub size: f32,
    pub fill: bool,
    /// Pré-visualização de efeitos (pixelar/desfocar).
    pub preview: Option<TextureHandle>,
}

impl Ann {
    /// Desloca a anotação (usado ao recortar a seleção da tela virtual).
    pub fn translated(&self, d: eframe::egui::Vec2) -> Ann {
        let shape = match &self.shape {
            Shape::Pen(p) => Shape::Pen(p.iter().map(|q| *q + d).collect()),
            Shape::Line(a, b) => Shape::Line(*a + d, *b + d),
            Shape::Arrow(a, b) => Shape::Arrow(*a + d, *b + d),
            Shape::Rect(r) => Shape::Rect(r.translate(d)),
            Shape::Ellipse(r) => Shape::Ellipse(r.translate(d)),
            Shape::Highlight(r) => Shape::Highlight(r.translate(d)),
            Shape::Text(p, t) => Shape::Text(*p + d, t.clone()),
            Shape::Step(p, n) => Shape::Step(*p + d, *n),
            Shape::Pixelate(r) => Shape::Pixelate(r.translate(d)),
            Shape::Blur(r) => Shape::Blur(r.translate(d)),
        };
        Ann { shape, preview: None, ..self.clone() }
    }
}

pub fn load_font() -> Option<FontArc> {
    for p in [r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\arial.ttf"] {
        if let Ok(bytes) = std::fs::read(p) {
            if let Ok(f) = FontArc::try_from_vec(bytes) {
                return Some(f);
            }
        }
    }
    None
}

pub fn arrow_head(a: Pos2, b: Pos2, width: f32) -> (Pos2, [Pos2; 3]) {
    let d = b - a;
    let len = d.length().max(0.001);
    let dir = d / len;
    let head = (width * 4.0).max(12.0).min(len);
    let perp = eframe::egui::vec2(-dir.y, dir.x);
    let base = b - dir * head;
    (base, [b, base + perp * head * 0.55, base - perp * head * 0.55])
}

pub fn ellipse_points(r: Rect, n: usize) -> Vec<Pos2> {
    let c = r.center();
    let (rx, ry) = (r.width() / 2.0, r.height() / 2.0);
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            Pos2::new(c.x + rx * t.cos(), c.y + ry * t.sin())
        })
        .collect()
}

/// Cor do marca-texto (translúcida).
pub fn highlight_color(c: Color32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, 96)
}

/// Aplica pixelado ou desfoque numa sub-imagem.
pub fn apply_effect(sub: &mut RgbaImage, blur: bool, size: f32) {
    if blur {
        *sub = image::imageops::blur(sub, size.max(1.0));
        return;
    }
    let block = (size.round() as u32).max(2);
    let (w, h) = sub.dimensions();
    for by in (0..h).step_by(block as usize) {
        for bx in (0..w).step_by(block as usize) {
            let (x1, y1) = ((bx + block).min(w), (by + block).min(h));
            let mut acc = [0u64; 4];
            let mut n = 0u64;
            for y in by..y1 {
                for x in bx..x1 {
                    let p = sub.get_pixel(x, y).0;
                    for k in 0..4 {
                        acc[k] += p[k] as u64;
                    }
                    n += 1;
                }
            }
            let avg = image::Rgba([(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, (acc[3] / n) as u8]);
            for y in by..y1 {
                for x in bx..x1 {
                    sub.put_pixel(x, y, avg);
                }
            }
        }
    }
}

/// Converte um retângulo em pixels inteiros limitado à imagem.
pub fn clamp_rect(r: Rect, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let x0 = r.min.x.floor().max(0.0) as u32;
    let y0 = r.min.y.floor().max(0.0) as u32;
    let x1 = (r.max.x.ceil().max(0.0) as u32).min(w);
    let y1 = (r.max.y.ceil().max(0.0) as u32).min(h);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// Patch de pré-visualização de um efeito calculado a partir da imagem base.
pub fn effect_patch(base: &RgbaImage, r: Rect, blur: bool, size: f32) -> Option<(RgbaImage, Rect)> {
    let (x, y, w, h) = clamp_rect(r, base.width(), base.height())?;
    let mut sub = image::imageops::crop_imm(base, x, y, w, h).to_image();
    apply_effect(&mut sub, blur, size);
    Some((sub, Rect::from_min_size(Pos2::new(x as f32, y as f32), eframe::egui::vec2(w as f32, h as f32))))
}

pub fn text_size(font: &FontArc, text: &str, size: f32) -> (f32, f32) {
    let sf = font.as_scaled(PxScale::from(size));
    let mut w: f32 = 0.0;
    let mut lines = 0;
    for line in text.split('\n') {
        lines += 1;
        let mut lw = 0.0;
        let mut prev = None;
        for ch in line.chars() {
            let id = sf.glyph_id(ch);
            if let Some(p) = prev {
                lw += sf.kern(p, id);
            }
            lw += sf.h_advance(id);
            prev = Some(id);
        }
        w = w.max(lw);
    }
    (w, lines as f32 * (sf.height() + sf.line_gap()))
}

fn blend(pm: &mut Pixmap, x: i32, y: i32, c: [u8; 4], cov: f32) {
    if x < 0 || y < 0 || x >= pm.width() as i32 || y >= pm.height() as i32 {
        return;
    }
    let a = (c[3] as f32 / 255.0) * cov.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let i = ((y as u32 * pm.width() + x as u32) * 4) as usize;
    let d = pm.data_mut();
    for k in 0..3 {
        d[i + k] = (c[k] as f32 * a + d[i + k] as f32 * (1.0 - a)).round() as u8;
    }
    d[i + 3] = (255.0 * a + d[i + 3] as f32 * (1.0 - a)).round() as u8;
}

fn draw_text(pm: &mut Pixmap, font: &FontArc, text: &str, x: f32, y: f32, size: f32, color: [u8; 4]) {
    let scale = PxScale::from(size);
    let sf = font.as_scaled(scale);
    let mut caret = ab_glyph::point(x, y + sf.ascent());
    for line in text.split('\n') {
        let mut prev = None;
        caret.x = x;
        for ch in line.chars() {
            let id = sf.glyph_id(ch);
            if let Some(p) = prev {
                caret.x += sf.kern(p, id);
            }
            let g = id.with_scale_and_position(scale, caret);
            caret.x += sf.h_advance(id);
            prev = Some(id);
            if let Some(og) = font.outline_glyph(g) {
                let b = og.px_bounds();
                og.draw(|gx, gy, cov| blend(pm, b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, color, cov));
            }
        }
        caret.y += sf.height() + sf.line_gap();
    }
}

fn paint_of(c: Color32) -> Paint<'static> {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = true;
    p
}

fn stroke_of(w: f32) -> Stroke {
    Stroke { width: w.max(0.5), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

fn sk_rect(r: Rect) -> Option<tiny_skia::Rect> {
    tiny_skia::Rect::from_ltrb(r.min.x, r.min.y, r.max.x, r.max.y)
}

/// Desenha as anotações sobre a imagem base e aplica o recorte.
pub fn compose(base: &RgbaImage, anns: &[Ann], crop: Option<Rect>, font: Option<&FontArc>) -> RgbaImage {
    let (w, h) = base.dimensions();
    let mut pm = Pixmap::new(w, h).expect("pixmap");
    {
        let d = pm.data_mut();
        for (dst, src) in d.chunks_exact_mut(4).zip(base.as_raw().chunks_exact(4)) {
            let a = src[3] as u32;
            dst[0] = (src[0] as u32 * a / 255) as u8;
            dst[1] = (src[1] as u32 * a / 255) as u8;
            dst[2] = (src[2] as u32 * a / 255) as u8;
            dst[3] = src[3];
        }
    }
    let id = Transform::identity();

    for ann in anns {
        let paint = paint_of(ann.color);
        let stroke = stroke_of(ann.width);
        match &ann.shape {
            Shape::Pen(pts) => {
                if pts.len() == 1 {
                    if let Some(p) = PathBuilder::from_circle(pts[0].x, pts[0].y, ann.width / 2.0) {
                        pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    }
                } else {
                    let mut pb = PathBuilder::new();
                    pb.move_to(pts[0].x, pts[0].y);
                    for p in &pts[1..] {
                        pb.line_to(p.x, p.y);
                    }
                    if let Some(p) = pb.finish() {
                        pm.stroke_path(&p, &paint, &stroke, id, None);
                    }
                }
            }
            Shape::Line(a, b) => {
                let mut pb = PathBuilder::new();
                pb.move_to(a.x, a.y);
                pb.line_to(b.x, b.y);
                if let Some(p) = pb.finish() {
                    pm.stroke_path(&p, &paint, &stroke, id, None);
                }
            }
            Shape::Arrow(a, b) => {
                let (base_pt, tri) = arrow_head(*a, *b, ann.width);
                let mut pb = PathBuilder::new();
                pb.move_to(a.x, a.y);
                pb.line_to(base_pt.x, base_pt.y);
                if let Some(p) = pb.finish() {
                    pm.stroke_path(&p, &paint, &stroke, id, None);
                }
                let mut pb = PathBuilder::new();
                pb.move_to(tri[0].x, tri[0].y);
                pb.line_to(tri[1].x, tri[1].y);
                pb.line_to(tri[2].x, tri[2].y);
                pb.close();
                if let Some(p) = pb.finish() {
                    pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    pm.stroke_path(&p, &paint, &stroke_of(ann.width * 0.5), id, None);
                }
            }
            Shape::Rect(r) => {
                if let Some(p) = sk_rect(*r).map(PathBuilder::from_rect) {
                    if ann.fill {
                        pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    } else {
                        let mut s = stroke_of(ann.width);
                        s.line_cap = LineCap::Square;
                        s.line_join = LineJoin::Miter;
                        pm.stroke_path(&p, &paint, &s, id, None);
                    }
                }
            }
            Shape::Ellipse(r) => {
                if let Some(p) = sk_rect(*r).and_then(PathBuilder::from_oval) {
                    if ann.fill {
                        pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    } else {
                        pm.stroke_path(&p, &paint, &stroke, id, None);
                    }
                }
            }
            Shape::Highlight(r) => {
                if let Some(sr) = sk_rect(*r) {
                    pm.fill_rect(sr, &paint_of(highlight_color(ann.color)), id, None);
                }
            }
            Shape::Text(pos, text) => {
                if let Some(f) = font {
                    draw_text(&mut pm, f, text, pos.x, pos.y, ann.size, ann.color.to_srgba_unmultiplied());
                }
            }
            Shape::Step(c, n) => {
                let r = ann.size;
                if let Some(p) = PathBuilder::from_circle(c.x, c.y, r) {
                    pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    pm.stroke_path(&p, &paint_of(Color32::WHITE), &stroke_of((r * 0.12).max(1.5)), id, None);
                }
                if let Some(f) = font {
                    let t = n.to_string();
                    let fs = r * 1.15;
                    let (tw, th) = text_size(f, &t, fs);
                    draw_text(&mut pm, f, &t, c.x - tw / 2.0, c.y - th / 2.0, fs, [255, 255, 255, 255]);
                }
            }
            Shape::Pixelate(r) | Shape::Blur(r) => {
                let blur = matches!(ann.shape, Shape::Blur(_));
                if let Some((x, y, cw, ch)) = clamp_rect(*r, w, h) {
                    let mut sub = RgbaImage::new(cw, ch);
                    let d = pm.data();
                    for yy in 0..ch {
                        let row = (((y + yy) * w + x) * 4) as usize;
                        sub.as_mut()[(yy * cw * 4) as usize..((yy + 1) * cw * 4) as usize]
                            .copy_from_slice(&d[row..row + (cw * 4) as usize]);
                    }
                    apply_effect(&mut sub, blur, ann.size);
                    let d = pm.data_mut();
                    for yy in 0..ch {
                        let row = (((y + yy) * w + x) * 4) as usize;
                        d[row..row + (cw * 4) as usize]
                            .copy_from_slice(&sub.as_raw()[(yy * cw * 4) as usize..((yy + 1) * cw * 4) as usize]);
                    }
                }
            }
        }
    }

    let mut out = RgbaImage::new(w, h);
    for (dst, px) in out.as_mut().chunks_exact_mut(4).zip(pm.pixels()) {
        let c = px.demultiply();
        dst.copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    match crop.and_then(|c| clamp_rect(c, w, h)) {
        Some((x, y, cw, ch)) => image::imageops::crop_imm(&out, x, y, cw, ch).to_image(),
        None => out,
    }
}
