//! Logotipo do PineShot desenhado por código (usado no ícone do .exe, da bandeja e das janelas).
//! Este arquivo também é incluído pelo `build.rs`, por isso só depende de `tiny_skia`.

#![allow(dead_code)]

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, SpreadMode, Stroke, Transform,
};

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish().expect("rounded rect")
}

fn triangle(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(b.0, b.1);
    pb.line_to(c.0, c.1);
    pb.close();
    pb.finish().expect("triangle")
}

/// Desenha o logo (pinheiro dentro de uma moldura de captura) e devolve RGBA não pré-multiplicado.
pub fn logo_rgba(size: u32) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).expect("pixmap");
    let s = size as f32 / 256.0;
    let t = Transform::from_scale(s, s);

    // Fundo: quadrado arredondado com degradê verde-pinheiro
    let mut bg = Paint::default();
    bg.anti_alias = true;
    bg.shader = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(0.0, 256.0),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0x3F, 0xB2, 0x72, 255)),
            GradientStop::new(1.0, Color::from_rgba8(0x12, 0x4A, 0x2F, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .expect("gradient");
    pm.fill_path(&rounded_rect(8.0, 8.0, 240.0, 240.0, 56.0), &bg, FillRule::Winding, t, None);

    // Cantos da moldura de captura
    let mut frame = Paint::default();
    frame.anti_alias = true;
    frame.set_color_rgba8(0xE6, 0xF4, 0xEC, 255);
    let stroke = Stroke {
        width: if size <= 32 { 20.0 } else { 14.0 },
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    let corners: [[(f32, f32); 3]; 4] = [
        [(44.0, 88.0), (44.0, 44.0), (88.0, 44.0)],
        [(168.0, 44.0), (212.0, 44.0), (212.0, 88.0)],
        [(212.0, 168.0), (212.0, 212.0), (168.0, 212.0)],
        [(88.0, 212.0), (44.0, 212.0), (44.0, 168.0)],
    ];
    for c in corners {
        let mut pb = PathBuilder::new();
        pb.move_to(c[0].0, c[0].1);
        pb.line_to(c[1].0, c[1].1);
        pb.line_to(c[2].0, c[2].1);
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &frame, &stroke, t, None);
        }
    }

    // Pinheiro (três camadas + tronco)
    let mut tree = Paint::default();
    tree.anti_alias = true;
    tree.set_color_rgba8(255, 255, 255, 255);
    for (apex, base_y, half) in [(62.0, 116.0, 36.0), (88.0, 152.0, 50.0), (120.0, 188.0, 62.0)] {
        let p = triangle((128.0, apex), (128.0 - half, base_y), (128.0 + half, base_y));
        pm.fill_path(&p, &tree, FillRule::Winding, t, None);
    }
    let mut trunk = Paint::default();
    trunk.set_color_rgba8(0xE0, 0xA8, 0x2E, 255);
    trunk.anti_alias = true;
    pm.fill_path(&rounded_rect(116.0, 186.0, 24.0, 24.0, 4.0), &trunk, FillRule::Winding, t, None);

    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for px in pm.pixels() {
        let c = px.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    out
}
