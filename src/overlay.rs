//! Sobreposição em tela cheia para seleção de região, janela ou cor —
//! com ferramentas de anotação ao vivo sobre a área selecionada.

use crate::{
    branding::{self, GOLD, MINT, PINE, PINE_LIGHT},
    capture::{IRect, WindowInfo},
    editor::{self, Tool, PALETTE, TOOLS},
    render::{self, Ann, Shape},
};
use eframe::egui::{
    self, Align2, Color32, FontId, Key, KeyboardShortcut, Modifiers, PointerButton, Pos2, Rect, RichText, Sense,
    Stroke, TextureHandle, TextureOptions,
};
use image::RgbaImage;
use std::{cell::RefCell, rc::Rc, sync::Arc};
use windows_sys::Win32::{
    Foundation::RECT,
    UI::WindowsAndMessaging::{FindWindowW, GetWindowRect, SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_SHOWWINDOW},
};

const TITLE: &str = "PineShot Seleção";

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Region,
    ColorPicker,
}

#[derive(Clone)]
pub enum Outcome {
    /// Retângulo em coordenadas da imagem (relativas à área virtual).
    Region(IRect),
    /// Região com anotações feitas ao vivo (coordenadas da imagem virtual).
    Annotated { rect: IRect, anns: Vec<Ann>, open_editor: bool },
    Color([u8; 3]),
    Cancel,
}

struct OverlayApp {
    img: Arc<RgbaImage>,
    tex: Option<TextureHandle>,
    vs: IRect,
    windows: Vec<IRect>,
    monitors: Vec<IRect>,
    mode: Mode,
    drag_start: Option<Pos2>,
    frames: u32,
    out: Rc<RefCell<Outcome>>,
    // Anotação ao vivo
    annotate: bool,
    sel: Option<IRect>,
    tool: Tool,
    color: Color32,
    width: f32,
    text_size: f32,
    step_size: f32,
    effect_size: f32,
    fill: bool,
    anns: Vec<Ann>,
    undo: Vec<Vec<Ann>>,
    redo: Vec<Vec<Ann>>,
    drawing: Option<Ann>,
    anchor: Pos2,
    text_input: Option<(Pos2, String, bool)>,
}

/// Executa a sobreposição e bloqueia até o usuário concluir.
pub fn run(
    img: Arc<RgbaImage>,
    vs: IRect,
    windows: Vec<WindowInfo>,
    monitors: Vec<IRect>,
    mode: Mode,
    annotate: bool,
) -> Outcome {
    let out = Rc::new(RefCell::new(Outcome::Cancel));
    let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0;
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_position([vs.x as f32 / scale, vs.y as f32 / scale])
            .with_inner_size([vs.w as f32 / scale, vs.h as f32 / scale])
            .with_icon(branding::icon_data(64)),
        centered: false,
        ..Default::default()
    };
    let wins = windows.into_iter().map(|w| w.rect.offset(-vs.x, -vs.y)).collect();
    let mons = monitors.into_iter().map(|m| m.offset(-vs.x, -vs.y)).collect();
    let out2 = out.clone();
    let _ = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            branding::apply_theme(&cc.egui_ctx);
            Ok(Box::new(OverlayApp {
                img,
                tex: None,
                vs,
                windows: wins,
                monitors: mons,
                mode,
                drag_start: None,
                frames: 0,
                out: out2,
                annotate,
                sel: None,
                tool: Tool::Arrow,
                color: PALETTE[0],
                width: 4.0,
                text_size: 24.0,
                step_size: 16.0,
                effect_size: 12.0,
                fill: false,
                anns: Vec::new(),
                undo: Vec::new(),
                redo: Vec::new(),
                drawing: None,
                anchor: Pos2::ZERO,
                text_input: None,
            }))
        }),
    );
    let r = out.borrow().clone();
    r
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn irect_f(r: IRect) -> Rect {
    Rect::from_min_size(Pos2::new(r.x as f32, r.y as f32), egui::vec2(r.w as f32, r.h as f32))
}

