//! Estado central do aplicativo: configurações, histórico, bandeja, atalhos globais e uploads.

use crate::{
    branding,
    config::{self, AfterCapture, Settings},
    history::{History, HistoryItem},
    upload::{self, CustomUploader, UploadResult},
    workflow::Job,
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
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu},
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
    CaptureScroll,
    Ocr,
    ReadQr,
    /// Encurta o link que está na área de transferência.
    ShortenClipboard,
    /// Executa um fluxo de trabalho pelo id.
    Workflow(u64),
    /// Idem, pelo nome (linha de comando).
    WorkflowNamed(String),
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
                | Command::CaptureScroll
                | Command::Ocr
                | Command::ReadQr
        )
    }
}

/// Resultado de uma tarefa de rede em segundo plano.
enum TaskDone {
    Upload {
        history_id: Option<u64>,
        after: AfterCapture,
        result: Result<UploadResult, String>,
        /// O envio deu certo, mas o encurtador falhou.
        shorten_error: Option<String>,
    },
    Shorten(Result<String, String>),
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
    tray: Option<TrayIcon>,
    #[cfg(windows)]
    menu_map: HashMap<MenuId, Command>,
    task_tx: Sender<TaskDone>,
    task_rx: Receiver<TaskDone>,
    /// Recebe comandos de outras execuções (`PineShot --region`), mesmo com janelas abertas.
    server: crate::instance::Server,
}

