//! Janela com o texto extraído (OCR ou QR code): revisar, copiar, abrir ou encurtar o link.

use crate::{
    app::{set_clipboard_text, Core},
    branding::{self, MINT, PINE_LIGHT},
    upload::is_web_url,
};
use eframe::egui::{self, RichText};
use std::{cell::RefCell, rc::Rc};

struct TextApp {
    core: Rc<RefCell<Core>>,
    title: String,
    text: String,
    note: String,
}

/// Mostra o texto (já copiado) e bloqueia até fechar.
pub fn run(core: Rc<RefCell<Core>>, title: &str, text: String) {
    let title = title.to_string();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("{title} — PineShot"))
            .with_inner_size([560.0, 360.0])
            .with_min_inner_size([380.0, 220.0])
            .with_icon(branding::icon_data(64)),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "PineShot Texto",
        options,
        Box::new(move |cc| {
            branding::apply_theme(&cc.egui_ctx);
            Ok(Box::new(TextApp { core, title, text, note: "Copiado para a área de transferência.".into() }))
        }),
    );
}

impl eframe::App for TextApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Outro atalho acionado: fecha para o laço principal atender.
        let pending = {
            let mut c = self.core.borrow_mut();
            c.poll();
            !c.queue.is_empty()
        };
        if pending || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Nunca abrimos o link sozinhos: o endereço fica à vista e a decisão é do usuário.
        let link = self.text.lines().map(str::trim).find(|l| is_web_url(l)).map(str::to_string);

        egui::TopBottomPanel::bottom("acoes")
            .frame(egui::Frame::default().fill(branding::BG_ALT).inner_margin(10.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(branding::primary_button("Copiar")).clicked() {
                        set_clipboard_text(&self.text);
                        self.note = "Copiado para a área de transferência.".into();
                    }
                    if let Some(l) = &link {
                        if ui.button("Abrir link").on_hover_text(l).clicked() {
                            let _ = open::that(l);
                        }
                        if ui.button("Encurtar link").on_hover_text("Envia o link ao encurtador configurado").clicked() {
                            self.core.borrow_mut().shorten(l);
                            self.note.clear();
                        }
                    }
                    let c = self.core.borrow();
                    let note = if self.note.is_empty() { &c.status } else { &self.note };
                    ui.label(RichText::new(note).size(12.5).color(PINE_LIGHT));
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(branding::BG).inner_margin(14.0))
            .show(ctx, |ui| {
                ui.label(RichText::new(&self.title).font(branding::heading_font(18.0)).color(MINT));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_sized(ui.available_size(), egui::TextEdit::multiline(&mut self.text));
                });
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}
