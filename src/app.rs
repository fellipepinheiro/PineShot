//! Estado central do aplicativo: configurações, histórico, bandeja, atalhos globais e uploads.

use crate::{
    branding,
    config::{self, Settings},
    history::{History, HistoryItem},
    upload::{CustomUploader, UploadResult},
};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use image::RgbaImage;
#[cfg(windows)]
use std::collections::HashMap;
use std::{
    collections::VecDeque,
    path::PathBuf,
    str::FromStr,
    sync::mpsc::{channel, Receiver, Sender},
};
#[cfg(windows)]
use tray_icon::{
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
    TrayIcon, TrayIconBuilder, TrayIconEvent,
};

/// Atalhos globais próprios só no Windows. No Linux o Wayland não permite capturar teclas
/// globalmente e, no X11, a thread Xlib do gerenciador derruba a conexão gráfica; lá os
/// atalhos são criados no ambiente (GNOME/KDE) chamando `PineShot --region` etc.
fn hotkeys_supported() -> bool {
    cfg!(windows)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    CaptureRegion,
    CaptureFullscreen,
    CaptureActiveWindow,
    CaptureMonitor,
    ColorPicker,
    RecordVideo,
    RecordGif,
    OpenMain,
    OpenFolder,
    UploadFile(Option<PathBuf>),
    EditImage(Option<PathBuf>),
    Exit,
}

impl Command {
    pub fn is_capture(&self) -> bool {
        matches!(
            self,
            Command::CaptureRegion
                | Command::CaptureFullscreen
                | Command::CaptureActiveWindow
                | Command::CaptureMonitor
                | Command::ColorPicker
                | Command::RecordVideo
                | Command::RecordGif
        )
    }
}

pub struct UploadDone {
    pub history_id: Option<u64>,
    pub result: Result<UploadResult, String>,
}

pub struct Core {
    pub settings: Settings,
    pub history: History,
    pub queue: VecDeque<Command>,
    pub status: String,
    pub hotkey_status: Vec<(String, Result<(), String>)>,
    pub uploads_in_flight: usize,
    hotkeys: Option<GlobalHotKeyManager>,
    registered: Vec<(HotKey, Command)>,
    #[cfg(windows)]
    _tray: Option<TrayIcon>,
    #[cfg(windows)]
    menu_map: HashMap<MenuId, Command>,
    upload_tx: Sender<UploadDone>,
    upload_rx: Receiver<UploadDone>,
}

impl Core {
    pub fn new() -> Self {
        let (upload_tx, upload_rx) = channel();
        let mut core = Self {
            settings: Settings::load(),
            history: History::load(),
            queue: VecDeque::new(),
            status: String::new(),
            hotkey_status: Vec::new(),
            uploads_in_flight: 0,
            hotkeys: if hotkeys_supported() { GlobalHotKeyManager::new().ok() } else { None },
            registered: Vec::new(),
            #[cfg(windows)]
            _tray: None,
            #[cfg(windows)]
            menu_map: HashMap::new(),
            upload_tx,
            upload_rx,
        };
        #[cfg(windows)]
        core.build_tray();
        core.apply_hotkeys();
        core
    }

    #[cfg(windows)]
    fn build_tray(&mut self) {
        let menu = Menu::new();
        let mut add = |label: &str, cmd: Command| {
            let item = MenuItem::new(label, true, None);
            self.menu_map.insert(item.id().clone(), cmd);
            let _ = menu.append(&item);
        };
        add("Capturar região", Command::CaptureRegion);
        add("Capturar tela inteira", Command::CaptureFullscreen);
        add("Capturar janela ativa", Command::CaptureActiveWindow);
        add("Capturar monitor atual", Command::CaptureMonitor);
        add("Gravar vídeo (MP4)", Command::RecordVideo);
        add("Gravar GIF", Command::RecordGif);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let mut add = |label: &str, cmd: Command| {
            let item = MenuItem::new(label, true, None);
            self.menu_map.insert(item.id().clone(), cmd);
            let _ = menu.append(&item);
        };
        add("Seletor de cor", Command::ColorPicker);
        add("Abrir imagem no editor…", Command::EditImage(None));
        add("Enviar arquivo…", Command::UploadFile(None));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let mut add = |label: &str, cmd: Command| {
            let item = MenuItem::new(label, true, None);
            self.menu_map.insert(item.id().clone(), cmd);
            let _ = menu.append(&item);
        };
        add("Abrir pasta de capturas", Command::OpenFolder);
        add("Abrir PineShot", Command::OpenMain);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let item = MenuItem::new("Sair", true, None);
        self.menu_map.insert(item.id().clone(), Command::Exit);
        let _ = menu.append(&item);

        let icon = tray_icon::Icon::from_rgba(crate::logo::logo_rgba(32), 32, 32).ok();
        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(format!("{} — {}", branding::APP_NAME, branding::COMPANY));
        if let Some(icon) = icon {
            builder = builder.with_icon(icon);
        }
        self._tray = builder.build().ok();
    }