impl Core {
    pub fn new(server: crate::instance::Server) -> Self {
        let (task_tx, task_rx) = channel();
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
            tray: None,
            #[cfg(windows)]
            menu_map: HashMap::new(),
            task_tx,
            task_rx,
            server,
        };
        #[cfg(windows)]
        core.build_tray();
        core.apply_hotkeys();
        core
    }

    /// Monta o menu da bandeja e o mapa de comandos.
    #[cfg(windows)]
    fn build_menu(&mut self) -> Menu {
        self.menu_map.clear();
        let map = &mut self.menu_map;
        let mut item = |label: &str, cmd: Command| {
            let item = MenuItem::new(label.replace('&', "&&"), true, None);
            map.insert(item.id().clone(), cmd);
            item
        };
        let menu = Menu::new();
        let sep = || PredefinedMenuItem::separator();
        let groups = [
            vec![
                ("Capturar região", Command::CaptureRegion),
                ("Capturar tela inteira", Command::CaptureFullscreen),
                ("Capturar janela ativa", Command::CaptureActiveWindow),
                ("Capturar monitor atual", Command::CaptureMonitor),
                ("Captura com rolagem", Command::CaptureScroll),
                ("Gravar vídeo (MP4)", Command::RecordVideo),
                ("Gravar GIF", Command::RecordGif),
            ],
            vec![
                ("Copiar texto da tela (OCR)", Command::Ocr),
                ("Ler QR code", Command::ReadQr),
                ("Seletor de cor", Command::ColorPicker),
                ("Encurtar link copiado", Command::ShortenClipboard),
                ("Abrir imagem no editor…", Command::EditImage(None)),
                ("Enviar arquivo…", Command::UploadFile(None)),
            ],
            vec![("Abrir pasta de capturas", Command::OpenFolder), ("Abrir PineShot", Command::OpenMain)],
        ];
        if !self.settings.workflows.is_empty() {
            let sub = Submenu::new("Fluxos de trabalho", true);
            for w in &self.settings.workflows {
                let _ = sub.append(&item(&w.name, Command::Workflow(w.id)));
            }
            let _ = menu.append(&sub);
            let _ = menu.append(&sep());
        }
        for g in groups {
            for (label, cmd) in g {
                let _ = menu.append(&item(label, cmd));
            }
            let _ = menu.append(&sep());
        }
        let _ = menu.append(&item("Sair", Command::Exit));
        menu
    }

    #[cfg(windows)]
    fn build_tray(&mut self) {
        let menu = self.build_menu();
        let icon = tray_icon::Icon::from_rgba(crate::logo::logo_rgba(32), 32, 32).ok();
        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(format!("{} — {}", branding::APP_NAME, branding::COMPANY));
        if let Some(icon) = icon {
            builder = builder.with_icon(icon);
        }
        self.tray = builder.build().ok();
    }

    /// Atualiza o menu da bandeja depois de mudar os fluxos de trabalho.
    pub fn refresh_tray(&mut self) {
        #[cfg(windows)]
        {
            let menu = self.build_menu();
            if let Some(t) = &self.tray {
                t.set_menu(Some(Box::new(menu)));
            }
        }
    }

    /// (Re)registra os atalhos globais conforme as configurações.
    pub fn apply_hotkeys(&mut self) {
        self.hotkey_status.clear();
        let Some(mgr) = &self.hotkeys else {
            let msg = if hotkeys_supported() {
                "gerenciador de atalhos indisponível"
            } else {
                "no Linux, crie atalhos em Configurações › Teclado › Atalhos personalizados com o comando \"PineShot --region\" (ou --fullscreen, --window, --monitor, --color, --record-video, --record-gif, --ocr, --qr, --scroll, --shorten ou --workflow=Nome)"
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
            ("Captura com rolagem", h.scroll.clone(), Command::CaptureScroll),
            ("Copiar texto (OCR)", h.ocr.clone(), Command::Ocr),
            ("Ler QR code", h.qr.clone(), Command::ReadQr),
            ("Encurtar link copiado", h.shorten.clone(), Command::ShortenClipboard),
        ];
        let flows = self.settings.workflows.iter().map(|w| (w.name.as_str(), w.hotkey.clone(), Command::Workflow(w.id)));
        for (label, text, cmd) in wanted.into_iter().chain(flows) {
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
        self.server.poll(&mut self.queue);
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
        while let Ok(done) = self.task_rx.try_recv() {
            self.uploads_in_flight = self.uploads_in_flight.saturating_sub(1);
            match done {
                TaskDone::Upload { history_id, after, result, shorten_error } => {
                    self.finish_upload(history_id, after, result, shorten_error)
                }
                TaskDone::Shorten(Ok(url)) => {
                    set_clipboard_text(&url);
                    self.status = format!("Link encurtado e copiado: {url}");
                    if self.settings.after.notify {
                        notify(&self.status);
                    }
                }
                TaskDone::Shorten(Err(e)) => {
                    self.status = format!("Não foi possível encurtar o link: {e}");
                    notify(&self.status);
                }
            }
        }
    }

    fn finish_upload(&mut self, history_id: Option<u64>, after: AfterCapture, result: Result<UploadResult, String>, shorten_error: Option<String>) {
        match result {
            Ok(res) => {
                let link = res.short_url.as_ref().unwrap_or(&res.url).clone();
                if let Some(id) = history_id {
                    if let Some(item) = self.history.get_mut(id) {
                        item.url = Some(res.url.clone());
                        item.short_url = res.short_url.clone();
                        item.deletion_url = res.deletion_url.clone();
                    }
                    self.history.save();
                }
                if after.copy_url {
                    set_clipboard_text(&link);
                }
                let warn = shorten_error.map(|e| format!(" (link não encurtado: {e})")).unwrap_or_default();
                self.status = format!("Upload concluído: {link}{warn}");
                if after.notify {
                    notify(&format!("Upload concluído{}{warn}\n{link}", if after.copy_url { " (link copiado)" } else { "" }));
                }
            }
            Err(e) => {
                self.status = format!("Falha no upload: {e}");
                notify(&format!("Falha no upload: {e}"));
            }
        }
    }

    /// Envia bytes em segundo plano e, se pedido, encurta o link recebido.
    pub fn start_upload(&mut self, uploader: CustomUploader, job: &Job, file_name: String, data: Vec<u8>, history_id: Option<u64>) {
        let tx = self.task_tx.clone();
        let after = job.after.clone();
        let shortener = if after.shorten_url { job.shortener.clone() } else { None };
        self.uploads_in_flight += 1;
        self.status = format!("Enviando {file_name} para {}…", uploader.name);
        std::thread::spawn(move || {
            let mut result = uploader.upload(&file_name, &data).map_err(|e| format!("{e:#}"));
            let mut shorten_error = None;
            if let (Ok(res), Some(s)) = (&mut result, shortener) {
                match s.shorten(&res.url) {
                    Ok(u) => res.short_url = Some(u),
                    Err(e) => shorten_error = Some(format!("{e:#}")),
                }
            }
            let _ = tx.send(TaskDone::Upload { history_id, after, result, shorten_error });
        });
    }

    /// Encurta um link em segundo plano e copia o resultado.
    pub fn shorten(&mut self, url: &str) {
        let url = url.trim().to_string();
        if !upload::is_web_url(&url) {
            self.status = "Copie um link http(s) antes de usar o encurtador.".into();
            notify(&self.status);
            return;
        }
        let Some(s) = self.settings.active_shortener() else {
            self.status = "Configure um encurtador em Configurações › Encurtador.".into();
            notify(&self.status);
            return;
        };
        let tx = self.task_tx.clone();
        self.uploads_in_flight += 1;
        self.status = format!("Encurtando o link com {}…", s.name);
        std::thread::spawn(move || {
            let _ = tx.send(TaskDone::Shorten(s.shorten(&url).map_err(|e| format!("{e:#}"))));
        });
    }

    pub fn shorten_clipboard(&mut self) {
        let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        self.shorten(&text);
    }

    /// Tarefas pós-captura: salvar, copiar, registrar no histórico e enviar.
    pub fn process_image(&mut self, img: RgbaImage, kind: &str, job: &Job) {
        let after = &job.after;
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
            kind: match &job.name {
                Some(n) => format!("{kind} · {n}"),
                None => kind.to_string(),
            },
            file_path: saved.clone(),
            width: img.width(),
            height: img.height(),
            ..Default::default()
        });

        if after.upload {
            match job.uploader.clone() {
                Some(up) => {
                    let (name, data) = match &saved {
                        Some(p) => (
                            p.file_name().and_then(|n| n.to_str()).unwrap_or("captura.png").to_string(),
                            std::fs::read(p).ok(),
                        ),
                        None => (format!("{}.png", config::render_pattern(&self.settings.filename_pattern)), config::encode_png(&img).ok()),
                    };
                    if let Some(data) = data {
                        self.start_upload(up, job, name, data, Some(id));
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
        let job = self.settings.default_job();
        let Some(up) = job.uploader.clone() else {
            self.status = "Configure um destino de upload em Configurações › Upload.".into();
            notify(&self.status);
            return;
        };
        match std::fs::read(&path) {
            Ok(data) => {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("arquivo").to_string();
                let id = self.history.add(HistoryItem { kind: "Arquivo".into(), file_path: Some(path), ..Default::default() });
                self.start_upload(up, &job, name, data, Some(id));
            }
            Err(e) => self.status = format!("Não foi possível ler o arquivo: {e}"),
        }
    }
}

/// No Linux o conteúdo some quando o objeto da área de transferência é destruído;
/// por isso ele fica vivo enquanto o PineShot estiver aberto.
fn with_clipboard(f: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>) -> Result<(), String> {
    thread_local! { static CB: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) }; }
    CB.with(|cb| {
        let mut cb = cb.borrow_mut();
        if cb.is_none() {
            *cb = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        f(cb.as_mut().unwrap()).map_err(|e| e.to_string())
    })
}

pub fn set_clipboard_image(img: &RgbaImage) -> Result<(), String> {
    with_clipboard(|cb| {
        cb.set_image(arboard::ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: std::borrow::Cow::Borrowed(img.as_raw()),
        })
    })
}

pub fn set_clipboard_text(text: &str) {
    let _ = with_clipboard(|cb| cb.set_text(text.to_string()));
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
