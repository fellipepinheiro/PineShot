//! Janela principal: início, histórico, configurações e sobre.

use crate::{
    branding::{self, GOLD, MINT, PINE_LIGHT},
    audio::AudioSource,
    config::{self, AfterCapture, ImageFormat, ShortenerChoice, UploaderChoice},
    app::{set_clipboard_text, Command, Core},
    upload::CustomUploader,
    workflow::{Action, Workflow},
};
use eframe::egui::{self, Color32, RichText, TextureHandle, TextureOptions};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Home,
    History,
    Settings,
    About,
}

#[derive(PartialEq, Clone, Copy)]
enum SettingsTab {
    General,
    AfterCapture,
    Files,
    Hotkeys,
    Workflows,
    Upload,
    Shortener,
}

struct MainApp {
    core: Rc<RefCell<Core>>,
    tab: Tab,
    stab: SettingsTab,
    logo: Option<TextureHandle>,
    logo_big: Option<TextureHandle>,
    thumbs: HashMap<u64, Option<TextureHandle>>,
    filter: String,
    /// Idiomas de OCR instalados (consultados ao abrir as configurações).
    ocr_langs: Option<Vec<String>>,
}

/// Mostra a janela principal; retorna quando ela é fechada.
pub fn run(core: Rc<RefCell<Core>>) {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PineShot — Pinheiro Soluções")
            .with_inner_size([880.0, 600.0])
            .with_min_inner_size([680.0, 460.0])
            .with_icon(branding::icon_data(64)),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "PineShot",
        options,
        Box::new(move |cc| {
            branding::apply_theme(&cc.egui_ctx);
            Ok(Box::new(MainApp {
                core,
                tab: Tab::Home,
                stab: SettingsTab::General,
                logo: None,
                logo_big: None,
                thumbs: HashMap::new(),
                filter: String::new(),
                ocr_langs: None,
            }))
        }),
    );
}

thread_local! { static BTN_W: std::cell::Cell<f32> = const { std::cell::Cell::new(300.0) }; }

fn big_button(ui: &mut egui::Ui, icon: &str, title: &str, sub: &str) -> bool {
    let w = BTN_W.with(|c| c.get());
    let btn = egui::Button::new(
        RichText::new(format!("{icon}  {title}\n"))
            .font(branding::heading_font(16.0))
            .color(MINT)
            .append_sub(sub),
    )
    .min_size(egui::vec2(w, 58.0))
    .wrap_mode(egui::TextWrapMode::Extend);
    ui.add(btn).clicked()
}

trait AppendSub {
    fn append_sub(self, sub: &str) -> egui::WidgetText;
}
impl AppendSub for RichText {
    fn append_sub(self, sub: &str) -> egui::WidgetText {
        let mut job = egui::text::LayoutJob::default();
        let style = egui::Style::default();
        self.append_to(&mut job, &style, egui::FontSelection::Default, egui::Align::LEFT);
        RichText::new(sub).size(12.5).color(Color32::from_gray(170)).append_to(
            &mut job,
            &style,
            egui::FontSelection::Default,
            egui::Align::LEFT,
        );
        job.into()
    }
}

impl MainApp {
    fn request(&mut self, ctx: &egui::Context, cmd: Command) {
        let mut core = self.core.borrow_mut();
        core.queue.push_back(cmd);
        drop(core);
        let _ = ctx;
    }

