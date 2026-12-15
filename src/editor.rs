//! Editor de imagem com ferramentas de anotação.

use crate::{
    branding::{self, GOLD, MINT, PINE, PINE_LIGHT},
    config,
    app::{set_clipboard_image, Core},
    render::{self, Ann, Shape},
};
use ab_glyph::FontArc;
use eframe::egui::{
    self, Align2, Color32, FontId, Key, KeyboardShortcut, Modifiers, PointerButton, Pos2, Rect, RichText, Sense,
    Stroke, TextureHandle, TextureOptions, Vec2,
};
use image::RgbaImage;
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tool {
    Pen,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Highlight,
    Text,
    Step,
    Pixelate,
    Blur,
    Crop,
}

pub(crate) const TOOLS: &[(Tool, &str, &str)] = &[
    (Tool::Arrow, "➡", "Seta"),
    (Tool::Rect, "▭", "Retângulo"),
    (Tool::Ellipse, "◯", "Elipse"),
    (Tool::Line, "╱", "Linha"),
    (Tool::Pen, "✏", "Caneta"),
    (Tool::Highlight, "▌", "Marca-texto"),
    (Tool::Text, "T", "Texto"),
    (Tool::Step, "①", "Etapas"),
    (Tool::Pixelate, "▦", "Pixelar"),
    (Tool::Blur, "≋", "Desfocar"),
    (Tool::Crop, "✂", "Cortar"),
];

pub(crate) const PALETTE: &[Color32] = &[
    Color32::from_rgb(0xE5, 0x39, 0x35),
    Color32::from_rgb(0xFF, 0x98, 0x00),
    Color32::from_rgb(0xFF, 0xEB, 0x3B),
    PINE_LIGHT,
    Color32::from_rgb(0x1E, 0x88, 0xE5),
    Color32::from_rgb(0x8E, 0x24, 0xAA),
    Color32::WHITE,
    Color32::BLACK,
];

type Snapshot = (Vec<Ann>, Option<Rect>);

struct EditorApp {
    base: Arc<RgbaImage>,
    tex: Option<TextureHandle>,
    logo: Option<TextureHandle>,
    anns: Vec<Ann>,
    crop: Option<Rect>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    tool: Tool,
    color: Color32,
    width: f32,
    text_size: f32,
    step_size: f32,
    effect_size: f32,
    fill: bool,
    drawing: Option<Ann>,
    drag_anchor: Option<Pos2>,
    crop_drag: Option<(Pos2, Pos2)>,
    text_input: Option<(Pos2, String, bool)>,
    zoom: f32,
    pan: Vec2,
    fit: bool,
    font: Option<FontArc>,
    status: String,
    result: Rc<RefCell<Option<RgbaImage>>>,
    core: Rc<RefCell<Core>>,
}

/// Abre o editor e bloqueia até fechar. Retorna a imagem final, ou `None` se cancelado.
pub fn run(img: RgbaImage, core: Rc<RefCell<Core>>, title: &str) -> Option<RgbaImage> {
    let result = Rc::new(RefCell::new(None));
    let r2 = result.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("PineShot — Editor · {title}"))
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([760.0, 480.0])
            .with_maximized(true)
            .with_icon(branding::icon_data(64)),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "PineShot Editor",
        options,
        Box::new(move |cc| {
            branding::apply_theme(&cc.egui_ctx);
            Ok(Box::new(EditorApp {
                base: Arc::new(img),
                tex: None,
                logo: None,
                anns: Vec::new(),
                crop: None,
                undo: Vec::new(),
                redo: Vec::new(),
                tool: Tool::Arrow,
                color: PALETTE[0],
                width: 4.0,
                text_size: 28.0,
                step_size: 18.0,
                effect_size: 12.0,
                fill: false,
                drawing: None,
                drag_anchor: None,
                crop_drag: None,
                text_input: None,
                zoom: 1.0,
                pan: Vec2::ZERO,
                fit: true,
                font: render::load_font(),
                status: "Escolha uma ferramenta e desenhe sobre a imagem.".into(),
                result: r2,
                core,
            }))
        }),
    );
    let out = result.borrow_mut().take();
    out
}

