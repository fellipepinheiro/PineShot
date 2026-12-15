//! Ícones vetoriais das ferramentas (desenhados com o painter, sem depender de fontes).

use crate::{branding::PINE, editor::Tool};
use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Tool(Tool),
    Undo,
    Redo,
}

fn arrow_head(p: &egui::Painter, tip: Pos2, dir: Vec2, size: f32, c: Color32) {
    let d = dir.normalized();
    let n = Vec2::new(-d.y, d.x);
    let base = tip - d * size;
    p.add(Shape::convex_polygon(vec![tip, base + n * size * 0.6, base - n * size * 0.6], c, Stroke::NONE));
}

/// Desenha o ícone dentro de `r` (quadrado).
pub fn paint(p: &egui::Painter, r: Rect, icon: Icon, c: Color32) {
    let s = Stroke::new(1.8_f32, c);
    let r = r.shrink(r.width() * 0.22);
    let (min, max, ctr) = (r.min, r.max, r.center());
    match icon {
        Icon::Tool(t) => match t {
            Tool::Arrow => {
                let a = Pos2::new(min.x, max.y);
                let tip = Pos2::new(max.x, min.y);
                p.line_segment([a, tip + Vec2::new(-4.0, 4.0)], s);
                arrow_head(p, tip, tip - a, 7.0, c);
            }
            Tool::Rect => {
                p.rect_stroke(r.shrink2(Vec2::new(0.0, r.height() * 0.12)), 1.0, s);
            }
            Tool::Ellipse => {
                p.circle_stroke(ctr, r.width() * 0.5, s);
            }
            Tool::Line => {
                p.line_segment([Pos2::new(min.x, max.y), Pos2::new(max.x, min.y)], s);
            }
            Tool::Pen => {
                let pts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        Pos2::new(min.x + t * r.width(), ctr.y + (t * 2.0 * std::f32::consts::TAU).sin() * r.height() * 0.3)
                    })
                    .collect();
                p.add(Shape::line(pts, s));
            }
            Tool::Highlight => {
                let bar = Rect::from_min_max(Pos2::new(min.x, ctr.y - 4.0), Pos2::new(max.x, ctr.y + 4.0));
                p.rect_filled(bar, 1.0, Color32::from_rgba_unmultiplied(255, 235, 59, 140));
                p.line_segment([Pos2::new(min.x + 2.0, ctr.y), Pos2::new(max.x - 2.0, ctr.y)], Stroke::new(1.2_f32, c));
            }
            Tool::Text => {
                p.line_segment([Pos2::new(min.x, min.y + 1.0), Pos2::new(max.x, min.y + 1.0)], Stroke::new(2.2_f32, c));
                p.line_segment([Pos2::new(ctr.x, min.y + 1.0), Pos2::new(ctr.x, max.y)], Stroke::new(2.2_f32, c));
            }
            Tool::Step => {
                p.circle_filled(ctr, r.width() * 0.55, c);
                p.text(ctr, egui::Align2::CENTER_CENTER, "1", crate::branding::heading_font(11.0), Color32::from_rgb(0x12, 0x1A, 0x16));
            }
            Tool::Pixelate => {
                let n = 3;
                let cs = r.width() / n as f32;
                for y in 0..n {
                    for x in 0..n {
                        let cell = Rect::from_min_size(min + Vec2::new(x as f32 * cs, y as f32 * cs), Vec2::splat(cs));
                        let a = if (x + y) % 2 == 0 { 230 } else { 90 };
                        p.rect_filled(cell.shrink(0.5), 0.0, c.gamma_multiply(a as f32 / 255.0));
                    }
                }
            }
            Tool::Blur => {
                for (i, a) in [0.25f32, 0.55, 1.0].iter().enumerate() {
                    p.circle_stroke(ctr, r.width() * (0.55 - i as f32 * 0.17), Stroke::new(1.8_f32, c.gamma_multiply(*a)));
                }
                p.circle_filled(ctr, 2.0, c);
            }
            Tool::Crop => {
                let k = r.width() * 0.25;
                p.add(Shape::line(vec![Pos2::new(min.x + k, min.y - 2.0), Pos2::new(min.x + k, max.y - k), Pos2::new(max.x + 2.0, max.y - k)], s));
                p.add(Shape::line(vec![Pos2::new(min.x - 2.0, min.y + k), Pos2::new(max.x - k, min.y + k), Pos2::new(max.x - k, max.y + 2.0)], s));
            }
        },
        Icon::Undo | Icon::Redo => {
            let flip = matches!(icon, Icon::Redo);
            let rad = r.width() * 0.42;
            let c0 = ctr + Vec2::new(0.0, rad * 0.25);
            let pts: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 14.0 * 0.95);
                    let x = a.cos() * rad;
                    Pos2::new(c0.x + if flip { -x } else { x }, c0.y + a.sin() * rad)
                })
                .collect();
            let end = pts[0];
            p.add(Shape::line(pts, s));
            arrow_head(p, end + Vec2::new(0.0, 3.0), Vec2::new(0.0, 1.0), 6.0, c);
        }
    }
}

/// Botão quadrado com ícone desenhado.
pub fn button(ui: &mut egui::Ui, icon: Icon, selected: bool, enabled: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    let bg = if selected {
        PINE
    } else if enabled && resp.hovered() {
        ui.visuals().widgets.hovered.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6.0, bg);
    let col = if !enabled {
        Color32::from_gray(90)
    } else if selected {
        Color32::WHITE
    } else {
        Color32::from_gray(215)
    };
    paint(ui.painter(), rect, icon, col);
    let resp = resp.on_hover_text(tip);
    if enabled { resp } else { resp.on_hover_cursor(egui::CursorIcon::NotAllowed) }
}
