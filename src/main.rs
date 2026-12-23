//! PineShot — captura de tela, editor de anotações e upload.
//! Um produto Pinheiro Soluções.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod branding;
#[cfg(windows)]
mod capture;
#[cfg(target_os = "linux")]
#[path = "capture_linux.rs"]
mod capture;
mod config;
mod app;
mod editor;
mod history;
mod icons;
mod input;
mod instance;
mod logo;
mod mainwindow;
mod ocr;
mod overlay;
mod qr;
mod record;
mod render;
mod scroll;
mod textwindow;
mod upload;
mod workflow;

use crate::{
    app::{notify, set_clipboard_text, Command, Core},
    workflow::Job,
};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

/// Comando pedido pela linha de comando (`PineShot --region` etc.).
fn cli_command() -> Option<Command> {
    std::env::args().skip(1).find_map(|a| instance::parse_command(&a))
}

fn main() {
    instance::init_platform();
    let cli = cli_command();
    let Some(server) = instance::acquire(cli.as_ref()) else {
        return; // outra instância recebeu o pedido
    };

    let silent = std::env::args().any(|a| a == "--silent" || a == "--tray");
    let core = Rc::new(RefCell::new(Core::new(server)));
    if let Some(cmd) = cli {
        core.borrow_mut().queue.push_back(cmd);
    } else {
        let c = core.borrow();
        if c.settings.open_main_on_start && !silent {
            drop(c);
            core.borrow_mut().queue.push_back(Command::OpenMain);
        } else if cfg!(windows) {
            notify("PineShot está rodando na bandeja. Use Ctrl+PrintScreen para capturar uma região.");
        } else {
            drop(c);
            core.borrow_mut().queue.push_back(Command::OpenMain);
        }
    }
    let mut reopen_main = false;
    let mut last_status = String::new();
    loop {
        if !instance::pump_messages(50) {
            break;
        }
        core.borrow_mut().poll();

        let next = core.borrow_mut().queue.pop_front();
        let Some(cmd) = next else {
            if reopen_main {
                reopen_main = false;
                core.borrow_mut().queue.push_back(Command::OpenMain);
            }
            continue;
        };

        match cmd {
            Command::Exit => break,
            Command::OpenMain => {
                mainwindow::run(core.clone());
                // Se a janela foi fechada por um pedido de ação, reabre depois.
                let c = core.borrow();
                reopen_main = c.queue.iter().any(|c| *c != Command::Exit);
                if reopen_main {
                    drop(c);
                    std::thread::sleep(Duration::from_millis(250)); // deixa a janela sumir antes de capturar
                }
            }
            Command::OpenFolder => {
                let dir = core.borrow().settings.output_dir();
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that(dir);
            }
            Command::UploadFile(path) => {
                let path = path.or_else(|| rfd::FileDialog::new().set_title("Enviar arquivo — PineShot").pick_file());
                if let Some(p) = path {
                    core.borrow_mut().upload_file(p);
                }
            }
            Command::EditImage(path) => {
                let path = path.or_else(|| {
                    rfd::FileDialog::new()
                        .set_title("Abrir imagem no editor — PineShot")
                        .add_filter("Imagens", &["png", "jpg", "jpeg", "bmp", "gif", "webp"])
                        .pick_file()
                });
                if let Some(p) = path {
                    edit_file(&core, p);
                }
            }
            Command::ShortenClipboard => core.borrow_mut().shorten_clipboard(),
            Command::Workflow(_) | Command::WorkflowNamed(_) => run_workflow(&core, &cmd),
            c if c.is_capture() => {
                let job = core.borrow().settings.default_job();
                run_capture(&core, c, &job)
            }
            _ => {}
        }
        // Registro no terminal (útil para diagnosticar no Linux).
        let status = core.borrow().status.clone();
        if !status.is_empty() && status != last_status {
            eprintln!("PineShot: {status}");
            last_status = status;
        }
    }
}