impl OverlayApp {
    /// Garante que a janela cubra exatamente a área virtual (pixels físicos), inclusive com DPI misto.
    fn place_window(&mut self) {
        unsafe {
            let title = wide(TITLE);
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if hwnd.is_null() {
                return;
            }
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            let vs = self.vs;
            if r.left != vs.x || r.top != vs.y || r.right - r.left != vs.w || r.bottom - r.top != vs.h {
                SetWindowPos(hwnd, HWND_TOPMOST, vs.x, vs.y, vs.w, vs.h, SWP_SHOWWINDOW);
            }
            if self.frames < 3 {
                SetForegroundWindow(hwnd);
            }
        }
    }

    fn finish(&mut self, ctx: &egui::Context, outcome: Outcome) {
        *self.out.borrow_mut() = outcome;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn finish_annotated(&mut self, ctx: &egui::Context, open_editor: bool) {
        if let Some(rect) = self.sel {
            let mut anns = std::mem::take(&mut self.anns);
            if let Some((pos, text, _)) = self.text_input.take() {
                if !text.trim().is_empty() {
                    anns.push(self.new_ann(Shape::Text(pos, text.trim_end().to_string())));
                }
            }
            let out = if anns.is_empty() && !open_editor {
                Outcome::Region(rect)
            } else {
                Outcome::Annotated { rect, anns, open_editor }
            };
            self.finish(ctx, out);
        }
    }

    fn pixel(&self, x: i32, y: i32) -> [u8; 3] {
        let x = x.clamp(0, self.img.width() as i32 - 1) as u32;
        let y = y.clamp(0, self.img.height() as i32 - 1) as u32;
        let p = self.img.get_pixel(x, y).0;
        [p[0], p[1], p[2]]
    }

    fn new_ann(&self, shape: Shape) -> Ann {
        let size = match self.tool {
            Tool::Text => self.text_size,
            Tool::Step => self.step_size,
            _ => self.effect_size,
        };
        Ann { shape, color: self.color, width: self.width, size, fill: self.fill, preview: None }
    }

    fn next_step(&self) -> u32 {
        self.anns.iter().filter(|a| matches!(a.shape, Shape::Step(..))).count() as u32 + 1
    }

    fn commit(&mut self, ctx: &egui::Context, mut ann: Ann) {
        if let Shape::Pixelate(r) | Shape::Blur(r) = ann.shape {
            let blur = matches!(ann.shape, Shape::Blur(_));
            match render::effect_patch(&self.img, r, blur, ann.size) {
                Some((patch, _)) => {
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [patch.width() as usize, patch.height() as usize],
                        patch.as_raw(),
                    );
                    ann.preview = Some(ctx.load_texture("effect", ci, TextureOptions::NEAREST));
                }
                None => return,
            }
        }
        self.undo.push(self.anns.clone());
        self.redo.clear();
        self.anns.push(ann);
    }