    fn home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.home_content(ui, ctx));
    }

    fn home_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let w = ((ui.available_width() - 12.0) / 2.0).clamp(220.0, 420.0);
        BTN_W.with(|c| c.set(w));
        ui.add_space(6.0);
        ui.label(RichText::new("Capturar").font(branding::heading_font(18.0)).color(PINE_LIGHT));
        let hk = self.core.borrow().settings.hotkeys.clone();
        let sub = |s: &str| if s.trim().is_empty() { "sem atalho".to_string() } else { s.to_string() };
        egui::Grid::new("home-grid").num_columns(2).spacing([12.0, 12.0]).show(ui, |ui| {
            if big_button(ui, "▣", "Região", &sub(&hk.region)) {
                self.request(ctx, Command::CaptureRegion);
            }
            if big_button(ui, "🖵", "Tela inteira", &sub(&hk.fullscreen)) {
                self.request(ctx, Command::CaptureFullscreen);
            }
            ui.end_row();
            if big_button(ui, "🗖", "Janela ativa", &sub(&hk.active_window)) {
                self.request(ctx, Command::CaptureActiveWindow);
            }
            if big_button(ui, "🖥", "Monitor atual", &sub(&hk.monitor)) {
                self.request(ctx, Command::CaptureMonitor);
            }
            ui.end_row();
            if big_button(ui, "⬇", "Com rolagem", &format!("{} · Esc encerra", sub(&hk.scroll))) {
                self.request(ctx, Command::CaptureScroll);
            }
            ui.end_row();
        });
        let flows: Vec<(u64, String, String)> = self
            .core
            .borrow()
            .settings
            .workflows
            .iter()
            .map(|w| (w.id, w.name.clone(), format!("{} · {}", w.action.label(), sub(&w.hotkey))))
            .collect();
        if !flows.is_empty() {
            ui.add_space(14.0);
            ui.label(RichText::new("Fluxos de trabalho").font(branding::heading_font(18.0)).color(PINE_LIGHT));
            egui::Grid::new("flow-grid").num_columns(2).spacing([12.0, 12.0]).show(ui, |ui| {
                for (i, (id, name, desc)) in flows.iter().enumerate() {
                    if big_button(ui, "▶", name, desc) {
                        self.request(ctx, Command::Workflow(*id));
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        }
        ui.add_space(14.0);
        ui.label(RichText::new("Gravar tela").font(branding::heading_font(18.0)).color(PINE_LIGHT));
        egui::Grid::new("rec-grid").num_columns(2).spacing([12.0, 12.0]).show(ui, |ui| {
            if big_button(ui, "⏺", "Vídeo MP4", &sub(&hk.record_video)) {
                self.request(ctx, Command::RecordVideo);
            }
            if big_button(ui, "🎞", "GIF animado", &sub(&hk.record_gif)) {
                self.request(ctx, Command::RecordGif);
            }
            ui.end_row();
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Áudio do MP4:");
            let mut core = self.core.borrow_mut();
            if audio_combo(ui, &mut core.settings.audio, "home-audio") {
                core.settings.save();
            }
        });
        ui.add_space(14.0);
        ui.label(RichText::new("Ferramentas").font(branding::heading_font(18.0)).color(PINE_LIGHT));
        egui::Grid::new("tools-grid").num_columns(2).spacing([12.0, 12.0]).show(ui, |ui| {
            if big_button(ui, "🔎", "Copiar texto (OCR)", "reconhece o texto de uma área da tela") {
                self.request(ctx, Command::Ocr);
            }
            if big_button(ui, "🔳", "Ler QR code", "lê os códigos de uma área da tela") {
                self.request(ctx, Command::ReadQr);
            }
            ui.end_row();
            if big_button(ui, "🔗", "Encurtar link", "encurta o link que você copiou") {
                self.core.borrow_mut().shorten_clipboard();
            }
            if big_button(ui, "🎨", "Seletor de cor", "copia o #HEX de qualquer pixel") {
                self.request(ctx, Command::ColorPicker);
            }
            ui.end_row();
            if big_button(ui, "✏", "Abrir no editor…", "anote uma imagem existente") {
                self.request(ctx, Command::EditImage(None));
            }
            if big_button(ui, "⬆", "Enviar arquivo…", "upload para o destino configurado") {
                self.request(ctx, Command::UploadFile(None));
            }
            ui.end_row();
            if big_button(ui, "🗁", "Pasta de capturas", "abre no Explorer") {
                self.request(ctx, Command::OpenFolder);
            }
            ui.end_row();
        });

        ui.add_space(14.0);
        let core = self.core.borrow();
        let a = &core.settings.after;
        let mut steps = Vec::new();
        if a.open_editor { steps.push("abrir editor"); }
        if a.save_file { steps.push("salvar"); }
        if a.copy_image { steps.push("copiar imagem"); }
        if a.upload { steps.push("enviar"); }
        if a.upload && a.shorten_url { steps.push("encurtar link"); }
        if a.upload && a.copy_url { steps.push("copiar link"); }
        ui.label(RichText::new(format!("Após a captura: {}", if steps.is_empty() { "nada".into() } else { steps.join(" → ") })).weak());
    }

    fn history(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label("Filtrar:");
            ui.text_edit_singleline(&mut self.filter);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Limpar histórico").clicked() {
                    self.core.borrow_mut().history.clear();
                    self.thumbs.clear();
                }
            });
        });
        ui.separator();

        let items: Vec<_> = {
            let core = self.core.borrow();
            let f = self.filter.to_lowercase();
            core.history
                .items
                .iter()
                .filter(|i| {
                    f.is_empty()
                        || i.time.to_lowercase().contains(&f)
                        || i.kind.to_lowercase().contains(&f)
                        || i.short_url.as_deref().unwrap_or("").to_lowercase().contains(&f)
                        || i.url.as_deref().unwrap_or("").to_lowercase().contains(&f)
                        || i.file_path.as_ref().map(|p| p.display().to_string().to_lowercase().contains(&f)).unwrap_or(false)
                })
                .cloned()
                .collect()
        };
        if items.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("Nenhuma captura ainda.").weak()));
            return;
        }

        let mut loads = 0;
        let mut remove: Option<u64> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for item in items.iter().take(300) {
                egui::Frame::group(ui.style()).fill(branding::BG_ALT).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        // Miniatura (carregada aos poucos)
                        let thumb = match self.thumbs.get(&item.id) {
                            Some(t) => t.clone(),
                            None if loads < 3 => {
                                loads += 1;
                                let t = item.file_path.as_ref().and_then(|p| image::open(p).ok()).map(|img| {
                                    let th = img.thumbnail(128, 80).to_rgba8();
                                    let ci = egui::ColorImage::from_rgba_unmultiplied([th.width() as usize, th.height() as usize], th.as_raw());
                                    ctx.load_texture(format!("thumb-{}", item.id), ci, TextureOptions::LINEAR)
                                });
                                self.thumbs.insert(item.id, t.clone());
                                t
                            }
                            None => {
                                ctx.request_repaint();
                                None
                            }
                        };
                        let (r, _) = ui.allocate_exact_size(egui::vec2(128.0, 80.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 4.0, branding::BG_DEEP);
                        if let Some(t) = thumb {
                            let s = t.size_vec2();
                            let fit = egui::Rect::from_center_size(r.center(), s * (128.0 / s.x).min(80.0 / s.y));
                            ui.painter().image(t.id(), fit, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        } else {
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "—", egui::FontId::proportional(18.0), Color32::GRAY);
                        }

                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&item.kind).strong().color(MINT));
                                ui.label(RichText::new(&item.time).weak());
                                if item.width > 0 {
                                    ui.label(RichText::new(format!("{}×{}", item.width, item.height)).weak());
                                }
                            });
                            if let Some(p) = &item.file_path {
                                ui.label(RichText::new(p.display().to_string()).size(12.0));
                            }
                            for u in [&item.short_url, &item.url].into_iter().flatten() {
                                ui.hyperlink_to(RichText::new(u).size(12.5), u);
                            }
                            ui.horizontal(|ui| {
                                if let Some(p) = &item.file_path {
                                    if ui.small_button("Abrir").clicked() {
                                        let _ = open::that(p);
                                    }
                                    if ui.small_button("Mostrar na pasta").clicked() {
                                        let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
                                    }
                                    if ui.small_button("Editar").clicked() {
                                        self.request(ctx, Command::EditImage(Some(p.clone())));
                                    }
                                    if ui.small_button("Enviar").clicked() {
                                        self.request(ctx, Command::UploadFile(Some(p.clone())));
                                    }
                                    if ui.small_button("Copiar caminho").clicked() {
                                        set_clipboard_text(&p.display().to_string());
                                    }
                                }
                                if let Some(u) = item.short_url.as_ref().or(item.url.as_ref()) {
                                    if ui.small_button("Copiar link").clicked() {
                                        set_clipboard_text(u);
                                    }
                                }
                                if let Some(d) = &item.deletion_url {
                                    if ui.small_button("Link de exclusão").on_hover_text(d).clicked() {
                                        let _ = open::that(d);
                                    }
                                }
                                if ui.small_button("Remover").on_hover_text("Remove do histórico (o arquivo é mantido)").clicked() {
                                    remove = Some(item.id);
                                }
                            });
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });
        if let Some(id) = remove {
            self.core.borrow_mut().history.remove(id);
            self.thumbs.remove(&id);
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (t, name) in [
                (SettingsTab::General, "Geral"),
                (SettingsTab::AfterCapture, "Após a captura"),
                (SettingsTab::Files, "Arquivos"),
                (SettingsTab::Hotkeys, "Atalhos"),
                (SettingsTab::Workflows, "Fluxos"),
                (SettingsTab::Upload, "Upload"),
                (SettingsTab::Shortener, "Encurtador"),
            ] {
                ui.selectable_value(&mut self.stab, t, name);
            }
        });
        ui.separator();

        let ocr_langs = self.ocr_langs.get_or_insert_with(crate::ocr::languages).clone();
        let mut core = self.core.borrow_mut();
        let mut changed = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            match self.stab {
                SettingsTab::General => {
                    let s = &mut core.settings;
                    changed |= ui.checkbox(&mut s.open_main_on_start, "Abrir esta janela ao iniciar").changed();
                    let r = ui.checkbox(
                        &mut s.start_with_windows,
                        if cfg!(windows) { "Iniciar com o Windows (minimizado na bandeja)" } else { "Iniciar com a sessão" },
                    );
                    if r.changed() {
                        changed = true;
                        if let Err(e) = config::set_start_with_windows(s.start_with_windows) {
                            core.status = format!("Não foi possível alterar a inicialização: {e}");
                        }
                    }
                    let s = &mut core.settings;
                    changed |= ui.checkbox(&mut s.include_cursor, "Incluir o cursor do mouse nas capturas e gravações").changed();
                    changed |= ui
                        .checkbox(&mut s.region_annotate, "Ferramentas de anotação ao vivo ao selecionar uma região")
                        .on_hover_text("Após selecionar, a barra do editor aparece sobre a área: desenhe e confirme com Enter.")
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label("Quadros por segundo — MP4:");
                        changed |= ui.add(egui::Slider::new(&mut s.video_fps, 5..=60)).changed();
                        ui.label("GIF:");
                        changed |= ui.add(egui::Slider::new(&mut s.gif_fps, 2..=30)).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Áudio na gravação MP4:");
                        changed |= audio_combo(ui, &mut s.audio, "cfg-audio");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Idioma do OCR:");
                        let auto = "Automático";
                        let cur = if s.ocr_language.is_empty() { auto.to_string() } else { s.ocr_language.clone() };
                        egui::ComboBox::from_id_salt("ocr-lang").selected_text(cur).show_ui(ui, |ui| {
                            changed |= ui.selectable_value(&mut s.ocr_language, String::new(), auto).changed();
                            for l in &ocr_langs {
                                changed |= ui.selectable_value(&mut s.ocr_language, l.clone(), l).changed();
                            }
                        });
                        if ocr_langs.is_empty() {
                            ui.label(RichText::new("nenhum idioma de OCR instalado").weak());
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Atraso antes de capturar:");
                        changed |= ui.add(egui::Slider::new(&mut s.capture_delay_secs, 0.0..=10.0).step_by(0.5).suffix(" s")).changed();
                    });
                    changed |= ui.checkbox(&mut s.after.notify, "Mostrar notificações do Windows").changed();
                }
                SettingsTab::AfterCapture => {
                    let a = &mut core.settings.after;
                    ui.label(RichText::new("Tarefas executadas automaticamente após cada captura:").weak());
                    ui.add_space(4.0);
                    changed |= after_editor(ui, a, false);
                }
                SettingsTab::Files => {
                    let s = &mut core.settings;
                    ui.horizontal(|ui| {
                        ui.label("Pasta:");
                        let mut folder = s.save_folder.display().to_string();
                        if ui.add(egui::TextEdit::singleline(&mut folder).desired_width(420.0)).changed() {
                            s.save_folder = folder.into();
                            changed = true;
                        }
                        if ui.button("Escolher…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().set_directory(&s.save_folder).pick_folder() {
                                s.save_folder = p;
                                changed = true;
                            }
                        }
                        if ui.button("Abrir").clicked() {
                            let _ = std::fs::create_dir_all(&s.save_folder);
                            let _ = open::that(&s.save_folder);
                        }
                    });
                    changed |= ui.checkbox(&mut s.monthly_subfolder, "Criar subpasta por mês (AAAA-MM)").changed();
                    ui.horizontal(|ui| {
                        ui.label("Nome do arquivo:");
                        changed |= ui.add(egui::TextEdit::singleline(&mut s.filename_pattern).desired_width(300.0)).changed();
                    });
                    ui.label(RichText::new(format!("Exemplo: {}.{}  ·  use %Y %m %d %H %M %S", config::render_pattern(&s.filename_pattern), s.image_format.ext())).weak().size(12.5));
                    ui.horizontal(|ui| {
                        ui.label("Formato:");
                        changed |= ui.radio_value(&mut s.image_format, ImageFormat::Png, "PNG").changed();
                        changed |= ui.radio_value(&mut s.image_format, ImageFormat::Jpeg, "JPEG").changed();
                        if s.image_format == ImageFormat::Jpeg {
                            ui.label("Qualidade:");
                            changed |= ui.add(egui::Slider::new(&mut s.jpeg_quality, 30..=100)).changed();
                        }
                    });
                }
                SettingsTab::Hotkeys => {
                    ui.label(RichText::new("Exemplos: Ctrl+PrintScreen, Alt+Shift+KeyS, Ctrl+Shift+Digit4. Deixe vazio para desativar.").weak());
                    ui.add_space(4.0);
                    let h = &mut core.settings.hotkeys;
                    egui::Grid::new("hk").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        for (label, val) in [
                            ("Capturar região", &mut h.region),
                            ("Tela inteira", &mut h.fullscreen),
                            ("Janela ativa", &mut h.active_window),
                            ("Monitor atual", &mut h.monitor),
                            ("Seletor de cor", &mut h.color_picker),
                            ("Gravar vídeo (MP4)", &mut h.record_video),
                            ("Gravar GIF", &mut h.record_gif),
                            ("Captura com rolagem", &mut h.scroll),
                            ("Copiar texto (OCR)", &mut h.ocr),
                            ("Ler QR code", &mut h.qr),
                            ("Encurtar link copiado", &mut h.shorten),
                        ] {
                            ui.label(label);
                            changed |= ui.add(egui::TextEdit::singleline(val).desired_width(260.0)).changed();
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    if ui.add(branding::primary_button("Aplicar atalhos")).clicked() {
                        core.apply_hotkeys();
                        core.settings.save();
                    }
                    ui.add_space(6.0);
                    for (name, res) in &core.hotkey_status {
                        match res {
                            Ok(()) => ui.label(RichText::new(format!("✔ {name}")).color(PINE_LIGHT)),
                            Err(e) => ui.label(RichText::new(format!("✖ {name} — {e}")).color(Color32::from_rgb(0xE5, 0x73, 0x73))),
                        };
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Dica: no Windows 11, desative “Usar a tecla Print Screen para abrir a captura de tela” em Configurações › Acessibilidade › Teclado para liberar a tecla PrintScreen.").weak().size(12.5));
                }
                SettingsTab::Workflows => {
                    ui.label(RichText::new("Cada fluxo tem ação, atalho e tarefas próprias. Ele aparece na tela inicial e no menu da bandeja.").weak());
                    ui.add_space(4.0);
                    let mut flows_changed = false;
                    let s = &mut core.settings;
                    if ui.add(branding::primary_button("Novo fluxo")).clicked() {
                        let id = s.workflows.iter().map(|w| w.id).max().unwrap_or(0) + 1;
                        s.workflows.push(Workflow { id, name: format!("Fluxo {id}"), after: s.after.clone(), ..Default::default() });
                        flows_changed = true;
                    }
                    let names: Vec<String> = s.custom_uploaders.iter().map(|u| u.name.clone()).collect();
                    let mut delete = None;
                    for (i, w) in s.workflows.iter_mut().enumerate() {
                        ui.add_space(4.0);
                        egui::Frame::group(ui.style()).fill(branding::BG_ALT).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            flows_changed |= workflow_editor(ui, w, &names);
                            if ui.small_button("Excluir fluxo").clicked() {
                                delete = Some(i);
                            }
                        });
                    }
                    if let Some(i) = delete {
                        s.workflows.remove(i);
                        core.apply_hotkeys(); // libera o atalho do fluxo excluído
                        flows_changed = true;
                    }
                    if flows_changed {
                        core.refresh_tray();
                        changed = true;
                    }
                    if !core.settings.workflows.is_empty() {
                        ui.add_space(6.0);
                        if ui.add(branding::primary_button("Aplicar atalhos")).clicked() {
                            core.apply_hotkeys();
                        }
                        for (name, res) in &core.hotkey_status {
                            if let Err(e) = res {
                                ui.label(RichText::new(format!("✖ {name} — {e}")).color(Color32::from_rgb(0xE5, 0x73, 0x73)));
                            }
                        }
                    }
                }
                SettingsTab::Shortener => {
                    let s = &mut core.settings;
                    ui.horizontal(|ui| {
                        ui.label("Serviço:");
                        egui::ComboBox::from_id_salt("shortener").width(260.0).selected_text(s.shortener.label()).show_ui(ui, |ui| {
                            for o in ShortenerChoice::ALL {
                                changed |= ui.selectable_value(&mut s.shortener, o, o.label()).changed();
                            }
                        });
                    });
                    ui.label(RichText::new("O link é enviado ao serviço escolhido e quem tiver o link curto consegue abri-lo. Não encurte links confidenciais em serviços públicos.").weak().size(12.5));
                    ui.add_space(6.0);
                    changed |= ui.checkbox(&mut s.after.shorten_url, "Encurtar automaticamente o link dos uploads").changed();
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new("Encurtadores personalizados").default_open(s.shortener == ShortenerChoice::Custom).show(ui, |ui| {
                        ui.label(RichText::new("Compatível com .sxcu do tipo URLShortener (YOURLS, Shlink, Kutt…). Use {input} onde vai o link original.").weak().size(12.5));
                        ui.horizontal(|ui| {
                            if ui.button("Importar .sxcu…").clicked() && import_sxcu(&mut s.custom_shorteners, &mut s.active_shortener) {
                                s.shortener = ShortenerChoice::Custom;
                                changed = true;
                            }
                            if ui.button("Adicionar manualmente").clicked() {
                                s.custom_shorteners.push(CustomUploader::new_shortener_template());
                                s.active_shortener = s.custom_shorteners.len() - 1;
                                changed = true;
                            }
                        });
                        changed |= custom_list(ui, &mut s.custom_shorteners, &mut s.active_shortener, "short");
                    });
                    ui.add_space(8.0);
                    if ui.button("Encurtar link copiado").clicked() {
                        core.shorten_clipboard();
                    }
                }
                SettingsTab::Upload => {
                    let s = &mut core.settings;
                    ui.horizontal(|ui| {
                        ui.label("Destino:");
                        egui::ComboBox::from_id_salt("dest")
                            .selected_text(match s.uploader {
                                UploaderChoice::None => "Nenhum".to_string(),
                                UploaderChoice::Imgur => "Imgur".to_string(),
                                UploaderChoice::Custom => s
                                    .custom_uploaders
                                    .get(s.active_custom)
                                    .map(|u| format!("Personalizado: {}", u.name))
                                    .unwrap_or_else(|| "Personalizado".into()),
                            })
                            .show_ui(ui, |ui| {
                                changed |= ui.selectable_value(&mut s.uploader, UploaderChoice::None, "Nenhum").changed();
                                changed |= ui.selectable_value(&mut s.uploader, UploaderChoice::Imgur, "Imgur").changed();
                                changed |= ui.selectable_value(&mut s.uploader, UploaderChoice::Custom, "Personalizado (.sxcu)").changed();
                            });
                    });
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new("Imgur").default_open(s.uploader == UploaderChoice::Imgur).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Client ID:");
                            changed |= ui.add(egui::TextEdit::singleline(&mut s.imgur_client_id).desired_width(260.0)).changed();
                        });
                        ui.hyperlink_to(RichText::new("Registrar um aplicativo no Imgur para obter o Client ID").size(12.5), "https://api.imgur.com/oauth2/addclient");
                    });
                    egui::CollapsingHeader::new("Uploaders personalizados").default_open(s.uploader == UploaderChoice::Custom).show(ui, |ui| {
                        ui.label(RichText::new("Compatível com arquivos .sxcu (Custom Uploader). Use {json:caminho}, {response} e {filename} nos modelos.").weak().size(12.5));
                        ui.horizontal(|ui| {
                            if ui.button("Importar .sxcu…").clicked() {
                                if import_sxcu(&mut s.custom_uploaders, &mut s.active_custom) {
                                    s.uploader = UploaderChoice::Custom;
                                    changed = true;
                                }
                            }
                            if ui.button("Adicionar manualmente").clicked() {
                                s.custom_uploaders.push(CustomUploader::new_template());
                                s.active_custom = s.custom_uploaders.len() - 1;
                                changed = true;
                            }
                        });
                        changed |= custom_list(ui, &mut s.custom_uploaders, &mut s.active_custom, "up");
                    });
                    ui.add_space(8.0);
                    if ui.button("Testar envio").on_hover_text("Envia uma imagem de teste (logo do PineShot)").clicked() {
                        match core.settings.active_uploader() {
                            Some(up) => {
                                let logo = image::RgbaImage::from_raw(128, 128, crate::logo::logo_rgba(128)).unwrap();
                                if let Ok(data) = config::encode_png(&logo) {
                                    let job = core.settings.default_job();
                                    core.start_upload(up, &job, "pineshot-teste.png".into(), data, None);
                                }
                            }
                            None => core.status = "Escolha um destino de upload primeiro.".into(),
                        }
                    }
                }
            }
        });
        if changed {
            core.settings.save();
        }
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            if let Some(l) = &self.logo_big {
                ui.add(egui::Image::new(l).fit_to_exact_size(egui::vec2(128.0, 128.0)));
            }
            ui.add_space(8.0);
            ui.label(RichText::new(branding::APP_NAME).font(branding::heading_font(30.0)).color(MINT));
            ui.label(RichText::new(format!("Versão {}", branding::VERSION)).weak());
            ui.add_space(6.0);
            ui.label(RichText::new(branding::TAGLINE).color(PINE_LIGHT).size(16.0));
            ui.add_space(18.0);
            ui.label("Um produto");
            ui.label(RichText::new(branding::COMPANY).font(branding::heading_font(20.0)).color(GOLD));
            ui.add_space(18.0);
            ui.label(RichText::new("Captura de região, janela, monitor e tela inteira · editor de anotações\nrolagem · gravação com áudio · OCR · QR code · fluxos de trabalho · seletor de cor\nupload para Imgur ou servidores próprios (.sxcu) · histórico").weak());
            ui.add_space(10.0);
            ui.label(RichText::new("Feito em Rust com egui.").weak().size(12.0));
        });
    }
}