    /// (Re)registra os atalhos globais conforme as configurações.
    pub fn apply_hotkeys(&mut self) {
        self.hotkey_status.clear();
        let Some(mgr) = &self.hotkeys else {
            let msg = if hotkeys_supported() {
                "gerenciador de atalhos indisponível"
            } else {
                "no Linux, crie atalhos em Configurações › Teclado › Atalhos personalizados com o comando \"PineShot --region\" (ou --fullscreen, --window, --monitor, --color, --record-video, --record-gif)"
            };
            self.hotkey_status.push(("Atalhos".into(), Err(msg.into())));
            return;
        };
        for (hk, _) in self.registered.drain(..) {
            let _ = mgr.unregister(hk);
        }
        let h = &self.settings.hotkeys;
        let wanted = [
            ("Região", h.region.clone(), Command::CaptureRegion),
            ("Tela inteira", h.fullscreen.clone(), Command::CaptureFullscreen),
            ("Janela ativa", h.active_window.clone(), Command::CaptureActiveWindow),
            ("Monitor atual", h.monitor.clone(), Command::CaptureMonitor),
            ("Seletor de cor", h.color_picker.clone(), Command::ColorPicker),
            ("Gravar vídeo (MP4)", h.record_video.clone(), Command::RecordVideo),
            ("Gravar GIF", h.record_gif.clone(), Command::RecordGif),
        ];
        for (label, text, cmd) in wanted {
            let text = text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            let res = match HotKey::from_str(&text) {
                Ok(hk) => match mgr.register(hk) {
                    Ok(()) => {
                        self.registered.push((hk, cmd));
                        Ok(())
                    }
                    Err(e) => Err(format!("em uso por outro programa? ({e})")),
                },
                Err(e) => Err(format!("formato inválido ({e})")),
            };
            self.hotkey_status.push((format!("{label}: {text}"), res));
        }
    }