fn edit_file(core: &Rc<RefCell<Core>>, p: PathBuf) {
    match image::open(&p) {
        Ok(img) => {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("imagem").to_string();
            if let Some(out) = editor::run(img.to_rgba8(), core.clone(), &name) {
                let job = core.borrow().settings.default_job();
                core.borrow_mut().process_image(out, "Edição", &job);
            }
        }
        Err(e) => {
            core.borrow_mut().status = format!("Não foi possível abrir a imagem: {e}");
            notify(&format!("Não foi possível abrir a imagem: {e}"));
        }
    }
}

fn run_workflow(core: &Rc<RefCell<Core>>, cmd: &Command) {
    let found = {
        let c = core.borrow();
        let s = &c.settings;
        match cmd {
            Command::Workflow(id) => s.workflow(*id),
            Command::WorkflowNamed(n) => s.workflows.iter().find(|w| w.name.to_lowercase() == n.to_lowercase()),
            _ => None,
        }
        .map(|w| (w.action.command(), s.workflow_job(w)))
    };
    match found {
        Some((action, job)) => run_capture(core, action, &job),
        None => {
            let msg = "Fluxo de trabalho não encontrado.";
            core.borrow_mut().status = msg.into();
            notify(msg);
        }
    }
}

/// Mostra o seletor sem anotações; devolve a área (relativa a `vs`) e a imagem da tela.
fn pick_region(core: &Rc<RefCell<Core>>, vs: capture::IRect) -> Option<(capture::IRect, Arc<image::RgbaImage>)> {
    let shot = match capture::capture_rect(vs, false) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            core.borrow_mut().status = format!("Falha na captura: {e:#}");
            notify(&core.borrow().status);
            return None;
        }
    };
    match overlay::run(shot.clone(), vs, capture::visible_windows(), capture::monitors(), overlay::Mode::Region, false) {
        overlay::Outcome::Region(r) => Some((r, shot)),
        _ => None,
    }
}

/// OCR ou leitura de QR code de uma área da tela: copia o texto e mostra o resultado.
fn run_text_tool(core: &Rc<RefCell<Core>>, vs: capture::IRect, qr: bool, job: &Job) {
    let Some((r, shot)) = pick_region(core, vs) else { return };
    let img = image::imageops::crop_imm(shot.as_ref(), r.x as u32, r.y as u32, r.w as u32, r.h as u32).to_image();
    let result = if qr {
        Ok(qr::read(&img).join("\n"))
    } else {
        let lang = core.borrow().settings.ocr_language.clone();
        ocr::recognize(&img, &lang).map_err(|e| format!("Falha no OCR: {e:#}"))
    };
    let (what, none) = if qr { ("QR code", "Nenhum QR code encontrado na área.") } else { ("Texto (OCR)", "Nenhum texto reconhecido na área.") };
    let msg = match result {
        Ok(text) if !text.is_empty() => {
            set_clipboard_text(&text);
            core.borrow_mut().status = format!("{what} copiado para a área de transferência.");
            textwindow::run(core.clone(), what, text);
            return;
        }
        Ok(_) => none.to_string(),
        Err(e) => e,
    };
    if job.after.notify {
        notify(&msg);
    }
    core.borrow_mut().status = msg;
}