/// Lista editável de destinos personalizados (uploaders ou encurtadores).
fn custom_list(ui: &mut egui::Ui, list: &mut Vec<CustomUploader>, active: &mut usize, salt: &'static str) -> bool {
    let mut changed = false;
    let mut delete: Option<usize> = None;
    for i in 0..list.len() {
        let is_active = *active == i;
        egui::Frame::group(ui.style()).fill(branding::BG_ALT).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if ui.radio(is_active, "").clicked() {
                    *active = i;
                    changed = true;
                }
                let u = &mut list[i];
                changed |= ui.add(egui::TextEdit::singleline(&mut u.name).desired_width(180.0)).changed();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Excluir").clicked() {
                        delete = Some(i);
                    }
                });
            });
            let u = &mut list[i];
            egui::CollapsingHeader::new("Detalhes").id_salt((salt, "up", i)).show(ui, |ui| {
                egui::Grid::new((salt, "upg", i)).num_columns(2).show(ui, |ui| {
                    ui.label("Método");
                    changed |= ui.text_edit_singleline(&mut u.request_method).changed();
                    ui.end_row();
                    ui.label("URL de envio");
                    changed |= ui.add(egui::TextEdit::singleline(&mut u.request_url).desired_width(380.0)).changed();
                    ui.end_row();
                    ui.label("Corpo");
                    egui::ComboBox::from_id_salt((salt, "body", i)).selected_text(u.body.clone()).show_ui(ui, |ui| {
                        for b in ["MultipartFormData", "Binary", "FormURLEncoded", "JSON", "None"] {
                            changed |= ui.selectable_value(&mut u.body, b.to_string(), b).changed();
                        }
                    });
                    ui.end_row();
                    ui.label("Campo do arquivo");
                    changed |= ui.text_edit_singleline(&mut u.file_form_name).changed();
                    ui.end_row();
                    ui.label("URL (resultado)");
                    changed |= ui.add(egui::TextEdit::singleline(&mut u.url).desired_width(380.0)).changed();
                    ui.end_row();
                    ui.label("URL de exclusão");
                    changed |= ui.add(egui::TextEdit::singleline(&mut u.deletion_url).desired_width(380.0)).changed();
                    ui.end_row();
                    ui.label("Cabeçalhos");
                    changed |= kv_editor(ui, &mut u.headers, (salt, "h", i));
                    ui.end_row();
                    ui.label("Argumentos");
                    changed |= kv_editor(ui, &mut u.arguments, (salt, "a", i));
                    ui.end_row();
                    ui.label("Parâmetros (query)");
                    changed |= kv_editor(ui, &mut u.parameters, (salt, "p", i));
                    ui.end_row();
                });
                if ui.button("Exportar .sxcu…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{}.sxcu", u.name)).add_filter("Custom uploader", &["sxcu"]).save_file() {
                        if let Ok(json) = serde_json::to_string_pretty(&*u) {
                            let _ = std::fs::write(p, json);
                        }
                    }
                }
            });
        });
    }
    if let Some(i) = delete {
        list.remove(i);
        if *active >= list.len() {
            *active = list.len().saturating_sub(1);
        }
        changed = true;
    }
    changed
}