    fn do_undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.anns, s));
        }
    }

    fn do_redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.anns, s));
        }
    }

    fn reset_selection(&mut self) {
        self.sel = None;
        self.anns.clear();
        self.undo.clear();
        self.redo.clear();
        self.drawing = None;
        self.text_input = None;
    }

    /// Barra flutuante com as ferramentas do editor, junto à seleção.
    fn toolbar(&mut self, ctx: &egui::Context, screen: Rect, sel_scr: Rect) {
        const EST_H: f32 = 92.0;
        let pos = if sel_scr.max.y + 8.0 + EST_H < screen.max.y {
            Pos2::new(sel_scr.min.x, sel_scr.max.y + 8.0)
        } else if sel_scr.min.y - 8.0 - EST_H > screen.min.y {
            Pos2::new(sel_scr.min.x, sel_scr.min.y - 8.0 - EST_H)
        } else {
            Pos2::new(sel_scr.min.x + 8.0, sel_scr.min.y + 8.0)
        };
        let mut finish: Option<bool> = None;
        let mut cancel = false;
        let mut reselect = false;
        egui::Area::new(egui::Id::new("live-tools"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .constrain_to(screen)
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(branding::BG_ALT)
                    .stroke(Stroke::new(1.0_f32, PINE))
                    .rounding(8.0)
                    .inner_margin(6.0)
                    .shadow(egui::epaint::Shadow { offset: egui::vec2(0.0, 4.0), blur: 12.0, spread: 0.0, color: Color32::from_black_alpha(140) })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (tool, icon, name) in TOOLS.iter().filter(|(t, _, _)| *t != Tool::Crop) {
                                let selected = self.tool == *tool;
                                let btn = egui::Button::new(RichText::new(*icon).size(16.0).color(if selected { Color32::WHITE } else { Color32::LIGHT_GRAY }))
                                    .min_size(egui::vec2(30.0, 28.0))
                                    .fill(if selected { PINE } else { Color32::TRANSPARENT });
                                if ui.add(btn).on_hover_text(*name).clicked() {
                                    self.tool = *tool;
                                }
                            }
                            ui.separator();
                            if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("↶")).on_hover_text("Desfazer (Ctrl+Z)").clicked() {
                                self.do_undo();
                            }
                            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("↷")).on_hover_text("Refazer (Ctrl+Y)").clicked() {
                                self.do_redo();
                            }
                            ui.separator();
                            if ui.button("↺").on_hover_text("Selecionar outra área (botão direito)").clicked() {
                                reselect = true;
                            }
                            if ui.button("✏ Editor").on_hover_text("Continuar no editor completo").clicked() {
                                finish = Some(true);
                            }
                            if ui.button("✖").on_hover_text("Cancelar (Esc)").clicked() {
                                cancel = true;
                            }
                            if ui.add(branding::primary_button("✔")).on_hover_text("Concluir (Enter)").clicked() {
                                finish = Some(false);
                            }
                        });
                        ui.horizontal(|ui| {
                            for c in PALETTE {
                                let (r, resp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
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
                            let (label, val, range) = match self.tool {
                                Tool::Text => ("Tamanho", &mut self.text_size, 10.0..=96.0),
                                Tool::Step => ("Raio", &mut self.step_size, 8.0..=48.0),
                                Tool::Pixelate => ("Bloco", &mut self.effect_size, 4.0..=40.0),
                                Tool::Blur => ("Intensidade", &mut self.effect_size, 2.0..=30.0),
                                _ => ("Espessura", &mut self.width, 1.0..=24.0),
                            };
                            ui.label(RichText::new(label).size(12.5));
                            ui.add(egui::Slider::new(val, range).integer());
                            if matches!(self.tool, Tool::Rect | Tool::Ellipse) {
                                ui.checkbox(&mut self.fill, "Preencher");
                            }
                        });
                    });
            });
        if reselect {
            self.reset_selection();
        } else if cancel {
            self.finish(ctx, Outcome::Cancel);
        } else if let Some(open_editor) = finish {
            self.finish_annotated(ctx, open_editor);
        }
    }
}

impl eframe::App for OverlayApp {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.place_window();
        self.frames += 1;

        let (iw, ih) = (self.img.width() as f32, self.img.height() as f32);
        if self.tex.is_none() {
            let max = ctx.input(|i| i.max_texture_side) as u32;
            let tex_img = if self.img.width() > max || self.img.height() > max {
                let k = max as f32 / iw.max(ih);
                image::imageops::resize(
                    self.img.as_ref(),
                    ((iw * k) as u32).max(1),
                    ((ih * k) as u32).max(1),
                    image::imageops::FilterType::Triangle,
                )
            } else {
                (*self.img).clone()
            };
            let ci = egui::ColorImage::from_rgba_unmultiplied(
                [tex_img.width() as usize, tex_img.height() as usize],
                tex_img.as_raw(),
            );
            self.tex = Some(ctx.load_texture("screen", ci, TextureOptions::NEAREST));
        }

        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            let rect = ui.max_rect();
            let resp = ui.allocate_rect(rect, Sense::click_and_drag());
            let painter = ui.painter_at(rect);
            let sx = iw / rect.width().max(1.0);
            let sy = ih / rect.height().max(1.0);
            let to_img = |p: Pos2| Pos2::new((p.x - rect.min.x) * sx, (p.y - rect.min.y) * sy);
            let to_scr = |p: Pos2| Pos2::new(rect.min.x + p.x / sx, rect.min.y + p.y / sy);
            let irect_to_scr = |r: IRect| {
                Rect::from_min_max(
                    to_scr(Pos2::new(r.x as f32, r.y as f32)),
                    to_scr(Pos2::new((r.x + r.w) as f32, (r.y + r.h) as f32)),
                )
            };