fn run_capture(core: &Rc<RefCell<Core>>, cmd: Command, job: &Job) {
    let (cursor, annotate) = {
        let c = core.borrow();
        (c.settings.include_cursor, c.settings.region_annotate)
    };
    let mut open_editor = job.after.open_editor;
    if job.delay > 0.0 && cmd != Command::ColorPicker {
        let end = std::time::Instant::now() + Duration::from_secs_f32(job.delay);
        while std::time::Instant::now() < end {
            instance::pump_messages(20);
        }
    }

    let vs = capture::virtual_screen();
    let mut error = String::new();
    let mut scroll_note = None;
    let mut grab = |r: capture::IRect| match capture::capture_rect(r, cursor) {
        Ok(i) => Some(i),
        Err(e) => {
            error = format!("{e:#}");
            None
        }
    };
    let (img, kind) = match cmd {
        Command::CaptureFullscreen => (grab(vs), "Tela inteira"),
        Command::CaptureMonitor => (grab(capture::monitor_at_cursor()), "Monitor"),
        Command::CaptureActiveWindow => match capture::foreground_window_rect() {
            Some((_title, r)) => (grab(r.intersect(&vs).unwrap_or(vs)), "Janela"),
            // Sem acesso à janela ativa (ex.: Wayland): captura a tela inteira.
            None if cfg!(not(windows)) => (grab(vs), "Tela inteira"),
            None => (None, "Janela"),
        },
        Command::CaptureRegion | Command::ColorPicker => {
            let windows = capture::visible_windows();
            let monitors = capture::monitors();
            let shot = match capture::capture_rect(vs, cursor && cmd == Command::CaptureRegion) {
                Ok(s) => Arc::new(s),
                Err(e) => {
                    core.borrow_mut().status = format!("Falha na captura: {e}");
                    return;
                }
            };
            let mode = if cmd == Command::ColorPicker { overlay::Mode::ColorPicker } else { overlay::Mode::Region };
            match overlay::run(shot.clone(), vs, windows, monitors, mode, annotate) {
                overlay::Outcome::Region(r) => {
                    let img = image::imageops::crop_imm(shot.as_ref(), r.x as u32, r.y as u32, r.w as u32, r.h as u32).to_image();
                    (Some(img), "Região")
                }
                overlay::Outcome::Annotated { rect: r, anns, open_editor: want_editor } => {
                    let crop = image::imageops::crop_imm(shot.as_ref(), r.x as u32, r.y as u32, r.w as u32, r.h as u32).to_image();
                    let d = eframe::egui::vec2(-(r.x as f32), -(r.y as f32));
                    let local: Vec<render::Ann> = anns.iter().map(|a| a.translated(d)).collect();
                    let img = render::compose(&crop, &local, None, render::load_font().as_ref());
                    // ✔ na barra ao vivo conclui direto; "Editor" abre o editor completo.
                    open_editor = want_editor;
                    (Some(img), "Região")
                }
                overlay::Outcome::Color([r, g, b]) => {
                    let hex = format!("#{r:02X}{g:02X}{b:02X}");
                    set_clipboard_text(&hex);
                    let mut c = core.borrow_mut();
                    c.status = format!("Cor {hex} (RGB {r}, {g}, {b}) copiada.");
                    if job.after.notify {
                        notify(&format!("Cor {hex} copiada\nRGB({r}, {g}, {b})"));
                    }
                    return;
                }
                overlay::Outcome::Cancel => return,
            }
        }
        Command::RecordVideo | Command::RecordGif => {
            record::run_recording(core, cmd == Command::RecordGif, cursor, job);
            return;
        }
        Command::Ocr | Command::ReadQr => {
            run_text_tool(core, vs, cmd == Command::ReadQr, job);
            return;
        }
        Command::CaptureScroll => {
            let Some((r, _)) = pick_region(core, vs) else { return };
            std::thread::sleep(Duration::from_millis(250)); // deixa o seletor sumir
            match scroll::run(r.offset(vs.x, vs.y)) {
                Ok(s) => {
                    scroll_note = s.note;
                    (Some(s.image), "Rolagem")
                }
                Err(e) => {
                    let msg = format!("Captura com rolagem: {e:#}");
                    notify(&msg);
                    core.borrow_mut().status = msg;
                    return;
                }
            }
        }
        _ => return,
    };

    let Some(mut img) = img else {
        let msg = if error.is_empty() { "Falha na captura.".to_string() } else { format!("Falha na captura: {error}") };
        if job.after.notify {
            notify(&msg);
        }
        core.borrow_mut().status = msg;
        return;
    };

    if open_editor {
        match editor::run(img, core.clone(), kind) {
            Some(edited) => img = edited,
            None => {
                core.borrow_mut().status = "Captura descartada.".into();
                return;
            }
        }
    }
    let mut c = core.borrow_mut();
    c.process_image(img, kind, job);
    if let Some(n) = scroll_note {
        c.status.push_str(&format!(" (rolagem: {n})"));
    }
}