/// Importa arquivos .sxcu para `list`; devolve se algo foi adicionado.
fn import_sxcu(list: &mut Vec<CustomUploader>, active: &mut usize) -> bool {
    let mut added = false;
    for p in rfd::FileDialog::new().add_filter("Custom uploader", &["sxcu", "json"]).pick_files().unwrap_or_default() {
        match CustomUploader::from_sxcu(&p) {
            Ok(u) => {
                list.push(u);
                *active = list.len() - 1;
                added = true;
            }
            Err(e) => {
                rfd::MessageDialog::new()
                    .set_title("PineShot")
                    .set_description(format!("Não foi possível importar {}:\n{e:#}", p.display()))
                    .show();
            }
        }
    }
    added
}

fn workflow_editor(ui: &mut egui::Ui, w: &mut Workflow, uploaders: &[String]) -> bool {
    let mut changed = false;
    let id = w.id;
    egui::Grid::new(("wf", id)).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label("Nome");
        changed |= ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(260.0)).changed();
        ui.end_row();
        ui.label("Ação");
        egui::ComboBox::from_id_salt(("wf-act", id)).width(220.0).selected_text(w.action.label()).show_ui(ui, |ui| {
            for a in Action::ALL {
                changed |= ui.selectable_value(&mut w.action, a, a.label()).changed();
            }
        });
        ui.end_row();
        ui.label("Atalho");
        changed |= ui.add(egui::TextEdit::singleline(&mut w.hotkey).desired_width(220.0).hint_text("ex.: Ctrl+Alt+Digit1")).changed();
        ui.end_row();
        ui.label("Atraso");
        changed |= ui.add(egui::Slider::new(&mut w.delay_secs, 0.0..=10.0).step_by(0.5).suffix(" s")).changed();
        ui.end_row();
        if w.action == Action::RecordVideo {
            ui.label("Áudio");
            changed |= audio_combo(ui, &mut w.audio, ("wf-audio", id));
            ui.end_row();
        }
        if !w.action.is_text() && w.after.upload {
            ui.label("Destino do upload");
            let text = match w.uploader {
                None => "Padrão das configurações".to_string(),
                Some(UploaderChoice::None) => "Nenhum".into(),
                Some(UploaderChoice::Imgur) => "Imgur".into(),
                Some(UploaderChoice::Custom) => w.custom_uploader.clone(),
            };
            egui::ComboBox::from_id_salt(("wf-up", id)).width(220.0).selected_text(text).show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut w.uploader, None, "Padrão das configurações").changed();
                changed |= ui.selectable_value(&mut w.uploader, Some(UploaderChoice::Imgur), "Imgur").changed();
                for n in uploaders {
                    let on = w.uploader == Some(UploaderChoice::Custom) && w.custom_uploader == *n;
                    if ui.selectable_label(on, n).clicked() {
                        w.uploader = Some(UploaderChoice::Custom);
                        w.custom_uploader = n.clone();
                        changed = true;
                    }
                }
            });
            ui.end_row();
        }
    });
    if !w.action.is_text() {
        changed |= after_editor(ui, &mut w.after, w.action.is_recording());
    }
    changed |= ui.checkbox(&mut w.after.notify, "Mostrar notificação").changed();
    changed
}