impl EditorApp {
    fn snapshot(&self) -> Snapshot {
        (self.anns.clone(), self.crop)
    }

    fn push_undo(&mut self) {
        self.undo.push(self.snapshot());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn do_undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let cur = self.snapshot();
            self.redo.push(cur);
            (self.anns, self.crop) = s;
        }
    }

    fn do_redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let cur = self.snapshot();
            self.undo.push(cur);
            (self.anns, self.crop) = s;
        }
    }

    fn next_step(&self) -> u32 {
        self.anns.iter().filter(|a| matches!(a.shape, Shape::Step(..))).count() as u32 + 1
    }

    fn new_ann(&self, shape: Shape) -> Ann {
        let size = match self.tool {
            Tool::Text => self.text_size,
            Tool::Step => self.step_size,
            _ => self.effect_size,
        };
        Ann { shape, color: self.color, width: self.width, size, fill: self.fill, preview: None }
    }

    fn commit(&mut self, ctx: &egui::Context, mut ann: Ann) {
        if let Shape::Pixelate(r) | Shape::Blur(r) = ann.shape {
            let blur = matches!(ann.shape, Shape::Blur(_));
            if let Some((patch, _)) = render::effect_patch(&self.base, r, blur, ann.size) {
                let ci = egui::ColorImage::from_rgba_unmultiplied([patch.width() as usize, patch.height() as usize], patch.as_raw());
                ann.preview = Some(ctx.load_texture("effect", ci, TextureOptions::NEAREST));
            } else {
                return;
            }
        }
        self.push_undo();
        self.anns.push(ann);
    }

    fn render(&self) -> RgbaImage {
        render::compose(&self.base, &self.anns, self.crop, self.font.as_ref())
    }

    fn finish(&mut self, ctx: &egui::Context, keep: bool) {
        if keep {
            *self.result.borrow_mut() = Some(self.render());
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn copy(&mut self) {
        let img = self.render();
        self.status = match set_clipboard_image(&img) {
            Ok(()) => format!("Imagem copiada ({}×{}).", img.width(), img.height()),
            Err(e) => format!("Erro ao copiar: {e}"),
        };
    }

    fn save_as(&mut self) {
        let core = self.core.borrow();
        let dir = core.settings.output_dir();
        let name = format!("{}.png", config::render_pattern(&core.settings.filename_pattern));
        let q = core.settings.jpeg_quality;
        drop(core);
        let _ = std::fs::create_dir_all(&dir);
        if let Some(path) = rfd::FileDialog::new()
            .set_directory(&dir)
            .set_file_name(&name)
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .save_file()
        {
            let img = self.render();
            self.status = match config::save_image(&img, &path, q) {
                Ok(()) => format!("Salvo em {}", path.display()),
                Err(e) => format!("Erro ao salvar: {e:#}"),
            };
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if let Some(logo) = &self.logo {
                ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(26.0, 26.0)));
            }
            ui.label(RichText::new("Editor").font(branding::heading_font(16.0)).color(MINT));
            ui.separator();
            for (tool, _, name) in TOOLS {
                let selected = self.tool == *tool;
                let clicked = ui
                    .scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let fill = if selected { PINE } else { Color32::TRANSPARENT };
                        egui::Frame::default().fill(fill).rounding(6.0).inner_margin(egui::Margin::symmetric(0.0, 0.0)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let a = crate::icons::button(ui, crate::icons::Icon::Tool(*tool), selected, true, name);
                                let b = ui.add(egui::Label::new(RichText::new(*name).color(if selected { Color32::WHITE } else { Color32::LIGHT_GRAY })).sense(Sense::click()));
                                ui.add_space(6.0);
                                a.clicked() || b.clicked()
                            })
                            .inner
                        })
                        .inner
                    })
                    .inner;
                if clicked {
                    self.tool = *tool;
                    self.text_input = None;
                }
            }
        });
    }

    fn options_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Cor:");
            for c in PALETTE {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::click());
                ui.painter().rect_filled(r, 4.0, *c);
                if self.color == *c {
                    ui.painter().rect_stroke(r.expand(2.0), 5.0, Stroke::new(2.0_f32, GOLD));
                }
                if resp.clicked() {
                    self.color = *c;
                }
            }
            ui.color_edit_button_srgba(&mut self.color);
            ui.separator();
            match self.tool {
                Tool::Text => {
                    ui.label("Tamanho:");
                    ui.add(egui::Slider::new(&mut self.text_size, 10.0..=120.0).integer());
                }
                Tool::Step => {
                    ui.label("Raio:");
                    ui.add(egui::Slider::new(&mut self.step_size, 8.0..=60.0).integer());
                    ui.label(format!("Próximo: {}", self.next_step()));
                }
                Tool::Pixelate => {
                    ui.label("Bloco:");
                    ui.add(egui::Slider::new(&mut self.effect_size, 4.0..=40.0).integer());
                }
                Tool::Blur => {
                    ui.label("Intensidade:");
                    ui.add(egui::Slider::new(&mut self.effect_size, 2.0..=30.0).integer());
                }
                Tool::Crop => {
                    if self.crop.is_some() && ui.button("Remover corte").clicked() {
                        self.push_undo();
                        self.crop = None;
                    }
                    ui.label(RichText::new("Arraste para definir a área final.").weak());
                }
                Tool::Highlight => {
                    ui.label(RichText::new("Arraste sobre o texto a destacar.").weak());
                }
                _ => {
                    ui.label("Espessura:");
                    ui.add(egui::Slider::new(&mut self.width, 1.0..=30.0).integer());
                    if matches!(self.tool, Tool::Rect | Tool::Ellipse) {
                        ui.checkbox(&mut self.fill, "Preencher");
                    }
                }
            }
        });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if crate::icons::button(ui, crate::icons::Icon::Undo, false, !self.undo.is_empty(), "Desfazer (Ctrl+Z)").clicked() {
                self.do_undo();
            }
            if crate::icons::button(ui, crate::icons::Icon::Redo, false, !self.redo.is_empty(), "Refazer (Ctrl+Y)").clicked() {
                self.do_redo();
            }
            if ui.add_enabled(!self.anns.is_empty() || self.crop.is_some(), egui::Button::new("Limpar tudo")).clicked() {
                self.push_undo();
                self.anns.clear();
                self.crop = None;
            }
            ui.separator();
            if ui.button("Ajustar").clicked() {
                self.fit = true;
            }
            if ui.button("100%").clicked() {
                self.fit = false;
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
            }
            ui.label(RichText::new(format!("{:.0}%", self.zoom * 100.0)).weak());
            ui.label(RichText::new(format!("{}×{}", self.base.width(), self.base.height())).weak());
            ui.separator();
            ui.label(RichText::new(&self.status).color(PINE_LIGHT));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(branding::primary_button("✔ Concluir")).on_hover_text("Enter — continua as tarefas pós-captura").clicked() {
                    self.finish(ctx, true);
                }
                if ui.button("Cancelar").on_hover_text("Esc").clicked() {
                    self.finish(ctx, false);
                }
                if ui.button("Salvar como…").on_hover_text("Ctrl+S").clicked() {
                    self.save_as();
                }
                if ui.button("Copiar").on_hover_text("Ctrl+C").clicked() {
                    self.copy();
                }
            });
        });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.text_input.is_some() {
            return;
        }
        let sc = |m, k| KeyboardShortcut::new(m, k);
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z))) {
            self.do_redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Z))) {
            self.do_undo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Y))) {
            self.do_redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::C))) {
            self.copy();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::S))) {
            self.save_as();
        }
        if ctx.input(|i| i.key_pressed(Key::Enter)) {
            self.finish(ctx, true);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.drawing.is_some() || self.crop_drag.is_some() {
                self.drawing = None;
                self.crop_drag = None;
            } else {
                self.finish(ctx, false);
            }
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let canvas = resp.rect;
        let img_size = egui::vec2(self.base.width() as f32, self.base.height() as f32);

        // Zoom / deslocamento
        if resp.hovered() {
            let (zoom_delta, scroll) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
            if zoom_delta != 1.0 {
                let old = self.zoom;
                self.fit = false;
                self.zoom = (self.zoom * zoom_delta).clamp(0.05, 16.0);
                if let Some(p) = resp.hover_pos() {
                    let center = canvas.center() + self.pan;
                    let rel = p - center;
                    self.pan += rel - rel * (self.zoom / old);
                }
            } else if scroll != Vec2::ZERO {
                self.fit = false;
                self.pan += scroll;
            }
        }
        if resp.dragged_by(PointerButton::Middle) || resp.dragged_by(PointerButton::Secondary) {
            self.fit = false;
            self.pan += resp.drag_delta();
        }
        if self.fit {
            let pad = 24.0;
            self.zoom = ((canvas.width() - pad) / img_size.x).min((canvas.height() - pad) / img_size.y).min(1.0).max(0.05);
            self.pan = Vec2::ZERO;
        }
        let zoom = self.zoom;
        let img_rect = Rect::from_center_size(canvas.center() + self.pan, img_size * zoom);
        let to_scr = |p: Pos2| img_rect.min + p.to_vec2() * zoom;
        let to_img = |p: Pos2| ((p - img_rect.min) / zoom).to_pos2();
        let r_scr = |r: Rect| Rect::from_min_max(to_scr(r.min), to_scr(r.max));

        // Fundo xadrez discreto + imagem
        painter.rect_filled(canvas, 0.0, branding::BG_DEEP);
        painter.rect_filled(img_rect.expand(1.0), 0.0, Color32::from_gray(40));
        if let Some(tex) = &self.tex {
            painter.image(tex.id(), img_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }

        // Anotações confirmadas + em andamento
        let preview = self.drawing.clone();
        for ann in self.anns.iter().chain(preview.iter()) {
            paint_ann(&painter, ann, &to_scr, zoom);
        }

        // Recorte
        let crop_show = self.crop_drag.map(|(a, b)| Rect::from_two_pos(a, b)).or(self.crop);
        if let Some(c) = crop_show {
            let c = r_scr(c).intersect(img_rect);
            let dim = Color32::from_black_alpha(150);
            let o = img_rect;
            painter.rect_filled(Rect::from_min_max(o.min, Pos2::new(o.max.x, c.min.y)), 0.0, dim);
            painter.rect_filled(Rect::from_min_max(Pos2::new(o.min.x, c.max.y), o.max), 0.0, dim);
            painter.rect_filled(Rect::from_min_max(Pos2::new(o.min.x, c.min.y), Pos2::new(c.min.x, c.max.y)), 0.0, dim);
            painter.rect_filled(Rect::from_min_max(Pos2::new(c.max.x, c.min.y), Pos2::new(o.max.x, c.max.y)), 0.0, dim);
            painter.rect_stroke(c, 0.0, Stroke::new(1.5_f32, GOLD));
        }

        // Interação de desenho (botão principal)
        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        let ip = pointer.map(to_img).map(|p| p.clamp(Pos2::ZERO, img_size.to_pos2()));

        if resp.drag_started_by(PointerButton::Primary) {
            if let Some(p) = ip {
                // Usa a posição em que o arrasto começou
                let origin = ctx
                    .input(|i| i.pointer.press_origin())
                    .map(|o| to_img(o).clamp(Pos2::ZERO, img_size.to_pos2()))
                    .unwrap_or(p);
                let shape = match self.tool {
                    Tool::Pen => Some(Shape::Pen(vec![origin, p])),
                    Tool::Line => Some(Shape::Line(origin, p)),
                    Tool::Arrow => Some(Shape::Arrow(origin, p)),
                    Tool::Rect => Some(Shape::Rect(Rect::from_two_pos(origin, p))),
                    Tool::Ellipse => Some(Shape::Ellipse(Rect::from_two_pos(origin, p))),
                    Tool::Highlight => Some(Shape::Highlight(Rect::from_two_pos(origin, p))),
                    Tool::Pixelate => Some(Shape::Pixelate(Rect::from_two_pos(origin, p))),
                    Tool::Blur => Some(Shape::Blur(Rect::from_two_pos(origin, p))),
                    Tool::Crop => {
                        self.crop_drag = Some((origin, p));
                        None
                    }
                    Tool::Text | Tool::Step => None,
                };
                self.drawing = shape.map(|s| self.new_ann(s));
                self.drag_anchor = Some(origin);
            }
        } else if resp.dragged_by(PointerButton::Primary) {
            if let Some(p) = ip {
                let anchor = self.drag_anchor.unwrap_or(p);
                if let Some(d) = &mut self.drawing {
                    update_shape(&mut d.shape, anchor, p);
                }
                if let Some((_, b)) = &mut self.crop_drag {
                    *b = p;
                }
            }
        }
        if resp.drag_stopped() {
            if let Some(d) = self.drawing.take() {
                if !is_degenerate(&d.shape) {
                    self.commit(ctx, d);
                }
            }
            if let Some((a, b)) = self.crop_drag.take() {
                let r = Rect::from_two_pos(a, b);
                if r.width() >= 2.0 && r.height() >= 2.0 {
                    self.push_undo();
                    self.crop = Some(r);
                }
            }
        }
        if resp.clicked_by(PointerButton::Primary) {
            if let Some(p) = ip {
                match self.tool {
                    Tool::Step => {
                        let ann = self.new_ann(Shape::Step(p, self.next_step()));
                        self.commit(ctx, ann);
                    }
                    Tool::Text => {
                        if let Some((pos, text, _)) = self.text_input.take() {
                            if !text.trim().is_empty() {
                                let ann = self.new_ann(Shape::Text(pos, text));
                                self.commit(ctx, ann);
                            }
                        }
                        self.text_input = Some((p, String::new(), true));
                    }
                    _ => {}
                }
            }
        }

        // Caixa de entrada de texto
        if let Some((pos, mut text, first)) = self.text_input.take() {
            let scr = to_scr(pos);
            let font = FontId::proportional((self.text_size * zoom).max(10.0));
            let mut commit = false;
            let mut cancel = false;
            egui::Area::new(egui::Id::new("text-input")).fixed_pos(scr).order(egui::Order::Foreground).show(ctx, |ui| {
                let te = egui::TextEdit::multiline(&mut text)
                    .font(font)
                    .text_color(self.color)
                    .desired_width(320.0)
                    .desired_rows(1)
                    .hint_text("Digite… (Ctrl+Enter confirma)");
                let r = ui.add(te);
                if first {
                    r.request_focus();
                }
                let (ctrl_enter, esc) = ui.input(|i| (i.modifiers.command && i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
                if esc {
                    cancel = true;
                } else if ctrl_enter || (r.lost_focus() && !first) {
                    commit = true;
                }
            });
            if commit {
                let t = text.trim_end().to_string();
                if !t.is_empty() {
                    let ann = Ann { size: self.text_size, ..self.new_ann(Shape::Text(pos, t)) };
                    self.commit(ctx, ann);
                }
            } else if !cancel {
                self.text_input = Some((pos, text, false));
            }
        }

        // Cursor
        if resp.hovered() {
            ctx.set_cursor_icon(match self.tool {
                Tool::Text => egui::CursorIcon::Text,
                _ => egui::CursorIcon::Crosshair,
            });
        }
    }
}

pub(crate) fn update_shape(s: &mut Shape, anchor: Pos2, p: Pos2) {
    match s {
        Shape::Pen(pts) => {
            if pts.last().map_or(true, |l| l.distance(p) > 0.75) {
                pts.push(p);
            }
        }
        Shape::Line(_, b) | Shape::Arrow(_, b) => *b = p,
        Shape::Rect(r) | Shape::Ellipse(r) | Shape::Highlight(r) | Shape::Pixelate(r) | Shape::Blur(r) => {
            *r = Rect::from_two_pos(anchor, p);
        }
        _ => {}
    }
}

pub(crate) fn is_degenerate(s: &Shape) -> bool {
    match s {
        Shape::Pen(p) => p.is_empty(),
        Shape::Line(a, b) | Shape::Arrow(a, b) => a.distance(*b) < 2.0,
        Shape::Rect(r) | Shape::Ellipse(r) | Shape::Highlight(r) | Shape::Pixelate(r) | Shape::Blur(r) => {
            r.width() < 2.0 || r.height() < 2.0
        }
        _ => false,
    }
}

pub(crate) fn paint_ann(painter: &egui::Painter, ann: &Ann, to_scr: &dyn Fn(Pos2) -> Pos2, zoom: f32) {
    let r_scr = |r: Rect| Rect::from_min_max(to_scr(r.min), to_scr(r.max));
    let stroke = Stroke::new((ann.width * zoom).max(1.0), ann.color);
    match &ann.shape {
        Shape::Pen(pts) => {
            let pts: Vec<Pos2> = pts.iter().map(|p| to_scr(*p)).collect();
            if pts.len() == 1 {
                painter.circle_filled(pts[0], stroke.width / 2.0, ann.color);
            } else {
                painter.add(egui::Shape::line(pts, stroke));
            }
        }
        Shape::Line(a, b) => {
            painter.line_segment([to_scr(*a), to_scr(*b)], stroke);
        }
        Shape::Arrow(a, b) => {
            let (base, tri) = render::arrow_head(*a, *b, ann.width);
            painter.line_segment([to_scr(*a), to_scr(base)], stroke);
            painter.add(egui::Shape::convex_polygon(tri.iter().map(|p| to_scr(*p)).collect(), ann.color, Stroke::NONE));
        }
        Shape::Rect(r) => {
            if ann.fill {
                painter.rect_filled(r_scr(*r), 0.0, ann.color);
            } else {
                painter.rect_stroke(r_scr(*r), 0.0, stroke);
            }
        }
        Shape::Ellipse(r) => {
            let pts: Vec<Pos2> = render::ellipse_points(*r, 72).into_iter().map(to_scr).collect();
            if ann.fill {
                painter.add(egui::Shape::convex_polygon(pts, ann.color, Stroke::NONE));
            } else {
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        Shape::Highlight(r) => {
            painter.rect_filled(r_scr(*r), 0.0, render::highlight_color(ann.color));
        }
        Shape::Text(p, t) => {
            painter.text(to_scr(*p), Align2::LEFT_TOP, t, FontId::proportional(ann.size * zoom), ann.color);
        }
        Shape::Step(c, n) => {
            let c = to_scr(*c);
            let r = ann.size * zoom;
            painter.circle(c, r, ann.color, Stroke::new((r * 0.12).max(1.0), Color32::WHITE));
            painter.text(c, Align2::CENTER_CENTER, n.to_string(), branding::heading_font(r * 1.15), Color32::WHITE);
        }
        Shape::Pixelate(r) | Shape::Blur(r) => match &ann.preview {
            Some(tex) => {
                let rr = r_scr(*r);
                painter.image(tex.id(), rr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                painter.rect_filled(r_scr(*r), 0.0, Color32::from_black_alpha(90));
                painter.rect_stroke(r_scr(*r), 0.0, Stroke::new(1.0_f32, Color32::WHITE));
            }
        },
    }
}

impl eframe::App for EditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Mantém uploads/atalhos fluindo enquanto o editor está aberto.
        self.core.borrow_mut().poll();

        if self.tex.is_none() {
            let max = ctx.input(|i| i.max_texture_side) as u32;
            let (w, h) = self.base.dimensions();
            let tex_img = if w > max || h > max {
                let k = max as f32 / w.max(h) as f32;
                image::imageops::resize(self.base.as_ref(), ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle)
            } else {
                (*self.base).clone()
            };
            let ci = egui::ColorImage::from_rgba_unmultiplied([tex_img.width() as usize, tex_img.height() as usize], tex_img.as_raw());
            self.tex = Some(ctx.load_texture("base", ci, TextureOptions::LINEAR));
            self.logo = Some(branding::logo_texture(ctx, 64));
        }

        egui::TopBottomPanel::top("tools").frame(egui::Frame::default().fill(branding::BG_ALT).inner_margin(8.0)).show(ctx, |ui| {
            self.toolbar(ui);
            ui.add_space(2.0);
            self.options_bar(ui);
        });
        egui::TopBottomPanel::bottom("bottom").frame(egui::Frame::default().fill(branding::BG_ALT).inner_margin(8.0)).show(ctx, |ui| {
            self.bottom_bar(ui, ctx);
        });
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            self.canvas(ui, ctx);
        });

        self.shortcuts(ctx);

        if ctx.input(|i| i.viewport().close_requested()) && self.result.borrow().is_none() {
            // Fechar pelo X mantém o trabalho (equivale a Concluir).
            *self.result.borrow_mut() = Some(self.render());
        }
    }
}