    /// Coleta eventos da bandeja, dos atalhos e dos uploads em segundo plano.
    pub fn poll(&mut self) {
        #[cfg(windows)]
        {
            while let Ok(ev) = MenuEvent::receiver().try_recv() {
                if let Some(cmd) = self.menu_map.get(&ev.id).cloned() {
                    self.queue.push_back(cmd);
                }
            }
            while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::DoubleClick { .. } = ev {
                    self.queue.push_back(Command::OpenMain);
                }
            }
        }
        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state == HotKeyState::Pressed {
                if let Some((_, cmd)) = self.registered.iter().find(|(hk, _)| hk.id() == ev.id) {
                    self.queue.push_back(cmd.clone());
                }
            }
        }
        while let Ok(done) = self.upload_rx.try_recv() {
            self.uploads_in_flight = self.uploads_in_flight.saturating_sub(1);
            self.finish_upload(done);
        }
    }

    fn finish_upload(&mut self, done: UploadDone) {
        match done.result {
            Ok(res) => {
                if let Some(id) = done.history_id {
                    if let Some(item) = self.history.get_mut(id) {
                        item.url = Some(res.url.clone());
                        item.deletion_url = res.deletion_url.clone();
                    }
                    self.history.save();
                }
                if self.settings.after.copy_url {
                    set_clipboard_text(&res.url);
                }
                self.status = format!("Upload concluído: {}", res.url);
                if self.settings.after.notify {
                    notify(&format!(
                        "Upload concluído{}\n{}",
                        if self.settings.after.copy_url { " (link copiado)" } else { "" },
                        res.url
                    ));
                }
            }
            Err(e) => {
                self.status = format!("Falha no upload: {e}");
                notify(&format!("Falha no upload: {e}"));
            }
        }
    }

    /// Envia bytes em segundo plano com o destino ativo.
    pub fn start_upload(&mut self, uploader: CustomUploader, file_name: String, data: Vec<u8>, history_id: Option<u64>) {
        let tx = self.upload_tx.clone();
        self.uploads_in_flight += 1;
        self.status = format!("Enviando {file_name} para {}…", uploader.name);
        std::thread::spawn(move || {
            let result = uploader.upload(&file_name, &data).map_err(|e| format!("{e:#}"));
            let _ = tx.send(UploadDone { history_id, result });
        });
    }

    /// Tarefas pós-captura: salvar, copiar, registrar no histórico e enviar.
    pub fn process_image(&mut self, img: RgbaImage, kind: &str) {
        let after = self.settings.after.clone();
        let mut saved: Option<PathBuf> = None;
        let mut msgs: Vec<String> = Vec::new();

        if after.save_file {
            let path = self.settings.next_file_path();
            match config::save_image(&img, &path, self.settings.jpeg_quality) {
                Ok(()) => {
                    msgs.push("salva".into());
                    saved = Some(path);
                }
                Err(e) => msgs.push(format!("erro ao salvar: {e:#}")),
            }
        }
        if after.copy_image {
            match set_clipboard_image(&img) {
                Ok(()) => msgs.push("copiada".into()),
                Err(e) => msgs.push(format!("erro ao copiar: {e}")),
            }
        }

        let id = self.history.add(HistoryItem {
            kind: kind.to_string(),
            file_path: saved.clone(),
            width: img.width(),
            height: img.height(),
            ..Default::default()
        });

        if after.upload {
            match self.settings.active_uploader() {
                Some(up) => {
                    let (name, data) = match &saved {
                        Some(p) => (
                            p.file_name().and_then(|n| n.to_str()).unwrap_or("captura.png").to_string(),
                            std::fs::read(p).ok(),
                        ),
                        None => (format!("{}.png", config::render_pattern(&self.settings.filename_pattern)), config::encode_png(&img).ok()),
                    };
                    if let Some(data) = data {
                        self.start_upload(up, name, data, Some(id));
                        msgs.push("enviando…".into());
                    }
                }
                None => msgs.push("upload ignorado: nenhum destino configurado".into()),
            }
        }

        self.status = format!("Captura {}x{} — {}", img.width(), img.height(), msgs.join(", "));
        if after.notify && !(after.upload && self.uploads_in_flight > 0) {
            let where_ = saved.as_ref().map(|p| format!("\n{}", p.display())).unwrap_or_default();
            notify(&format!("Captura {} ({}x{}){}", msgs.join(", "), img.width(), img.height(), where_));
        }
    }

    pub fn upload_file(&mut self, path: PathBuf) {
        let Some(up) = self.settings.active_uploader() else {
            self.status = "Configure um destino de upload em Configurações › Upload.".into();
            notify(&self.status);
            return;
        };
        match std::fs::read(&path) {
            Ok(data) => {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("arquivo").to_string();
                let id = self.history.add(HistoryItem { kind: "Arquivo".into(), file_path: Some(path), ..Default::default() });
                self.start_upload(up, name, data, Some(id));
            }
            Err(e) => self.status = format!("Não foi possível ler o arquivo: {e}"),
        }
    }
}

pub fn set_clipboard_image(img: &RgbaImage) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_image(arboard::ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: std::borrow::Cow::Borrowed(img.as_raw()),
    })
    .map_err(|e| e.to_string())
}

pub fn set_clipboard_text(text: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(text.to_string());
    }
}

/// Notificação do Windows (em thread separada para não travar a interface).
pub fn notify(body: &str) {
    let body = body.to_string();
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .summary(branding::APP_NAME)
            .body(&body)
            .show();
    });
}