fn after_editor(ui: &mut egui::Ui, a: &mut AfterCapture, recording: bool) -> bool {
    let mut changed = false;
    if !recording {
        changed |= ui.checkbox(&mut a.open_editor, "Abrir no editor de anotações").changed();
        changed |= ui.checkbox(&mut a.save_file, "Salvar imagem em arquivo").changed();
    }
    let copy = if recording { "Copiar o caminho do arquivo" } else { "Copiar imagem para a área de transferência" };
    changed |= ui.checkbox(&mut a.copy_image, copy).changed();
    changed |= ui.checkbox(&mut a.upload, "Enviar (upload) para o destino configurado").changed();
    ui.add_enabled_ui(a.upload, |ui| {
        changed |= ui.checkbox(&mut a.shorten_url, "Encurtar o link após o upload").changed();
        changed |= ui.checkbox(&mut a.copy_url, "Copiar o link após o upload").changed();
    });
    changed
}

fn audio_combo(ui: &mut egui::Ui, a: &mut AudioSource, salt: impl std::hash::Hash) -> bool {
    let before = *a;
    egui::ComboBox::from_id_salt(salt).width(170.0).selected_text(a.label()).show_ui(ui, |ui| {
        for o in AudioSource::ALL {
            ui.selectable_value(a, o, o.label());
        }
    });
    *a != before
}

