//! PineShot — captura de tela, editor de anotações e upload.
//! Um produto Pinheiro Soluções.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod branding;
mod capture;
mod config;
mod app;
mod editor;
mod history;
mod icons;
mod logo;
mod mainwindow;
mod overlay;
mod record;
mod render;
mod upload;

use crate::app::{notify, set_clipboard_text, Command, Core};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::{
            DispatchMessageW, MessageBoxW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MB_ICONINFORMATION,
            MSG, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
        },
    },
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Processa mensagens do Windows (bandeja e atalhos) enquanto nenhuma janela está aberta.
fn pump_messages(timeout_ms: u32) -> bool {
    unsafe {
        MsgWaitForMultipleObjects(0, std::ptr::null(), 0, timeout_ms, QS_ALLINPUT);
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return false;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = wide("Local\\PineShot.PinheiroSolucoes.SingleInstance");
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let text = wide("O PineShot já está em execução.\nProcure o ícone do pinheiro na bandeja do sistema.");
            let title = wide("PineShot");
            MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONINFORMATION);
            return;
        }
    }

    let silent = std::env::args().any(|a| a == "--silent" || a == "--tray");
    let core = Rc::new(RefCell::new(Core::new()));
    {
        let c = core.borrow();
        if c.settings.open_main_on_start && !silent {
            drop(c);
            core.borrow_mut().queue.push_back(Command::OpenMain);
        } else {
            notify("PineShot está rodando na bandeja. Use Ctrl+PrintScreen para capturar uma região.");
        }
    }

    let mut reopen_main = false;
    loop {
        if !pump_messages(50) {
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
            c if c.is_capture() => run_capture(&core, c),
            _ => {}
        }
    }
}

fn edit_file(core: &Rc<RefCell<Core>>, p: PathBuf) {
    match image::open(&p) {
        Ok(img) => {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("imagem").to_string();
            if let Some(out) = editor::run(img.to_rgba8(), core.clone(), &name) {
                core.borrow_mut().process_image(out, "Edição");
            }
        }
        Err(e) => {
            core.borrow_mut().status = format!("Não foi possível abrir a imagem: {e}");
            notify(&format!("Não foi possível abrir a imagem: {e}"));
        }
    }
}

fn run_capture(core: &Rc<RefCell<Core>>, cmd: Command) {
    let (delay, cursor, mut open_editor, annotate) = {
        let c = core.borrow();
        (c.settings.capture_delay_secs, c.settings.include_cursor, c.settings.after.open_editor, c.settings.region_annotate)
    };
    if delay > 0.0 && cmd != Command::ColorPicker {
        let end = std::time::Instant::now() + Duration::from_secs_f32(delay);
        while std::time::Instant::now() < end {
            pump_messages(20);
        }
    }

    let vs = capture::virtual_screen();
    let (img, kind) = match cmd {
        Command::CaptureFullscreen => (capture::capture_rect(vs, cursor).ok(), "Tela inteira"),
        Command::CaptureMonitor => (capture::capture_rect(capture::monitor_at_cursor(), cursor).ok(), "Monitor"),
        Command::CaptureActiveWindow => match capture::foreground_window_rect() {
            Some((_title, r)) => {
                let r = r.intersect(&vs).unwrap_or(vs);
                (capture::capture_rect(r, cursor).ok(), "Janela")
            }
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
                    if c.settings.after.notify {
                        notify(&format!("Cor {hex} copiada\nRGB({r}, {g}, {b})"));
                    }
                    return;
                }
                overlay::Outcome::Cancel => return,
            }
        }
        Command::RecordVideo | Command::RecordGif => {
            record::run_recording(core, cmd == Command::RecordGif, cursor);
            return;
        }
        _ => return,
    };

    let Some(mut img) = img else {
        core.borrow_mut().status = "Falha na captura.".into();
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
    core.borrow_mut().process_image(img, kind);
}