            if let Some(tex) = &self.tex {
                painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }

            let hover = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(rect.center());
            let hp = to_img(hover);
            let (hx, hy) = (hp.x.floor() as i32, hp.y.floor() as i32);
            let dim = Color32::from_black_alpha(120);
            let dim_outside = |h: Rect| {
                let h = h.intersect(rect);
                painter.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.max.x, h.min.y)), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, h.max.y), rect.max), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, h.min.y), Pos2::new(h.min.x, h.max.y)), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(Pos2::new(h.max.x, h.min.y), Pos2::new(rect.max.x, h.max.y)), 0.0, dim);
            };
            let size_label = |h: Rect, w: i32, hgt: i32| {
                let label = format!("{w} × {hgt}");
                let lp = Pos2::new(h.min.x, (h.min.y - 6.0).max(rect.min.y + 18.0));
                let gr = painter.text(lp, Align2::LEFT_BOTTOM, &label, FontId::proportional(14.0), Color32::TRANSPARENT);
                painter.rect_filled(gr.expand(4.0), 4.0, Color32::from_black_alpha(200));
                painter.text(lp, Align2::LEFT_BOTTOM, &label, FontId::proportional(14.0), MINT);
            };

            // ───────── Fase 2: anotação ao vivo sobre a seleção ─────────
            if let Some(sel) = self.sel {
                let sel_f = irect_f(sel);
                let sel_scr = irect_to_scr(sel);
                dim_outside(sel_scr);

                let zoom = 1.0 / sx;
                let preview = self.drawing.clone();
                let clip = painter.with_clip_rect(sel_scr);
                for ann in self.anns.iter().chain(preview.iter()) {
                    editor::paint_ann(&clip, ann, &to_scr, zoom);
                }
                painter.rect_stroke(sel_scr, 0.0, Stroke::new(2.0_f32, PINE_LIGHT));
                size_label(sel_scr, sel.w, sel.h);

                let clampi = |p: Pos2| p.clamp(sel_f.min, sel_f.max);
                let ip = resp.interact_pointer_pos().or(resp.hover_pos()).map(|p| clampi(to_img(p)));

                if resp.drag_started_by(PointerButton::Primary) {
                    if let Some(p) = ip {
                        let origin = ctx.input(|i| i.pointer.press_origin()).map(|o| clampi(to_img(o))).unwrap_or(p);
                        let shape = match self.tool {
                            Tool::Pen => Some(Shape::Pen(vec![origin, p])),
                            Tool::Line => Some(Shape::Line(origin, p)),
                            Tool::Arrow => Some(Shape::Arrow(origin, p)),
                            Tool::Rect => Some(Shape::Rect(Rect::from_two_pos(origin, p))),
                            Tool::Ellipse => Some(Shape::Ellipse(Rect::from_two_pos(origin, p))),
                            Tool::Highlight => Some(Shape::Highlight(Rect::from_two_pos(origin, p))),
                            Tool::Pixelate => Some(Shape::Pixelate(Rect::from_two_pos(origin, p))),
                            Tool::Blur => Some(Shape::Blur(Rect::from_two_pos(origin, p))),
                            Tool::Text | Tool::Step | Tool::Crop => None,
                        };
                        self.drawing = shape.map(|s| self.new_ann(s));
                        self.anchor = origin;
                    }
                } else if resp.dragged_by(PointerButton::Primary) {
                    if let (Some(p), Some(d)) = (ip, self.drawing.as_mut()) {
                        editor::update_shape(&mut d.shape, self.anchor, p);
                    }
                }
                if resp.drag_stopped() {
                    if let Some(d) = self.drawing.take() {
                        if !editor::is_degenerate(&d.shape) {
                            self.commit(ctx, d);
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
                                        let ann = self.new_ann(Shape::Text(pos, text.trim_end().to_string()));
                                        self.commit(ctx, ann);
                                    }
                                }
                                self.text_input = Some((p, String::new(), true));
                            }
                            _ => {}
                        }
                    }
                }
                if resp.secondary_clicked() {
                    self.reset_selection();
                    return;
                }

                // Caixa de texto
                if let Some((pos, mut text, first)) = self.text_input.take() {
                    let mut commit = false;
                    let mut cancel = false;
                    egui::Area::new(egui::Id::new("live-text")).fixed_pos(to_scr(pos)).order(egui::Order::Foreground).show(ctx, |ui| {
                        let r = ui.add(
                            egui::TextEdit::multiline(&mut text)
                                .font(FontId::proportional((self.text_size * zoom).max(10.0)))
                                .text_color(self.color)
                                .desired_width(280.0)
                                .desired_rows(1)
                                .hint_text("Digite… (Ctrl+Enter confirma)"),
                        );
                        if first {
                            r.request_focus();
                        }
                        let (ce, esc) = ui.input(|i| (i.modifiers.command && i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
                        if esc {
                            cancel = true;
                        } else if ce || (r.lost_focus() && !first) {
                            commit = true;
                        }
                    });
                    if commit {
                        let t = text.trim_end().to_string();
                        if !t.is_empty() {
                            let ann = self.new_ann(Shape::Text(pos, t));
                            self.commit(ctx, ann);
                        }
                    } else if !cancel {
                        self.text_input = Some((pos, text, false));
                    }
                } else {
                    // Atalhos (fora da edição de texto)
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
                    let (esc, enter) = ctx.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
                    if esc {
                        if self.drawing.take().is_none() {
                            self.finish(ctx, Outcome::Cancel);
                            return;
                        }
                    }
                    if enter {
                        self.finish_annotated(ctx, false);
                        return;
                    }
                }

                if resp.hovered() {
                    ctx.set_cursor_icon(if self.tool == Tool::Text { egui::CursorIcon::Text } else { egui::CursorIcon::Crosshair });
                }
                self.toolbar(ctx, rect, sel_scr);
                return;
            }

            // ───────── Fase 1: seleção ─────────
            let (esc, key_c, enter) = ctx.input(|i| {
                (i.key_pressed(Key::Escape), i.key_pressed(Key::C), i.key_pressed(Key::Enter))
            });
            if esc {
                self.finish(ctx, Outcome::Cancel);
                return;
            }
            if key_c {
                let c = self.pixel(hx, hy);
                self.finish(ctx, Outcome::Color(c));
                return;
            }

            let hovered_window = self.windows.iter().find(|w| w.contains(hx, hy)).copied();
            let hovered_monitor = self.monitors.iter().find(|m| m.contains(hx, hy)).copied();
            let snap = hovered_window.or(hovered_monitor);

            if enter && self.mode == Mode::Region {
                if let Some(m) = hovered_monitor {
                    self.finish(ctx, Outcome::Region(m));
                    return;
                }
            }

            let (pressed, released, secondary) = ctx.input(|i| {
                (i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.secondary_clicked())
            });
            if secondary {
                if self.drag_start.is_some() {
                    self.drag_start = None;
                } else {
                    self.finish(ctx, Outcome::Cancel);
                    return;
                }
            }
            if self.mode == Mode::ColorPicker {
                if pressed {
                    let c = self.pixel(hx, hy);
                    self.finish(ctx, Outcome::Color(c));
                    return;
                }
            } else {
                if pressed && resp.hovered() {
                    self.drag_start = Some(hp);
                }
                if released {
                    if let Some(start) = self.drag_start.take() {
                        let r = Rect::from_two_pos(start, hp);
                        let sel = if r.width() < 4.0 && r.height() < 4.0 {
                            snap
                        } else {
                            let x0 = r.min.x.floor().max(0.0) as i32;
                            let y0 = r.min.y.floor().max(0.0) as i32;
                            let x1 = r.max.x.ceil().min(iw) as i32;
                            let y1 = r.max.y.ceil().min(ih) as i32;
                            Some(IRect::new(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)))
                        };
                        if let Some(sel) = sel {
                            if self.annotate {
                                self.sel = Some(sel);
                                ctx.request_repaint();
                            } else {
                                self.finish(ctx, Outcome::Region(sel));
                            }
                            return;
                        }
                    }
                }
            }

            let highlight: Option<Rect> = match (self.mode, self.drag_start) {
                (Mode::Region, Some(start)) => Some(Rect::from_two_pos(to_scr(start), hover)),
                (Mode::Region, None) => snap.map(irect_to_scr),
                _ => None,
            };
            match highlight {
                Some(h) => {
                    dim_outside(h);
                    let stroke_col = if self.drag_start.is_some() { PINE_LIGHT } else { GOLD };
                    painter.rect_stroke(h.intersect(rect), 0.0, Stroke::new(2.0_f32, stroke_col));
                    size_label(h.intersect(rect), (h.width() * sx).round() as i32, (h.height() * sy).round() as i32);
                }
                None => {
                    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(if self.mode == Mode::ColorPicker { 0 } else { 60 }));
                }
            }

            // Mira
            let cross = Stroke::new(1.0_f32, Color32::from_white_alpha(90));
            painter.line_segment([Pos2::new(rect.min.x, hover.y), Pos2::new(rect.max.x, hover.y)], cross);
            painter.line_segment([Pos2::new(hover.x, rect.min.y), Pos2::new(hover.x, rect.max.y)], cross);

            // Lupa + informações
            const CELLS: f32 = 15.0;
            const ZOOM_PX: f32 = 9.0;
            let size = CELLS * ZOOM_PX;
            let info_h = 62.0;
            let mut pos = hover + egui::vec2(24.0, 24.0);
            if pos.x + size > rect.max.x {
                pos.x = hover.x - 24.0 - size;
            }
            if pos.y + size + info_h > rect.max.y {
                pos.y = hover.y - 24.0 - size - info_h;
            }
            let mag = Rect::from_min_size(pos, egui::vec2(size, size));
            if let Some(tex) = &self.tex {
                let half = (CELLS / 2.0).floor();
                let uv = Rect::from_min_max(
                    Pos2::new((hx as f32 - half) / iw, (hy as f32 - half) / ih),
                    Pos2::new((hx as f32 - half + CELLS) / iw, (hy as f32 - half + CELLS) / ih),
                );
                painter.rect_filled(mag, 0.0, Color32::BLACK);
                painter.image(tex.id(), mag, uv, Color32::WHITE);
                let c = mag.min + egui::vec2(half * ZOOM_PX, half * ZOOM_PX);
                painter.rect_stroke(Rect::from_min_size(c, egui::vec2(ZOOM_PX, ZOOM_PX)), 0.0, Stroke::new(1.5_f32, Color32::WHITE));
                painter.rect_stroke(mag, 0.0, Stroke::new(2.0_f32, PINE_LIGHT));
            }
            let [r, g, b] = self.pixel(hx, hy);
            let info = Rect::from_min_size(Pos2::new(mag.min.x, mag.max.y), egui::vec2(size, info_h));
            painter.rect_filled(info, 0.0, Color32::from_rgba_unmultiplied(10, 16, 13, 235));
            painter.rect_filled(
                Rect::from_min_size(info.min + egui::vec2(6.0, 6.0), egui::vec2(16.0, 16.0)),
                2.0,
                Color32::from_rgb(r, g, b),
            );
            painter.text(info.min + egui::vec2(28.0, 5.0), Align2::LEFT_TOP, format!("#{r:02X}{g:02X}{b:02X}"), FontId::monospace(13.0), MINT);
            painter.text(info.min + egui::vec2(6.0, 26.0), Align2::LEFT_TOP, format!("X {}  Y {}", hx + self.vs.x, hy + self.vs.y), FontId::monospace(12.0), Color32::LIGHT_GRAY);
            let hint = if self.mode == Mode::ColorPicker { "Clique: copiar cor · Esc" } else { "Arraste ou clique · C cor · Esc" };
            painter.text(info.min + egui::vec2(6.0, 44.0), Align2::LEFT_TOP, hint, FontId::proportional(11.0), PINE_LIGHT);
        });

        ctx.request_repaint();
    }
}