fn kv_editor(ui: &mut egui::Ui, map: &mut std::collections::BTreeMap<String, String>, id: impl std::hash::Hash) -> bool {
    let mut text: String = map.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n");
    let r = ui.add(egui::TextEdit::multiline(&mut text).id_salt(id).desired_rows(2).desired_width(380.0).hint_text("Chave: valor (um por linha)"));
    if r.changed() {
        map.clear();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim();
                if !k.is_empty() {
                    map.insert(k.to_string(), v.trim().to_string());
                }
            }
        }
        true
    } else {
        false
    }
}

impl eframe::App for MainApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.logo.is_none() {
            self.logo = Some(branding::logo_texture(ctx, 64));
            self.logo_big = Some(branding::logo_texture(ctx, 256));
        }

        // Eventos da bandeja / atalhos / uploads
        let close = {
            let mut core = self.core.borrow_mut();
            core.poll();
            core.queue.retain(|c| *c != Command::OpenMain);
            !core.queue.is_empty()
        };
        if close {
            // Fecha para executar a captura/ação; o loop principal reabre a janela depois.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        egui::TopBottomPanel::top("header")
            .frame(egui::Frame::default().fill(branding::BG_ALT).inner_margin(egui::Margin::symmetric(14.0, 10.0)))
            .show(ctx, |ui| {
                if let Some(l) = &self.logo {
                    branding::header(ui, l);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (t, name) in [(Tab::Home, "Início"), (Tab::History, "Histórico"), (Tab::Settings, "Configurações"), (Tab::About, "Sobre")] {
                        ui.selectable_value(&mut self.tab, t, RichText::new(name).size(15.0));
                    }
                });
            });

        egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::default().fill(branding::BG_DEEP).inner_margin(egui::Margin::symmetric(12.0, 6.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let core = self.core.borrow();
                    if core.uploads_in_flight > 0 {
                        ui.spinner();
                    }
                    let st = if core.status.is_empty() { "Pronto. O PineShot continua na bandeja ao fechar esta janela." } else { core.status.as_str() };
                    ui.label(RichText::new(st).size(12.5).color(PINE_LIGHT));
                    drop(core);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Sair do PineShot").clicked() {
                            self.core.borrow_mut().queue.push_back(Command::Exit);
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(branding::BG).inner_margin(egui::Margin::same(16.0)))
            .show(ctx, |ui| match self.tab {
                Tab::Home => self.home(ui, ctx),
                Tab::History => self.history(ui, ctx),
                Tab::Settings => self.settings(ui),
                Tab::About => self.about(ui),
            });

        // Mantém os eventos da bandeja sendo processados enquanto a janela está aberta.
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }
}
