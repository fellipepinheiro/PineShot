//! Instância única, laço de mensagens e comandos de linha por plataforma.
//!
//! Windows: mutex nomeado + mensagens Win32 (bandeja e atalhos).
//! Linux: socket Unix em $XDG_RUNTIME_DIR — uma segunda execução (`PineShot --region`,
//! por exemplo vinda de um atalho do GNOME) repassa o pedido à instância em execução.

use crate::app::Command;
use std::collections::VecDeque;

/// Traduz um argumento de linha de comando.
pub fn parse_command(arg: &str) -> Option<Command> {
    if let Some(name) = arg.strip_prefix("--workflow=") {
        return Some(Command::WorkflowNamed(name.trim().to_string()));
    }
    Some(match arg {
        "--region" => Command::CaptureRegion,
        "--fullscreen" => Command::CaptureFullscreen,
        "--window" => Command::CaptureActiveWindow,
        "--monitor" => Command::CaptureMonitor,
        "--color" => Command::ColorPicker,
        "--record-video" => Command::RecordVideo,
        "--record-gif" => Command::RecordGif,
        "--ocr" => Command::Ocr,
        "--qr" => Command::ReadQr,
        "--scroll" => Command::CaptureScroll,
        "--shorten" => Command::ShortenClipboard,
        "--open" => Command::OpenMain,
        "--folder" => Command::OpenFolder,
        _ => return None,
    })
}

fn command_arg(c: &Command) -> String {
    match c {
        Command::WorkflowNamed(name) => return format!("--workflow={name}"),
        Command::CaptureRegion => "--region",
        Command::CaptureFullscreen => "--fullscreen",
        Command::CaptureActiveWindow => "--window",
        Command::CaptureMonitor => "--monitor",
        Command::ColorPicker => "--color",
        Command::RecordVideo => "--record-video",
        Command::RecordGif => "--record-gif",
        Command::Ocr => "--ocr",
        Command::ReadQr => "--qr",
        Command::CaptureScroll => "--scroll",
        Command::ShortenClipboard => "--shorten",
        Command::OpenFolder => "--folder",
        _ => "--open",
    }
    .to_string()
}

// ───────────────────────── Windows ─────────────────────────

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::CreateMutexW,
        UI::{
            HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            WindowsAndMessaging::{
                DispatchMessageW, MessageBoxW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage,
                MB_ICONINFORMATION, MSG, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
            },
        },
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub struct Server;
    impl Server {
        pub fn poll(&mut self, _queue: &mut VecDeque<Command>) {}
    }

    pub fn init_platform() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    pub fn acquire(_cmd: Option<&Command>) -> Option<Server> {
        let _ = command_arg;
        unsafe {
            let name = wide("Local\\PineShot.PinheiroSolucoes.SingleInstance");
            CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let text = wide("O PineShot já está em execução.\nProcure o ícone do pinheiro na bandeja do sistema.");
                let title = wide("PineShot");
                MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONINFORMATION);
                return None;
            }
        }
        Some(Server)
    }

    /// Processa mensagens do Windows (bandeja e atalhos) enquanto nenhuma janela está aberta.
    pub fn pump_messages(timeout_ms: u32) -> bool {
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
}

// ───────────────────────── Linux ─────────────────────────

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::{
        io::{Read, Write},
        os::unix::net::{UnixListener, UnixStream},
        path::PathBuf,
        time::Duration,
    };

    fn socket_path() -> PathBuf {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let user = std::env::var("USER").unwrap_or_default();
        dir.join(format!("pineshot-{user}.sock"))
    }

    pub struct Server {
        listener: Option<UnixListener>,
    }

    impl Server {
        /// Recebe pedidos de outras execuções (`PineShot --region` etc.).
        pub fn poll(&mut self, queue: &mut VecDeque<Command>) {
            let Some(listener) = &self.listener else { return };
            while let Ok((mut s, _)) = listener.accept() {
                let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
                let mut buf = String::new();
                let _ = s.read_to_string(&mut buf);
                for arg in buf.lines() {
                    if let Some(c) = parse_command(arg) {
                        queue.push_back(c);
                    }
                }
            }
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            if self.listener.is_some() {
                let _ = std::fs::remove_file(socket_path());
            }
        }
    }

    pub fn init_platform() {}

    pub fn acquire(cmd: Option<&Command>) -> Option<Server> {
        let path = socket_path();
        if let Ok(mut s) = UnixStream::connect(&path) {
            let arg = cmd.map(command_arg).unwrap_or_else(|| "--open".into());
            let _ = s.write_all(arg.as_bytes());
            return None;
        }
        let _ = std::fs::remove_file(&path); // socket órfão de uma execução anterior
        match UnixListener::bind(&path) {
            Ok(listener) => {
                let _ = listener.set_nonblocking(true);
                Some(Server { listener: Some(listener) })
            }
            Err(e) => {
                eprintln!("PineShot: não foi possível criar {}: {e} (seguindo sem instância única)", path.display());
                Some(Server { listener: None })
            }
        }
    }

    pub fn pump_messages(timeout_ms: u32) -> bool {
        std::thread::sleep(Duration::from_millis(timeout_ms as u64));
        true
    }
}

pub use imp::{acquire, init_platform, pump_messages, Server};
